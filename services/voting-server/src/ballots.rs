// SPDX-License-Identifier: MIT OR Apache-2.0

//! Ballots: (N_e, vote) with the ballot proof (proof 2), while voting is open.
//!
//! Cheap checks first, nothing recorded if one fails: strict body; election known and voting open; vote
//! one of the manifest's choices; N_e not counted yet (409: the device asks for its receipt with
//! `/v1/ballots/status`); proof bytes a canonical proof; pending limits. Then the ballot is recorded as
//! `pending` with a sequence number and a `verify_ballot` job, and the worker decides by the sequential
//! rule (task.md §3.5): among the ballots with the same N_e, the valid one with the smallest sequence
//! number counts, whichever verification finishes first; an invalid proof does not use N_e up. Ballots of
//! one N_e are recorded one after the other, so the numbers the worker sees have no gap that fills later.
//!
//! **The 409 never rests on an unverified proof.** "Counted" means a ballot of this N_e whose proof the
//! worker has verified as valid (state `verified` or later). A ballot that is still `pending` (not
//! verified yet) or `rejected` (invalid proof) never causes a 409: the new ballot is recorded and decided
//! by the rule above, so a ballot that merely arrived first cannot block a later valid one
//! (tests/ballots.rs). A later ballot refused this way could not have counted anyway: the counted one
//! came first. That a voter is counted at most once does not depend on this check: the aggregate proof
//! requires strictly increasing N_e and the chain's `NullifierRegistry` refuses a repeated or unordered
//! N_e.
//!
//! A BabyBear⁸ election takes the wide bodies (`zkv_api::wide`: wide N_e, BabyBear⁸ proof) and answers with
//! BabyBear⁸ receipts; a body of the other profile is refused first (docs/decisions.md, "Faz 11b").

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use serde_json::json;
use zkv_api::voting::{BallotRequest, BallotResponse, BallotState, BallotStatusRequest};
use zkv_api::wide::{self, Profiled};
use zkv_api::{API_VERSION, ErrorCode};
use zkv_core::codec::from_canonical_bytes;
use zkv_db::JobKind;

use crate::elections::accepts_ballots;
use crate::error::{AppError, AppResult};
use crate::store::{self, Lock, db_error};
use crate::{
    AppState, Counters, DECISION_WAIT, MAX_PENDING_PER_ELECTION, MAX_PENDING_PER_VALUE, parse_body,
};

const CLOSED: &str = "ballots are accepted only while voting is open";

type AnyRequest = Profiled<BallotRequest, wide::BallotRequest>;
type AnyStatusRequest = Profiled<BallotStatusRequest, wide::BallotStatusRequest>;
type AnyResponse = Profiled<BallotResponse, wide::BallotResponse>;

/// A ballot row as the answer shows it, with the receipt of the request's profile.
fn answer(
    wide: bool,
    state: &str,
    reason: Option<&str>,
    receipt: Option<Vec<u8>>,
) -> AppResult<AnyResponse> {
    let state = BallotState::from_row(state, reason).ok_or_else(AppError::internal)?;
    let bad = |_| AppError::internal();
    Ok(if wide {
        Profiled::Wide(wide::BallotResponse {
            v: API_VERSION,
            state,
            receipt: receipt
                .map(|r| from_canonical_bytes(&r))
                .transpose()
                .map_err(bad)?,
        })
    } else {
        Profiled::Narrow(BallotResponse {
            v: API_VERSION,
            state,
            receipt: receipt
                .map(|r| from_canonical_bytes(&r))
                .transpose()
                .map_err(bad)?,
        })
    })
}

