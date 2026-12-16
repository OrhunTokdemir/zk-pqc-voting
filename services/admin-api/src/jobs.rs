// SPDX-License-Identifier: MIT OR Apache-2.0

//! Jobs that failed for good (`zkv_db::queue`): shown with their fixed error word, and put back into the
//! queue once the cause is fixed. Until then they hold their election back: a ballot that is not decided
//! keeps it from closing, an upload that failed keeps it from being aggregated.

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use zkv_api::admin::{EmptyRequest, FailedJob, FailedJobs};
use zkv_api::{API_VERSION, Ack};
use zkv_core::ElectionId;
use zkv_db::audit::{self, Action};
use zkv_net::http::error::{AppError, AppResult};
use zkv_net::http::parse_body;

use crate::AppState;

/// Failed jobs shown at once, oldest first.
const MAX_LISTED: i64 = 200;

fn election_of(id: Option<&Vec<u8>>) -> Option<ElectionId> {
    ElectionId::from_bytes(id?).ok()
}

/// `GET /v1/admin/jobs/failed`.
pub async fn failed(State(state): State<Arc<AppState>>) -> AppResult<Json<FailedJobs>> {
    let jobs = zkv_db::queue::failed_jobs(&state.pool, MAX_LISTED)
        .await
        .map_err(|_| AppError::internal())?;
    Ok(Json(FailedJobs {
        v: API_VERSION,
        jobs: jobs
            .into_iter()
            .map(|j| FailedJob {
                id: j.id,
                election_id: election_of(j.election_id.as_ref()),
                kind: j.kind,
                attempts: u32::try_from(j.attempts).unwrap_or(0),
                last_error: j.last_error,
            })
            .collect(),
    }))
}

/// `POST /v1/admin/jobs/{id}/requeue`.
pub async fn requeue(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    body: Bytes,
) -> AppResult<Json<Ack>> {
    parse_body(&body, |r: &EmptyRequest| r.v)?;
    let mut tx = state.pool.begin().await?;
    let job = zkv_db::queue::requeue(&mut tx, id)
        .await
        .map_err(|_| AppError::internal())?
        .ok_or_else(AppError::not_found)?;
    audit::record(
        &mut *tx,
        Some(&state.admin_hash),
        Action::RequeueJob,
        election_of(job.election_id.as_ref()).as_ref(),
        &[
            ("kind", &job.kind),
            ("last_error", job.last_error.as_deref().unwrap_or("")),
        ],
    )
    .await
    .map_err(|_| AppError::internal())?;
    tx.commit().await?;
    Ok(Json(Ack::default()))
}
