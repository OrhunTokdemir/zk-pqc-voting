// SPDX-License-Identifier: MIT OR Apache-2.0

//! Elections: publishing the manifest, listing and reading them, the voting tree (draft and signed), the
//! administration's signed voting root, the result (draft and signed), and where it is all published.
//!
//! Every read answers the same bytes to everyone and carries nothing about a single voter before the
//! election is closed (no N_e at any time: those are in the ballot list on Arweave).
//!
//! The administration endpoints (manifest, preparation end, voting root, result) are authorized by the
//! administration's ML-DSA signature on what they carry, checked with the admin key this server trusts on its own (`ADMIN_MLDSA_PUBLIC_KEY_FILE`),
//! never with a key taken from the request. Sending the same content again changes nothing; different
//! content for something already fixed is refused (409). ML-DSA signing is randomized, so "the same"
//! compares what was signed, not the signature bytes. Each accepted signature leaves an entry in the audit
//! log (`zkv_db::audit`).

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use zkv_api::admin::PublishElectionRequest;
use zkv_api::images::{CandidateImage, CandidateImages, check_images};
use zkv_api::publication::{Kind, Part};
use zkv_api::voting::{
    ElectionInfo, ElectionList, ElectionPhase, MAX_LISTED_ELECTIONS, PreparationEndRequest,
    Publication, ResultDraft, ResultRequest, ResultResponse, VotingRootRequest, VotingTree,
    VotingTreeDraft, verify_preparation_end,
};
use zkv_api::wide::{self, Profiled};
use zkv_api::{API_VERSION, Ack, ClientCheckError, ErrorCode, ImageBytes};
use zkv_core::ElectionId;
use zkv_core::codec::{from_canonical_bytes, to_canonical_bytes};
use zkv_core::manifest::SignedManifest;
use zkv_core::statement::VotingRoot;
use zkv_db::audit::{self, Action};
use zkv_db::voting::{stored_result, stored_result_wide};

use crate::arweave;
use crate::error::{AppError, AppResult};
use crate::store::{self, Lock, db_error, db_time, parse_election_id};
use crate::{AppState, parse_body};

/// Records an accepted signature of the administration in the audit log, in the transaction that stores it.
async fn record(
    tx: &mut sqlx::PgConnection,
    state: &AppState,
    action: Action,
    election: &ElectionId,
    detail: &[(&str, &str)],
) -> AppResult<()> {
    audit::record(tx, Some(&state.admin_hash), action, Some(election), detail)
        .await
        .map_err(db_error)
}