/// `POST /v1/ballots`.
pub async fn submit(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> AppResult<Json<AnyResponse>> {
    // The start of the recording, for `submission_record_seconds` (crate::decided).
    let started = std::time::Instant::now();
    let request: AnyRequest = parse_body(&body, |r: &AnyRequest| match r {
        Profiled::Narrow(r) => r.v,
        Profiled::Wide(r) => r.v,
    })
    .map_err(|e| state.refuse(e))?;
    // What the rest needs, whatever the profile: the election, N_e's bytes, the vote, the proof bytes and
    // whether they decode as a proof of the profile.
    let (id, n, request_vote, proof, decodes) = match &request {
        Profiled::Narrow(r) => (
            r.election_id,
            r.nullifier.digest().to_bytes().to_vec(),
            r.vote,
            &r.proof.0,
            zkv_circuits::stark::decode_canonical(&r.proof.0).is_some(),
        ),
        Profiled::Wide(r) => (
            r.election_id,
            r.nullifier.digest().to_bytes().to_vec(),
            r.vote,
            &r.proof.0,
            zkv_circuits::stark_bb8::decode_canonical(&r.proof.0).is_some(),
        ),
    };
    let wide = request.is_wide();
    let election = store::require(&state.pool, &id, Lock::None).await?;
    if wide != election.is_wide() {
        return Err(state.refuse(AppError::bad_request(crate::commitments::OTHER_PROFILE)));
    }
    if !accepts_ballots(&election, state.now()) {
        return Err(state.refuse(AppError::wrong_phase(CLOSED)));
    }
    if !election.manifest().is_valid_vote(request_vote) {
        return Err(state.refuse(AppError::bad_request("vote is not one of the choices")));
    }
    let key = election.key();
    // Only a ballot whose proof was verified as valid counts here (`pending` and `rejected` excluded).
    let counted: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ballots WHERE election_id = $1 AND nullifier = $2 \
                        AND state NOT IN ('pending', 'rejected'))",
    )
    .bind(&key)
    .bind(&n)
    .fetch_one(&state.pool)
    .await?;
    if counted {
        return Err(state.refuse(AppError::new(
            ErrorCode::Conflict,
            "a ballot with this nullifier was already counted",
        )));
    }
    if !decodes {
        return Err(state.refuse(AppError::bad_request("proof is not valid")));
    }
    let (all, same): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE nullifier = $2) FROM ballots \
         WHERE election_id = $1 AND state = 'pending'",
    )
    .bind(&key)
    .bind(&n)
    .fetch_one(&state.pool)
    .await?;
    if all >= MAX_PENDING_PER_ELECTION || same >= MAX_PENDING_PER_VALUE {
        return Err(state.refuse(AppError::unavailable()));
    }

    // Record it under a share lock on the election, so closing cannot happen in between.
    let mut tx = state.pool.begin().await?;
    let election = store::require(&mut *tx, &id, Lock::Share).await?;
    if !accepts_ballots(&election, state.now()) {
        return Err(state.refuse(AppError::wrong_phase(CLOSED)));
    }
    // One ballot of an N_e at a time, from its number to the commit: the worker never sees a ballot while one
    // with a smaller number is still being recorded (`zkv_db::locks`).
    zkv_db::locks::nullifier(&mut tx, &key, &n).await?;
    // The vote is below the manifest's choice count (at most 256), so it fits.
    let vote = i32::try_from(request_vote.0).map_err(|_| AppError::internal())?;
    let seq: i64 = sqlx::query_scalar(
        "INSERT INTO ballots (election_id, nullifier, vote, proof) VALUES ($1, $2, $3, $4) \
         RETURNING seq",
    )
    .bind(&key)
    .bind(&n)
    .bind(vote)
    .bind(proof)
    .fetch_one(&mut *tx)
    .await?;
    zkv_db::enqueue(&mut *tx, JobKind::VerifyBallot, &json!({ "seq": seq }))
        .await
        .map_err(db_error)?;
    let ticket = state.decisions.register("ballots", seq);
    tx.commit().await?;
    ticket.recorded(started);
    Counters::bump(&state.counters.ballots_recorded);

    ticket.wait(DECISION_WAIT).await;
    let (s, reason, receipt): (String, Option<String>, Option<Vec<u8>>) =
        sqlx::query_as("SELECT state, reject_reason, receipt FROM ballots WHERE seq = $1")
            .bind(seq)
            .fetch_one(&state.pool)
            .await?;
    Ok(Json(answer(wide, &s, reason.as_deref(), receipt)?))
}

/// `POST /v1/ballots/status`: the counted ballot with its receipt if there is one, else a pending one,
/// else the latest rejection; 404 if this N_e never voted in the election.
pub async fn status(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> AppResult<Json<AnyResponse>> {
    let request: AnyStatusRequest = parse_body(&body, |r: &AnyStatusRequest| match r {
        Profiled::Narrow(r) => r.v,
        Profiled::Wide(r) => r.v,
    })
    .map_err(|e| state.refuse(e))?;
    let (election_id, n) = match &request {
        Profiled::Narrow(r) => (r.election_id, r.nullifier.digest().to_bytes().to_vec()),
        Profiled::Wide(r) => (r.election_id, r.nullifier.digest().to_bytes().to_vec()),
    };
    // An N_e of the other profile never voted in this election: 404 like any unknown N_e.
    let row: Option<(String, Option<String>, Option<Vec<u8>>)> = sqlx::query_as(
        "SELECT state, reject_reason, receipt FROM ballots WHERE election_id = $1 AND nullifier = $2 \
         ORDER BY state NOT IN ('pending', 'rejected') DESC, state = 'pending' DESC, seq DESC LIMIT 1",
    )
    .bind(election_id.to_bytes().as_slice())
    .bind(&n)
    .fetch_optional(&state.pool)
    .await?;
    let Some((s, reason, receipt)) = row else {
        return Err(AppError::not_found());
    };
    Ok(Json(answer(
        request.is_wide(),
        &s,
        reason.as_deref(),
        receipt,
    )?))
}
