// SPDX-License-Identifier: MIT OR Apache-2.0

//! The survey after the result (docs/decisions.md, "Ankette başkasının adına yanıt" and "Anket — teknik"):
//! the owner of a counted ballot says whether it was counted as cast (`confirm`) or not (`dispute`).
//!
//! - **Only the owner answers.** Every N_e is public after the result, so an answer carries a survey proof:
//!   the ballot circuit proven again, the answer bound into its transcript (`zkv_circuits::stark`). Without
//!   the s behind the N_e there is no such proof, and a published ballot proof is not one.
//! - **The first valid answer is final.** Later ones, valid or not, change nothing; a valid one learns which
//!   answer stands.
//! - **Nothing but (election, N_e, answer) is kept.** The proof is verified here and dropped: unlike ballots,
//!   nothing waits in a queue, so an invalid answer never reaches the database. At most
//!   [`SURVEY_CHECKS`] verifications run at once; others wait up to [`SURVEY_WAIT`], then are answered
//!   "busy". Requests come only through the relay, whose rate limits apply. No line is logged.
//! - **Only totals are published** (`GET /v1/elections/{id}/survey`); they rest on this server's word.

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use zkv_api::voting::{ElectionPhase, SurveyAnswer, SurveyRequest, SurveyResponse, SurveyTotals};
use zkv_api::wide::{self, Profiled};
use zkv_api::{API_VERSION, ErrorCode};
use zkv_circuits::stark::{self, SurveyPublic};
use zkv_circuits::stark_bb8;
use zkv_core::statement::{Signed, VotingRoot};

use crate::error::{AppError, AppResult};
use crate::store::{self, Lock, db_error, parse_election_id};
use crate::{AppState, parse_body};

/// Survey proofs verified at once (each takes a core for a few milliseconds).
pub const SURVEY_CHECKS: usize = 2;
/// How long an answer waits for a free verification before it is told "busy": a burst of answers is
/// verified one after the other instead of refused.
pub const SURVEY_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

const NOT_FINAL: &str = "the survey opens when the result is final";

fn circuit_answer(answer: SurveyAnswer) -> stark::SurveyAnswer {
    match answer {
        SurveyAnswer::Confirm => stark::SurveyAnswer::Confirm,
        SurveyAnswer::Dispute => stark::SurveyAnswer::Dispute,
    }
}

/// `POST /v1/survey`. A BabyBear⁸ election takes the wide body (wide N_e, BabyBear⁸ survey proof).
pub async fn answer(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> AppResult<Json<SurveyResponse>> {
    type AnyRequest = Profiled<SurveyRequest, wide::SurveyRequest>;
    let request: AnyRequest = parse_body(&body, |r: &AnyRequest| match r {
        Profiled::Narrow(r) => r.v,
        Profiled::Wide(r) => r.v,
    })
    .map_err(|e| state.refuse(e))?;
    let (election_id, n, given) = match &request {
        Profiled::Narrow(r) => (
            r.election_id,
            r.nullifier.digest().to_bytes().to_vec(),
            r.answer,
        ),
        Profiled::Wide(r) => (
            r.election_id,
            r.nullifier.digest().to_bytes().to_vec(),
            r.answer,
        ),
    };
    let election = store::require(&state.pool, &election_id, Lock::None).await?;
    if request.is_wide() != election.is_wide() {
        return Err(state.refuse(AppError::bad_request(crate::commitments::OTHER_PROFILE)));
    }
    let Some(root) = election
        .voting_root
        .as_deref()
        .filter(|_| election.phase == ElectionPhase::Final)
    else {
        return Err(state.refuse(AppError::wrong_phase(NOT_FINAL)));
    };
    let key = election.key();
    // Counted: the N_e is in the final result. Which N_e are is public, so saying it costs nothing.
    let counted: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ballots WHERE election_id = $1 AND nullifier = $2 \
                        AND state = 'final')",
    )
    .bind(&key)
    .bind(&n)
    .fetch_one(&state.pool)
    .await?;
    if !counted {
        return Err(state.refuse(AppError::new(
            ErrorCode::Forbidden,
            "only the owner of a counted ballot can answer",
        )));
    }
    let m = election.manifest();
    let (depth, choices) = (usize::from(m.tree_depth), m.choice_count());
    let invalid = || state.refuse(AppError::bad_request("proof is not valid"));
    // The proof of the election's profile, decoded here and verified below off the request threads.
    let check: Box<dyn FnOnce() -> bool + Send> = match request {
        Profiled::Narrow(r) => {
            let proof = stark::decode_canonical(&r.proof.0).ok_or_else(invalid)?;
            let root: Signed<VotingRoot> =
                store::decoded(Some(root))?.ok_or_else(AppError::internal)?;
            let public = SurveyPublic {
                voting_root: root.statement.root,
                election_id: r.election_id,
                nullifier: r.nullifier,
                answer: circuit_answer(r.answer),
            };
            Box::new(move || stark::verify_survey(&proof, &public, depth, choices).is_ok())
        }
        Profiled::Wide(r) => {
            let proof = stark_bb8::decode_canonical(&r.proof.0).ok_or_else(invalid)?;
            let root: Signed<zkv_core::statement::wide::VotingRoot> =
                store::decoded(Some(root))?.ok_or_else(AppError::internal)?;
            let public = stark_bb8::SurveyPublic {
                voting_root: root.statement.root,
                election_id: r.election_id,
                nullifier: r.nullifier,
                answer: circuit_answer(r.answer),
            };
            Box::new(move || stark_bb8::verify_survey(&proof, &public, depth, choices).is_ok())
        }
    };

    // The proof, off the request threads and bounded.
    let Ok(Ok(_permit)) = tokio::time::timeout(SURVEY_WAIT, state.survey_checks.acquire()).await
    else {
        return Err(state.refuse(AppError::unavailable()));
    };
    let valid = tokio::task::spawn_blocking(check)
        .await
        .map_err(|_| AppError::internal())?;
    if !valid {
        return Err(invalid());
    }

    // The first valid answer stays; a later one learns which.
    let inserted: Option<String> = sqlx::query_scalar(
        "INSERT INTO poll_responses (election_id, nullifier, answer) VALUES ($1, $2, $3) \
         ON CONFLICT DO NOTHING RETURNING answer",
    )
    .bind(&key)
    .bind(&n)
    .bind(given.as_str())
    .fetch_optional(&state.pool)
    .await?;
    let (stands, first) = match inserted {
        Some(answer) => (answer, true),
        None => (
            sqlx::query_scalar(
                "SELECT answer FROM poll_responses WHERE election_id = $1 AND nullifier = $2",
            )
            .bind(&key)
            .bind(&n)
            .fetch_one(&state.pool)
            .await?,
            false,
        ),
    };
    Ok(Json(SurveyResponse {
        v: API_VERSION,
        answer: SurveyAnswer::from_name(&stands).ok_or_else(AppError::internal)?,
        first,
    }))
}

/// `GET /v1/elections/{election_id}/survey`.
pub async fn totals(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Json<SurveyTotals>> {
    let id = parse_election_id(&election_id)?;
    let election = store::require(&state.pool, &id, Lock::None).await?;
    let (confirm, dispute) = zkv_db::voting::survey_totals(&state.pool, &election.key())
        .await
        .map_err(db_error)?
        .ok_or_else(|| AppError::wrong_phase(NOT_FINAL))?;
    let count = |n: i64| u32::try_from(n).map_err(|_| AppError::internal());
    Ok(Json(SurveyTotals {
        v: API_VERSION,
        confirm: count(confirm)?,
        dispute: count(dispute)?,
    }))
}