/// `POST /v1/elections`: the administration's signed manifest with the candidates' pictures. It must name
/// this server's receipt key and arrive before the registration cutoff (the eligibility tree is fetched
/// right after it); the pictures must be exactly the ones whose digests it signs.
pub async fn publish(State(state): State<Arc<AppState>>, body: Bytes) -> AppResult<Json<Ack>> {
    let request: PublishElectionRequest =
        parse_body(&body, |r: &PublishElectionRequest| r.v).map_err(|e| state.refuse(e))?;
    let signed = request.manifest;
    let manifest = signed.verify(&state.admin_key).map_err(|_| {
        state.refuse(AppError::new(
            ErrorCode::Forbidden,
            "manifest is not signed by the administration or is invalid",
        ))
    })?;
    if manifest.keys.server != state.server_key {
        return Err(state.refuse(AppError::bad_request(
            "manifest names another voting server key",
        )));
    }
    check_images(manifest, &request.images)
        .map_err(|e| state.refuse(AppError::bad_request(&e.to_string())))?;
    let s = manifest.schedule;
    if state.now() >= s.registration_cutoff {
        return Err(state.refuse(AppError::wrong_phase("the registration cutoff has passed")));
    }

    let id = manifest.election_id;
    let key = id.to_bytes().to_vec();
    let bytes = signed
        .to_canonical_bytes()
        .map_err(|_| AppError::internal())?;
    let mut tx = state.pool.begin().await?;
    let inserted = sqlx::query(
        "INSERT INTO elections (election_id, manifest, registration_cutoff, preparation_start, \
                                preparation_end, voting_start, voting_end, arweave_profile, \
                                arweave_publisher) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) ON CONFLICT (election_id) DO NOTHING",
    )
    .bind(&key)
    .bind(&bytes)
    .bind(db_time(s.registration_cutoff))
    .bind(db_time(s.preparation_start))
    .bind(db_time(s.preparation_end))
    .bind(db_time(s.voting_start))
    .bind(db_time(s.voting_end))
    // For arweave-writer, which checks that it uploads where and as whom the manifest says.
    .bind(manifest.arweave.profile.as_str())
    .bind(manifest.arweave.publisher.to_base58())
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if inserted == 0 {
        // Already published: the same manifest again is fine, another one is not.
        let stored: Vec<u8> =
            sqlx::query_scalar("SELECT manifest FROM elections WHERE election_id = $1")
                .bind(&key)
                .fetch_one(&mut *tx)
                .await?;
        let same = SignedManifest::from_canonical_bytes(&stored)
            .is_ok_and(|stored| stored.manifest == signed.manifest);
        if !same {
            return Err(state.refuse(AppError::new(
                ErrorCode::Conflict,
                "another manifest was already published for this election",
            )));
        }
        return Ok(Json(Ack::default()));
    }

    // The ballot's choices, for the admin panel's tallies (phase 10); the manifest stays the source. The
    // pictures are only here: the manifest holds their digests.
    for (idx, c) in manifest.candidates.iter().enumerate() {
        let image = request.images.iter().find(|i| i.number == c.number);
        sqlx::query(
            "INSERT INTO candidates (election_id, idx, number, name, description, image) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&key)
        .bind(idx as i32)
        .bind(i32::try_from(c.number).map_err(|_| AppError::internal())?)
        .bind(&c.name)
        .bind(&c.description)
        .bind(image.map(|i| i.data.0.as_slice()))
        .execute(&mut *tx)
        .await?;
    }
    arweave::publish(&mut tx, &id, Kind::Manifest, Part::Only, &bytes)
        .await
        .map_err(db_error)?;
    record(&mut tx, &state, Action::PublishElection, &id, &[]).await?;
    tx.commit().await?;
    state.log(&format!("election {}: manifest published", id.to_hex()));
    Ok(Json(Ack::default()))
}

/// `GET /v1/elections`: the signed manifests and current phases, the elections whose voting ends last
/// first. There is no filter and no paging: a device that asked for one election only would tell the
/// server which election its voter looks at.
pub async fn list(State(state): State<Arc<AppState>>) -> AppResult<Json<ElectionList>> {
    let elections = store::newest(&state.pool, MAX_LISTED_ELECTIONS).await?;
    Ok(Json(ElectionList {
        v: API_VERSION,
        elections,
    }))
}

/// `GET /v1/elections/{election_id}`: the signed manifest and the current phase.
pub async fn info(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Json<ElectionInfo>> {
    let id = parse_election_id(&election_id)?;
    let election = store::require(&state.pool, &id, Lock::None).await?;
    Ok(Json(ElectionInfo {
        v: API_VERSION,
        manifest: election.signed,
        phase: election.phase,
        preparation_end: election.preparation_end,
    }))
}

/// `GET /v1/elections/{election_id}/images`: every candidate's picture, in ballot order. All of them or
/// none: a request for one picture would tell the server which candidate a voter looks at. Devices check
/// each against the signed digest. Fixed once published, so caches may keep the answer.
pub async fn images(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Response> {
    let id = parse_election_id(&election_id)?;
    let key = store::require(&state.pool, &id, Lock::None).await?.key();
    let rows: Vec<(i32, Vec<u8>)> = sqlx::query_as(
        "SELECT number, image FROM candidates WHERE election_id = $1 AND image IS NOT NULL \
         ORDER BY idx",
    )
    .bind(&key)
    .fetch_all(&state.pool)
    .await?;
    let images = rows
        .into_iter()
        .map(|(number, data)| {
            Ok(CandidateImage {
                number: u32::try_from(number).map_err(|_| AppError::internal())?,
                data: ImageBytes(data),
            })
        })
        .collect::<AppResult<_>>()?;
    Ok(immutable(CandidateImages {
        v: API_VERSION,
        images,
    }))
}

/// A public answer that never changes again.
fn immutable(body: impl serde::Serialize) -> Response {
    let mut response = Json(body).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=31536000, immutable"),
    );
    response
}

/// `POST /v1/elections/{election_id}/preparation-end`: the administration ends the preparation before the
/// announced time (docs/decisions.md, "Faz 10"). From the signed time on no commitment is accepted, and
/// the voting tree is frozen as soon as none is pending; voting still opens at the announced time. Once
/// per election: the same order again is fine, another one is not.
pub async fn preparation_end(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
    body: Bytes,
) -> AppResult<Json<Ack>> {
    let id = parse_election_id(&election_id)?;
    let request: PreparationEndRequest =
        parse_body(&body, |r: &PreparationEndRequest| r.v).map_err(|e| state.refuse(e))?;

    // Under the row's lock: a commitment being recorded either sees the new end or is already in.
    let mut tx = state.pool.begin().await?;
    let election = store::require(&mut *tx, &id, Lock::Update).await?;
    let ends_at = verify_preparation_end(&request.end, &state.admin_key, election.manifest())
        .map_err(|e| {
            state.refuse(match e {
                ClientCheckError::BadSignature => AppError::new(
                    ErrorCode::Forbidden,
                    "preparation end is not signed by the administration",
                ),
                _ => AppError::bad_request(
                    "preparation end is not inside this election's announced preparation",
                ),
            })
        })?;
    if let Some(stored) = &election.preparation_end {
        if stored.statement == request.end.statement {
            return Ok(Json(Ack::default()));
        }
        return Err(state.refuse(AppError::new(
            ErrorCode::Conflict,
            "the preparation of this election was already ended early",
        )));
    }
    let now = state.now();
    if election.phase != ElectionPhase::Preparation
        || now < election.manifest().schedule.preparation_start
        || ends_at <= now
    {
        return Err(state.refuse(AppError::wrong_phase(
            "only a running preparation can be ended, at a time still ahead",
        )));
    }
    let bytes = to_canonical_bytes(&request.end).map_err(|_| AppError::internal())?;
    sqlx::query(
        "UPDATE elections SET preparation_end = $2, preparation_end_signed = $3 \
         WHERE election_id = $1",
    )
    .bind(election.key())
    .bind(db_time(ends_at))
    .bind(&bytes)
    .execute(&mut *tx)
    .await?;
    arweave::publish(&mut tx, &id, Kind::PreparationEnd, Part::Only, &bytes)
        .await
        .map_err(db_error)?;
    let ends_at = ends_at.to_string();
    record(
        &mut tx,
        &state,
        Action::EndPreparation,
        &id,
        &[("ends_at", &ends_at)],
    )
    .await?;
    tx.commit().await?;
    state.log(&format!(
        "election {}: the administration ends the preparation early",
        id.to_hex()
    ));
    Ok(Json(Ack::default()))
}

/// The frozen tree of an election: the unsigned root's canonical bytes and the leaves (tree order), both of
/// the election's profile.
async fn frozen<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    key: &[u8],
) -> AppResult<Option<(Vec<u8>, Vec<u8>)>> {
    Ok(
        sqlx::query_as("SELECT draft, leaves FROM voting_trees WHERE election_id = $1")
            .bind(key)
            .fetch_optional(executor)
            .await?,
    )
}

fn decode<T: serde::de::DeserializeOwned + serde::Serialize>(bytes: &[u8]) -> AppResult<T> {
    from_canonical_bytes(bytes).map_err(|_| AppError::internal())
}

/// `GET /v1/elections/{election_id}/voting-tree/draft`: what the administration checks
/// (`zkv_api::voting::check_voting_tree`, or its BabyBear⁸ twin) and signs.
pub async fn draft(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Response> {
    let id = parse_election_id(&election_id)?;
    let election = store::require(&state.pool, &id, Lock::None).await?;
    let key = election.key();
    let Some((root, leaves)) = frozen(&state.pool, &key).await? else {
        return Err(AppError::wrong_phase("the voting tree is not frozen yet"));
    };
    Ok(if election.is_wide() {
        Json(wide::VotingTreeDraft {
            v: API_VERSION,
            root: decode(&root)?,
            leaves: store::leaves_with_permits(&state.pool, &key, &leaves, store::wide_leaf)
                .await?,
        })
        .into_response()
    } else {
        Json(VotingTreeDraft {
            v: API_VERSION,
            root: decode(&root)?,
            leaves: store::leaves_with_permits(&state.pool, &key, &leaves, store::narrow_leaf)
                .await?,
        })
        .into_response()
    })
}

/// `POST /v1/elections/{election_id}/voting-root`: the administration's signature on exactly the
/// frozen draft. Voting opens with it (at the manifest's voting start, or at once if that has passed).
pub async fn voting_root(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
    body: Bytes,
) -> AppResult<Json<Ack>> {
    type AnyRequest = Profiled<VotingRootRequest, wide::VotingRootRequest>;
    let id = parse_election_id(&election_id)?;
    let request: AnyRequest = parse_body(&body, |r: &AnyRequest| match r {
        Profiled::Narrow(r) => r.v,
        Profiled::Wide(r) => r.v,
    })
    .map_err(|e| state.refuse(e))?;
    let forbidden = || {
        state.refuse(AppError::new(
            ErrorCode::Forbidden,
            "voting root is not signed by the administration",
        ))
    };
    // The signed root's election, and its canonical bytes.
    let (root_election, bytes) = match &request {
        Profiled::Narrow(r) => (
            r.root
                .verify(&state.admin_key)
                .map_err(|_| forbidden())?
                .election_id,
            to_canonical_bytes(&r.root),
        ),
        Profiled::Wide(r) => (
            r.root
                .verify(&state.admin_key)
                .map_err(|_| forbidden())?
                .election_id,
            to_canonical_bytes(&r.root),
        ),
    };
    let bytes = bytes.map_err(|_| AppError::internal())?;
    if root_election != id {
        return Err(state.refuse(AppError::bad_request("voting root is for another election")));
    }

    let mut tx = state.pool.begin().await?;
    let election = store::require(&mut *tx, &id, Lock::Update).await?;
    if request.is_wide() != election.is_wide() {
        return Err(state.refuse(AppError::bad_request(crate::commitments::OTHER_PROFILE)));
    }
    let Some((draft, stored_leaves)) = frozen(&mut *tx, &election.key()).await? else {
        return Err(state.refuse(AppError::wrong_phase("the voting tree is not frozen yet")));
    };
    // The administration signed exactly the frozen draft.
    let same = match &request {
        Profiled::Narrow(r) => decode::<VotingRoot>(&draft)? == r.root.statement,
        Profiled::Wide(r) => {
            decode::<zkv_core::statement::wide::VotingRoot>(&draft)? == r.root.statement
        }
    };
    if !same {
        return Err(state.refuse(AppError::new(
            ErrorCode::Conflict,
            "voting root differs from the frozen voting tree",
        )));
    }
    if election.voting_root.is_some() {
        // Already handed in; it signed the same draft, so this is a repeat.
        return Ok(Json(Ack::default()));
    }
    sqlx::query("UPDATE elections SET voting_root = $2 WHERE election_id = $1")
        .bind(election.key())
        .bind(&bytes)
        .execute(&mut *tx)
        .await?;
    // The signed tree, exactly as devices get it from GET .../voting-tree: every C_e with its permit.
    let key = election.key();
    let tree_bytes = match request {
        Profiled::Narrow(r) => to_canonical_bytes(&VotingTree {
            v: API_VERSION,
            root: r.root,
            leaves: store::leaves_with_permits(&mut *tx, &key, &stored_leaves, store::narrow_leaf)
                .await?,
        }),
        Profiled::Wide(r) => to_canonical_bytes(&wide::VotingTree {
            v: API_VERSION,
            root: r.root,
            leaves: store::leaves_with_permits(&mut *tx, &key, &stored_leaves, store::wide_leaf)
                .await?,
        }),
    }
    .map_err(|_| AppError::internal())?;
    arweave::publish(&mut tx, &id, Kind::VotingTree, Part::Only, &tree_bytes)
        .await
        .map_err(db_error)?;
    record(&mut tx, &state, Action::SignVotingRoot, &id, &[]).await?;
    tx.commit().await?;
    state.log(&format!("election {}: voting root signed", id.to_hex()));
    Ok(Json(Ack::default()))
}

/// `GET /v1/elections/{election_id}/voting-tree`: the signed root with every leaf and its permit.
/// Devices check it with `zkv_api::voting::verify_voting_tree` (or its BabyBear⁸ twin) and prove against
/// it. Fixed once signed, so caches (and the relay) may keep it.
pub async fn voting_tree(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Response> {
    let id = parse_election_id(&election_id)?;
    let election = store::require(&state.pool, &id, Lock::None).await?;
    let key = election.key();
    let (Some(root), Some((_, leaves))) = (&election.voting_root, frozen(&state.pool, &key).await?)
    else {
        return Err(AppError::wrong_phase("the voting tree is not signed yet"));
    };
    Ok(if election.is_wide() {
        immutable(wide::VotingTree {
            v: API_VERSION,
            root: decode(root)?,
            leaves: store::leaves_with_permits(&state.pool, &key, &leaves, store::wide_leaf)
                .await?,
        })
    } else {
        immutable(VotingTree {
            v: API_VERSION,
            root: decode(root)?,
            leaves: store::leaves_with_permits(&state.pool, &key, &leaves, store::narrow_leaf)
                .await?,
        })
    })
}

/// `GET /v1/elections/{election_id}/result/draft`: what the administration checks (with verifier-cli, on
/// the result folder) and signs.
pub async fn result_draft(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Response> {
    let id = parse_election_id(&election_id)?;
    let election = store::require(&state.pool, &id, Lock::None).await?;
    const NOT_YET: &str = "the election is not aggregated yet";
    Ok(if election.is_wide() {
        let Some((result, _)) = stored_result_wide(&state.pool, &id)
            .await
            .map_err(db_error)?
        else {
            return Err(AppError::wrong_phase(NOT_YET));
        };
        Json(wide::ResultDraft {
            v: API_VERSION,
            result,
        })
        .into_response()
    } else {
        let Some((result, _)) = stored_result(&state.pool, &id).await.map_err(db_error)? else {
            return Err(AppError::wrong_phase(NOT_YET));
        };
        Json(ResultDraft {
            v: API_VERSION,
            result,
        })
        .into_response()
    })
}

/// `GET /v1/elections/{election_id}/result`: the result once the administration signed it.
pub async fn signed_result(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Response> {
    let id = parse_election_id(&election_id)?;
    let election = store::require(&state.pool, &id, Lock::None).await?;
    const NOT_YET: &str = "the result is not signed yet";
    Ok(if election.is_wide() {
        let Some((_, Some(result))) = stored_result_wide(&state.pool, &id)
            .await
            .map_err(db_error)?
        else {
            return Err(AppError::wrong_phase(NOT_YET));
        };
        Json(wide::ResultResponse {
            v: API_VERSION,
            result,
        })
        .into_response()
    } else {
        let Some((_, Some(result))) = stored_result(&state.pool, &id).await.map_err(db_error)?
        else {
            return Err(AppError::wrong_phase(NOT_YET));
        };
        Json(ResultResponse {
            v: API_VERSION,
            result,
        })
        .into_response()
    })
}

/// `GET /v1/elections/{election_id}/publication`: which of the election's items are on Arweave (and
/// their ids), and whether the result is on Ethereum. Ballot proofs are only counted: their rows are
/// named by N_e.
pub async fn publication(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Json<Publication>> {
    let id = parse_election_id(&election_id)?;
    store::require(&state.pool, &id, Lock::None).await?;
    zkv_db::voting::publication(&state.pool, &id)
        .await
        .map(Json)
        .map_err(db_error)
}

/// `POST /v1/elections/{election_id}/result`: the administration's signature on exactly the draft. It
/// queues the `chain_write` job (the aggregator writes the result packet to Ethereum and publishes it on
/// Arweave); the election becomes final once both are done.
pub async fn result(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
    body: Bytes,
) -> AppResult<Json<Ack>> {
    type AnyRequest = Profiled<ResultRequest, wide::ResultRequest>;
    let id = parse_election_id(&election_id)?;
    let request: AnyRequest = parse_body(&body, |r: &AnyRequest| match r {
        Profiled::Narrow(r) => r.v,
        Profiled::Wide(r) => r.v,
    })
    .map_err(|e| state.refuse(e))?;
    let forbidden = || {
        state.refuse(AppError::new(
            ErrorCode::Forbidden,
            "result is not signed by the administration",
        ))
    };
    let result_election = match &request {
        Profiled::Narrow(r) => {
            r.result
                .verify(&state.admin_key)
                .map_err(|_| forbidden())?
                .election_id
        }
        Profiled::Wide(r) => {
            r.result
                .verify(&state.admin_key)
                .map_err(|_| forbidden())?
                .election_id
        }
    };
    if result_election != id {
        return Err(state.refuse(AppError::bad_request("result is for another election")));
    }

    let mut tx = state.pool.begin().await?;
    let election = store::require(&mut *tx, &id, Lock::Update).await?;
    if request.is_wide() != election.is_wide() {
        return Err(state.refuse(AppError::bad_request(crate::commitments::OTHER_PROFILE)));
    }
    const NOT_YET: &str = "the election is not aggregated yet";
    // The administration signed exactly the stored draft; `stored` is whether it already did.
    let (same, stored, bytes) = match &request {
        Profiled::Narrow(r) => {
            let Some((draft, stored)) = stored_result(&mut *tx, &id).await.map_err(db_error)?
            else {
                return Err(state.refuse(AppError::wrong_phase(NOT_YET)));
            };
            (
                draft == r.result.statement,
                stored.is_some(),
                to_canonical_bytes(&r.result),
            )
        }
        Profiled::Wide(r) => {
            let Some((draft, stored)) =
                stored_result_wide(&mut *tx, &id).await.map_err(db_error)?
            else {
                return Err(state.refuse(AppError::wrong_phase(NOT_YET)));
            };
            (
                draft == r.result.statement,
                stored.is_some(),
                to_canonical_bytes(&r.result),
            )
        }
    };
    if !same {
        return Err(state.refuse(AppError::new(
            ErrorCode::Conflict,
            "result differs from the aggregated result",
        )));
    }
    if stored {
        // Already handed in; it signed the same draft, so this is a repeat.
        return Ok(Json(Ack::default()));
    }
    let bytes = bytes.map_err(|_| AppError::internal())?;
    sqlx::query("UPDATE results SET signed_result = $2 WHERE election_id = $1")
        .bind(id.to_bytes().as_slice())
        .bind(&bytes)
        .execute(&mut *tx)
        .await?;
    zkv_db::enqueue(
        &mut *tx,
        zkv_db::JobKind::ChainWrite,
        &ElectionJob {
            election_id: id.to_hex(),
        },
    )
    .await
    .map_err(db_error)?;
    record(&mut tx, &state, Action::SignResult, &id, &[]).await?;
    tx.commit().await?;
    state.log(&format!(
        "election {}: result signed; writing it to the chain",
        id.to_hex()
    ));
    Ok(Json(Ack::default()))
}

/// Payload of the per-election jobs (`aggregate`, `chain_write`): the election id, lowercase hex.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ElectionJob {
    pub election_id: String,
}

/// Whether `election` takes commitments now: its eligibility tree is in, it is in the preparation
/// phase, and the preparation has started and not ended (at the announced time, or at the earlier one the
/// administration signed).
pub fn accepts_commitments(election: &store::Election, now: u64) -> bool {
    let s = election.manifest().schedule;
    election.phase == ElectionPhase::Preparation
        && election.eligibility_root.is_some()
        && s.preparation_start <= now
        && now < election.preparation_ends_at()
}

/// Whether `election` takes ballots now: voting is open (signed root) and inside the voting window.
pub fn accepts_ballots(election: &store::Election, now: u64) -> bool {
    let s = election.manifest().schedule;
    election.phase == ElectionPhase::Voting
        && election.voting_root.is_some()
        && s.voting_start <= now
        && now < s.voting_end
}
