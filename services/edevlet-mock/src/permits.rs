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

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use zkv_api::API_VERSION;
use zkv_api::edevlet::{EligibilityTree, PermitRequest, PermitResponse};
use zkv_circuits::permit::PermitPublic;
use zkv_core::EligibilityLeaf;
use zkv_core::codec::{from_canonical_bytes, to_canonical_bytes};
use zkv_core::field::Digest;
use zkv_core::manifest::SignedManifest;
use zkv_core::statement::{EligibilityRoot, Permit, PreparationEnd, Signed};

use crate::counters::Counters;
use crate::elections::parse_election_id;
use crate::error::{AppError, AppResult};
use crate::{AppState, SLOT_WAIT, parse_body};

/// `GET /v1/elections/{election_id}/eligibility`.
pub async fn eligibility_tree(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Response> {
    let id = parse_election_id(&election_id)?.to_bytes().to_vec();
    let row: Option<(Vec<u8>, Vec<u8>)> =
        sqlx::query_as("SELECT signed_root, leaves FROM eligibility_trees WHERE election_id = $1")
            .bind(&id)
            .fetch_optional(&state.pool)
            .await?;
    let Some((root_bytes, leaf_bytes)) = row else {
        return Err(AppError::not_found());
    };
    let root: Signed<EligibilityRoot> =
        from_canonical_bytes(&root_bytes).map_err(|_| AppError::internal())?;
    // 32 bytes per leaf (the database checks the length matches the leaf count).
    let (chunks, rest) = leaf_bytes.as_chunks::<32>();
    if !rest.is_empty() {
        return Err(AppError::internal());
    }
    let leaves = chunks
        .iter()
        .map(|c| Digest::from_bytes(c).map(EligibilityLeaf))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| AppError::internal())?;
    Counters::bump(&state.counters.trees_served);

    let mut response = Json(EligibilityTree {
        v: API_VERSION,
        root,
        leaves,
    })
    .into_response();
    // Built once and never changed: caches (and the relay) may keep it.
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=31536000, immutable"),
    );
    Ok(response)
}

/// `POST /v1/permits`.
pub async fn permit(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> AppResult<Json<PermitResponse>> {
    let refused = |e: AppError| {
        Counters::bump(&state.counters.permits_refused);
        e
    };
    let request: PermitRequest = parse_body(&body, |r: &PermitRequest| r.v).map_err(refused)?;
    let election_id = request.election_id.to_bytes().to_vec();
    let commitment = request.commitment.digest().to_bytes().to_vec();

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
        let permit: Signed<Permit> =
            from_canonical_bytes(&bytes).map_err(|_| AppError::internal())?;
        Counters::bump(&state.counters.permits_repeated);
        return Ok(Json(PermitResponse {
            v: API_VERSION,
            permit,
        }));
    }

    // Proof bytes must be exactly the canonical encoding of a proof (no trailing bytes, no other
    // spelling), and within the size limit.
    let proof_bytes = request.proof.0;
    if proof_bytes.len() > zkv_circuits::stark::MAX_PROOF_BYTES {
        return Err(refused(AppError::bad_request("proof is too large")));
    }
    let proof = zkv_circuits::stark::decode_canonical(&proof_bytes)
        .ok_or_else(|| refused(AppError::bad_request("proof is not valid")))?;

    let root: Signed<EligibilityRoot> =
        from_canonical_bytes(&root_bytes).map_err(|_| AppError::internal())?;
    let public = PermitPublic {
        eligibility_root: root.statement.root,
        election_id: request.election_id,
        commitment: request.commitment,
    };
    let depth = usize::from(manifest.tree_depth);

    // Proof verification is CPU bound: a bounded number at once, on blocking threads.
    let slot = tokio::time::timeout(SLOT_WAIT, state.proof_slots.clone().acquire_owned())
        .await
        .map_err(|_| AppError::unavailable())?
        .map_err(|_| AppError::unavailable())?;
    let valid = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        zkv_circuits::stark::verify_permit(&proof, &public, depth).is_ok()
    })
    .await
    .map_err(|_| AppError::internal())?;
    if !valid {
        return Err(refused(AppError::bad_request("proof is not valid")));
    }

    let permit = Signed::sign(
        Permit {
            election_id: request.election_id,
            commitment: request.commitment,
        },
        &state.signer,
    )
    .map_err(|_| AppError::internal())?;
    let permit_bytes = to_canonical_bytes(&permit).map_err(|_| AppError::internal())?;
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
    let permit: Signed<Permit> = from_canonical_bytes(&stored).map_err(|_| AppError::internal())?;
    Counters::bump(&state.counters.permits_issued);
    Ok(Json(PermitResponse {
        v: API_VERSION,
        permit,
    }))
}
