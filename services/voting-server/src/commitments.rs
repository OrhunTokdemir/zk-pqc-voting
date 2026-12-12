// SPDX-License-Identifier: MIT OR Apache-2.0

//! Commitments: C_e inside e-Devlet's permit, with the eligibility proof (proof 1), during preparation.
//!
//! Cheap checks first, nothing recorded if one fails: strict body; election known, eligibility tree in,
//! inside the preparation window; permit signed by the manifest's e-Devlet key (it names the election
//! and C_e); proof bytes a canonical proof; pending limits. A C_e that is already accepted gets
//! `accepted` back without a new row. Otherwise the commitment is recorded as `pending` with a
//! `verify_commitment` job, and the worker decides: the proof against the eligibility root, and whether
//! another copy of the same C_e was accepted first (`duplicate`).

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use serde_json::json;
use zkv_api::API_VERSION;
use zkv_api::voting::{
    CommitmentRequest, CommitmentResponse, CommitmentState, CommitmentStatusRequest,
};
use zkv_core::codec::to_canonical_bytes;
use zkv_db::JobKind;

use crate::elections::accepts_commitments;
use crate::error::{AppError, AppResult};
use crate::store::{self, Lock, queue_error};
use crate::{
    AppState, Counters, DECISION_WAIT, MAX_PENDING_PER_ELECTION, MAX_PENDING_PER_VALUE, parse_body,
};

const CLOSED: &str = "commitments are accepted only during the preparation period";

/// `POST /v1/commitments`.
pub async fn submit(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> AppResult<Json<CommitmentResponse>> {
    let request: CommitmentRequest =
        parse_body(&body, |r: &CommitmentRequest| r.v).map_err(|e| state.refuse(e))?;
    let id = request.permit.statement.election_id;
    let commitment = request.permit.statement.commitment;
    let election = store::require(&state.pool, &id, Lock::None).await?;
    if !accepts_commitments(&election, state.now()) {
        return Err(state.refuse(AppError::wrong_phase(CLOSED)));
    }
    if request
        .permit
        .verify(&election.manifest().keys.e_devlet)
        .is_err()
    {
        return Err(state.refuse(AppError::bad_request("permit is not signed by e-Devlet")));
    }

    let key = election.key();
    let c = commitment.digest().to_bytes().to_vec();
    let answer = |state| {
        Json(CommitmentResponse {
            v: API_VERSION,
            commitment,
            state,
        })
    };
    let accepted: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM commitments \
                        WHERE election_id = $1 AND commitment = $2 AND state = 'accepted')",
    )
    .bind(&key)
    .bind(&c)
    .fetch_one(&state.pool)
    .await?;
    if accepted {
        return Ok(answer(CommitmentState::Accepted));
    }
    if zkv_circuits::stark::decode_canonical(&request.proof.0).is_none() {
        return Err(state.refuse(AppError::bad_request("proof is not valid")));
    }
    let (all, same): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE commitment = $2) FROM commitments \
         WHERE election_id = $1 AND state = 'pending'",
    )
    .bind(&key)
    .bind(&c)
    .fetch_one(&state.pool)
    .await?;
    if all >= MAX_PENDING_PER_ELECTION || same >= MAX_PENDING_PER_VALUE {
        return Err(state.refuse(AppError::unavailable()));
    }
    let permit = to_canonical_bytes(&request.permit).map_err(|_| AppError::internal())?;

    // Record it, under a share lock on the election: the tree cannot be frozen in between, and a
    // freeze that came first is seen here.
    let mut tx = state.pool.begin().await?;
    let election = store::require(&mut *tx, &id, Lock::Share).await?;
    let frozen: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM voting_trees WHERE election_id = $1)")
            .bind(&key)
            .fetch_one(&mut *tx)
            .await?;
    if frozen || !accepts_commitments(&election, state.now()) {
        return Err(state.refuse(AppError::wrong_phase(CLOSED)));
    }
    let row: i64 = sqlx::query_scalar(
        "INSERT INTO commitments (election_id, commitment, permit, proof) \
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(&key)
    .bind(&c)
    .bind(&permit)
    .bind(&request.proof.0)
    .fetch_one(&mut *tx)
    .await?;
    zkv_db::enqueue(&mut *tx, JobKind::VerifyCommitment, &json!({ "id": row }))
        .await
        .map_err(queue_error)?;
    // Listen before committing: the worker can only see the job after the commit.
    let ticket = state.decisions.register("commitments", row);
    tx.commit().await?;
    Counters::bump(&state.counters.commitments_recorded);

    ticket.wait(DECISION_WAIT).await;
    let (s, reason): (String, Option<String>) =
        sqlx::query_as("SELECT state, reject_reason FROM commitments WHERE id = $1")
            .bind(row)
            .fetch_one(&state.pool)
            .await?;
    let decided =
        CommitmentState::from_row(&s, reason.as_deref()).ok_or_else(AppError::internal)?;
    Ok(answer(decided))
}

/// `POST /v1/commitments/status`: accepted if any copy was accepted, else pending if one is pending,
/// else the latest rejection; 404 if this C_e was never recorded for the election.
pub async fn status(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> AppResult<Json<CommitmentResponse>> {
    let request: CommitmentStatusRequest =
        parse_body(&body, |r: &CommitmentStatusRequest| r.v).map_err(|e| state.refuse(e))?;
    let row: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT state, reject_reason FROM commitments WHERE election_id = $1 AND commitment = $2 \
         ORDER BY state = 'accepted' DESC, state = 'pending' DESC, id DESC LIMIT 1",
    )
    .bind(request.election_id.to_bytes().as_slice())
    .bind(request.commitment.digest().to_bytes().as_slice())
    .fetch_optional(&state.pool)
    .await?;
    let Some((s, reason)) = row else {
        return Err(AppError::not_found());
    };
    Ok(Json(CommitmentResponse {
        v: API_VERSION,
        commitment: request.commitment,
        state: CommitmentState::from_row(&s, reason.as_deref()).ok_or_else(AppError::internal)?,
    }))
}
