// SPDX-License-Identifier: MIT OR Apache-2.0

//! Anonymous endpoints: the eligibility tree and the permits. Nothing here knows an identity, and
//! nothing about a request is stored except, for a permit, (election id, C_e, signed permit).
//!
//! - The tree is served whole, the same bytes to everyone, marked immutable for caches. There is no
//!   endpoint for one leaf or one path: asking for one's own path would reveal one's leaf index.
//! - A permit request is checked in this order: body (strict, size-limited), election known and in its
//!   preparation window, C_e already permitted (then the stored permit is returned unchanged), proof
//!   bytes canonical, proof 1 valid for (eligibility root, election id, C_e) at the manifest's depth.
//!   Only then is C_e signed and stored.
//! - Both follow the election's proof profile (docs/decisions.md, "Faz 11b"): a BabyBear⁸ election's tree
//!   has wide leaves under a wide signed root, and its permits are for wide C_e, checked with the BabyBear⁸
//!   permit proof and signed under their own domain. A request of the other profile is refused.

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use serde::de::DeserializeOwned;
use zkv_api::API_VERSION;
use zkv_api::edevlet::{EligibilityTree, PermitRequest, PermitResponse};
use zkv_api::wide::{self, Profiled};
use zkv_circuits::permit::PermitPublic;
use zkv_core::EligibilityLeaf;
use zkv_core::codec::{from_canonical_bytes, to_canonical_bytes};
use zkv_core::field::{Digest, WideDigest};
use zkv_core::manifest::{ProofProfile, SignedManifest};
use zkv_core::statement::wide as wide_statement;
use zkv_core::statement::{EligibilityRoot, Permit, PreparationEnd, Signed};

use crate::counters::Counters;
use crate::elections::parse_election_id;
use crate::error::{AppError, AppResult};
use crate::{AppState, SLOT_WAIT, parse_body};

/// A stored election's manifest profile, from its signed manifest (stored by this service after verification).
fn profile_of(manifest_bytes: &[u8]) -> AppResult<ProofProfile> {
    Ok(SignedManifest::from_canonical_bytes(manifest_bytes)
        .map_err(|_| AppError::internal())?
        .manifest
        .proof_profile)
}

/// The concatenated leaves, `N` bytes each (the database checks the length matches the leaf count).
fn split_leaves<const N: usize, D>(
    bytes: &[u8],
    decode: impl Fn(&[u8]) -> Result<D, zkv_core::Error>,
) -> AppResult<Vec<D>> {
    let (chunks, rest) = bytes.as_chunks::<N>();
    if !rest.is_empty() {
        return Err(AppError::internal());
    }
    chunks
        .iter()
        .map(|c| decode(c))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| AppError::internal())
}

/// `GET /v1/elections/{election_id}/eligibility`: the tree of the election's profile.
pub async fn eligibility_tree(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Response> {
    let id = parse_election_id(&election_id)?.to_bytes().to_vec();
    let row: Option<(Vec<u8>, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT e.signed_manifest, t.signed_root, t.leaves \
         FROM eligibility_trees t JOIN elections e USING (election_id) WHERE election_id = $1",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((manifest_bytes, root_bytes, leaf_bytes)) = row else {
        return Err(AppError::not_found());
    };
    let mut response = match profile_of(&manifest_bytes)? {
        ProofProfile::BabyBear4 { .. } => Json(EligibilityTree {
            v: API_VERSION,
            root: from_canonical_bytes(&root_bytes).map_err(|_| AppError::internal())?,
            leaves: split_leaves::<32, _>(&leaf_bytes, |c| {
                Digest::from_bytes(c).map(EligibilityLeaf)
            })?,
        })
        .into_response(),
        ProofProfile::BabyBear8 => Json(wide::EligibilityTree {
            v: API_VERSION,
            root: from_canonical_bytes(&root_bytes).map_err(|_| AppError::internal())?,
            leaves: split_leaves::<60, _>(&leaf_bytes, |c| {
                WideDigest::from_bytes(c).map(zkv_core::derive::wide::EligibilityLeaf)
            })?,
        })
        .into_response(),
    };
    Counters::bump(&state.counters.trees_served);
    // Built once and never changed: caches (and the relay) may keep it.
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=31536000, immutable"),
    );
    Ok(response)
}

/// A permit request of either profile.
type AnyPermitRequest = Profiled<PermitRequest, wide::PermitRequest>;
/// A permit answer of either profile.
type AnyPermitResponse = Profiled<PermitResponse, wide::PermitResponse>;

/// The answer for a stored permit, of the request's profile.
fn answer<T: DeserializeOwned>(
    bytes: &[u8],
    make: impl FnOnce(Signed<T>) -> AnyPermitResponse,
) -> AppResult<Json<AnyPermitResponse>>
where
    T: zkv_core::statement::Statement,
{
    let permit: Signed<T> = from_canonical_bytes(bytes).map_err(|_| AppError::internal())?;
    Ok(Json(make(permit)))
}

/// `POST /v1/permits`.
pub async fn permit(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> AppResult<Json<AnyPermitResponse>> {
    let refused = |e: AppError| {
        Counters::bump(&state.counters.permits_refused);
        e
    };
    let request: AnyPermitRequest = parse_body(&body, |r: &AnyPermitRequest| match r {
        Profiled::Narrow(r) => r.v,
        Profiled::Wide(r) => r.v,
    })
    .map_err(refused)?;
    let (election, commitment, proof_bytes) = match &request {
        Profiled::Narrow(r) => (
            r.election_id,
            r.commitment.digest().to_bytes().to_vec(),
            &r.proof.0,
        ),
        Profiled::Wide(r) => (
            r.election_id,
            r.commitment.digest().to_bytes().to_vec(),
            &r.proof.0,
        ),
    };
    let election_id = election.to_bytes().to_vec();

    // The signed manifest, the signed eligibility root and, if there is one, the signed early end.
    type Row = (Vec<u8>, Vec<u8>, Option<Vec<u8>>);
    let row: Option<Row> = sqlx::query_as(
        "SELECT e.signed_manifest, t.signed_root, e.preparation_end \
         FROM elections e JOIN eligibility_trees t USING (election_id) WHERE election_id = $1",
    )
    .bind(&election_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((manifest_bytes, root_bytes, early_end)) = row else {
        return Err(refused(AppError::wrong_phase(
            "no eligibility tree for this election",
        )));
    };
    let manifest = SignedManifest::from_canonical_bytes(&manifest_bytes)
        .map_err(|_| AppError::internal())?
        .manifest;
    // The body must be of the election's profile: a BabyBear⁸ election takes only wide C_e.
    if request.is_wide() != (manifest.proof_profile == ProofProfile::BabyBear8) {
        return Err(refused(AppError::bad_request(
            "the request is not of this election's proof profile",
        )));
    }
    let now = state.now();
    // The announced end, or the earlier one the administration signed (checked when it arrived).
    let ends_at = match early_end {
        Some(bytes) => {
            let order: Signed<PreparationEnd> =
                from_canonical_bytes(&bytes).map_err(|_| AppError::internal())?;
            order.statement.ends_at
        }
        None => manifest.schedule.preparation_end,
    };
    if now < manifest.schedule.preparation_start || now >= ends_at {
        return Err(refused(AppError::wrong_phase(
            "permits are issued only during the preparation period",
        )));
    }

    // The same C_e always gets the same permit back (no new signature, no new proof check).
    let stored: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT permit FROM approvals WHERE election_id = $1 AND commitment = $2",
    )
    .bind(&election_id)
    .bind(&commitment)
    .fetch_optional(&state.pool)
    .await?;
    if let Some(bytes) = stored {
        Counters::bump(&state.counters.permits_repeated);
        return if request.is_wide() {
            answer(&bytes, |permit| {
                Profiled::Wide(wide::PermitResponse {
                    v: API_VERSION,
                    permit,
                })
            })
        } else {
            answer(&bytes, |permit| {
                Profiled::Narrow(PermitResponse {
                    v: API_VERSION,
                    permit,
                })
            })
        };
    }

    // Proof bytes must be exactly the canonical encoding of a proof of the election's profile (no trailing
    // bytes, no other spelling), and within its size limit.
    let depth = usize::from(manifest.tree_depth);
    let check: Box<dyn FnOnce() -> bool + Send> = match &request {
        Profiled::Narrow(r) => {
            let proof = zkv_circuits::stark::decode_canonical(proof_bytes)
                .ok_or_else(|| refused(AppError::bad_request("proof is not valid")))?;
            let root: Signed<EligibilityRoot> =
                from_canonical_bytes(&root_bytes).map_err(|_| AppError::internal())?;
            let public = PermitPublic {
                eligibility_root: root.statement.root,
                election_id: r.election_id,
                commitment: r.commitment,
            };
            Box::new(move || zkv_circuits::stark::verify_permit(&proof, &public, depth).is_ok())
        }
        Profiled::Wide(r) => {
            let proof = zkv_circuits::stark_bb8::decode_canonical(proof_bytes)
                .ok_or_else(|| refused(AppError::bad_request("proof is not valid")))?;
            let root: Signed<wide_statement::EligibilityRoot> =
                from_canonical_bytes(&root_bytes).map_err(|_| AppError::internal())?;
            let public = zkv_circuits::stark_bb8::PermitPublic {
                eligibility_root: root.statement.root,
                election_id: r.election_id,
                commitment: r.commitment,
            };
            Box::new(move || zkv_circuits::stark_bb8::verify_permit(&proof, &public, depth).is_ok())
        }
    };

    // Proof verification is CPU bound: a bounded number at once, on blocking threads.
    let slot = tokio::time::timeout(SLOT_WAIT, state.proof_slots.clone().acquire_owned())
        .await
        .map_err(|_| AppError::unavailable())?
        .map_err(|_| AppError::unavailable())?;
    let valid = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        check()
    })
    .await
    .map_err(|_| AppError::internal())?;
    if !valid {
        return Err(refused(AppError::bad_request("proof is not valid")));
    }

    let permit_bytes = match &request {
        Profiled::Narrow(r) => Signed::sign(
            Permit {
                election_id: r.election_id,
                commitment: r.commitment,
            },
            &state.signer,
        )
        .and_then(|p| to_canonical_bytes(&p)),
        Profiled::Wide(r) => Signed::sign(
            wide_statement::Permit {
                election_id: r.election_id,
                commitment: r.commitment,
            },
            &state.signer,
        )
        .and_then(|p| to_canonical_bytes(&p)),
    }
    .map_err(|_| AppError::internal())?;
    // Two identical requests at once: the first insert wins and both answer with the stored permit.
    sqlx::query(
        "INSERT INTO approvals (election_id, commitment, permit) VALUES ($1, $2, $3) \
         ON CONFLICT (election_id, commitment) DO NOTHING",
    )
    .bind(&election_id)
    .bind(&commitment)
    .bind(&permit_bytes)
    .execute(&state.pool)
    .await?;
    let stored: Vec<u8> = sqlx::query_scalar(
        "SELECT permit FROM approvals WHERE election_id = $1 AND commitment = $2",
    )
    .bind(&election_id)
    .bind(&commitment)
    .fetch_one(&state.pool)
    .await?;
    Counters::bump(&state.counters.permits_issued);
    if request.is_wide() {
        answer(&stored, |permit| {
            Profiled::Wide(wide::PermitResponse {
                v: API_VERSION,
                permit,
            })
        })
    } else {
        answer(&stored, |permit| {
            Profiled::Narrow(PermitResponse {
                v: API_VERSION,
                permit,
            })
        })
    }
}
