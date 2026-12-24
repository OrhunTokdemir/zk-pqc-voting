// SPDX-License-Identifier: MIT OR Apache-2.0

//! The admin API as the browser may use it: a fixed list of requests, passed on with the admin API's own
//! session cookie, which stays in this process.
//!
//! Not on the list: login, session and logout (they would hand out or end that cookie's session), and the
//! result folder (only the checks before the signature need it). An address is never passed on as it came:
//! ids and numbers are read and written anew, so no request reaches another path.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Router};
use zkv_api::ErrorCode;
use zkv_api::admin::AuditQuery;
use zkv_core::ElectionId;
use zkv_net::http::error::{AppError, AppResult};

use super::Panel;
use super::session::Access;
use crate::clients::Failure;

/// Passes one request on and returns the admin API's status and JSON body, and nothing else of its answer.
async fn forward(
    panel: &Panel,
    access: &Access,
    path: &str,
    body: Option<Bytes>,
) -> AppResult<Response> {
    let (status, body) = access
        .admin
        .forward(path, body, access.background)
        .await
        .map_err(|e: Failure| AppError::new(ErrorCode::Unavailable, &e.into_text()))?;
    if status == StatusCode::UNAUTHORIZED {
        return Err(panel.session_is_over(&access.cookie));
    }
    Ok((status, [(header::CONTENT_TYPE, "application/json")], body).into_response())
}

/// An election id of an address, written anew.
fn election(id: &str) -> AppResult<String> {
    ElectionId::from_hex(id)
        .map(|id| id.to_hex())
        .map_err(|_| AppError::malformed())
}

/// The requests that are passed on, but for `/v1/admin/drafts`, which has a body limit of its own.
pub(super) fn routes() -> Router<Arc<Panel>> {
    /// A `GET` without parameters.
    macro_rules! read {
        ($path:literal) => {
            get(
                |State(panel): State<Arc<Panel>>, Extension(access): Extension<Access>| async move {
                    forward(&panel, &access, $path, None).await
                },
            )
        };
    }
    /// A `GET` of one election's (or draft's) page.
    macro_rules! read_election {
        ($before:literal, $after:literal) => {
            get(
                |State(panel): State<Arc<Panel>>,
                 Extension(access): Extension<Access>,
                 Path(id): Path<String>| async move {
                    let path = format!(concat!($before, "{}", $after), election(&id)?);
                    forward(&panel, &access, &path, None).await
                },
            )
        };
    }
    Router::new()
        .route(
            "/v1/admin/drafts/{election_id}",
            read_election!("/v1/admin/drafts/", ""),
        )
        .route("/v1/admin/drafts/{election_id}/discard", post(discard))
        .route("/v1/admin/elections", read!("/v1/admin/elections"))
        .route(
            "/v1/admin/elections/{election_id}",
            read_election!("/v1/admin/elections/", ""),
        )
        .route(
            "/v1/admin/elections/{election_id}/progress",
            read_election!("/v1/admin/elections/", "/progress"),
        )
        .route(
            "/v1/admin/elections/{election_id}/report",
            read_election!("/v1/admin/elections/", "/report"),
        )
        .route(
            "/v1/admin/elections/{election_id}/tally",
            read_election!("/v1/admin/elections/", "/tally"),
        )
        .route(
            "/v1/admin/elections/{election_id}/allow-spending",
            post(allow_spending),
        )
        .route("/v1/admin/jobs/failed", read!("/v1/admin/jobs/failed"))
        .route("/v1/admin/jobs/{id}/requeue", post(requeue))
        .route("/v1/admin/wallets", read!("/v1/admin/wallets"))
        .route("/v1/admin/keys", read!("/v1/admin/keys"))
        .route("/v1/admin/audit", get(audit))
}

/// `GET /v1/admin/drafts`.
pub(super) async fn drafts(
    State(panel): State<Arc<Panel>>,
    Extension(access): Extension<Access>,
) -> AppResult<Response> {
    forward(&panel, &access, "/v1/admin/drafts", None).await
}

/// `POST /v1/admin/drafts`: the wizard's new election. It is only a draft: it is published by a signature
/// that shows its whole content first.
pub(super) async fn create_draft(
    State(panel): State<Arc<Panel>>,
    Extension(access): Extension<Access>,
    body: Bytes,
) -> AppResult<Response> {
    forward(&panel, &access, "/v1/admin/drafts", Some(body)).await
}

async fn discard(
    State(panel): State<Arc<Panel>>,
    Extension(access): Extension<Access>,
    Path(id): Path<String>,
    body: Bytes,
) -> AppResult<Response> {
    let path = format!("/v1/admin/drafts/{}/discard", election(&id)?);
    forward(&panel, &access, &path, Some(body)).await
}

/// One more step of spending on Sepolia for an election that waits at its limit (test money only).
async fn allow_spending(
    State(panel): State<Arc<Panel>>,
    Extension(access): Extension<Access>,
    Path(id): Path<String>,
    body: Bytes,
) -> AppResult<Response> {
    let path = format!("/v1/admin/elections/{}/allow-spending", election(&id)?);
    forward(&panel, &access, &path, Some(body)).await
}

async fn requeue(
    State(panel): State<Arc<Panel>>,
    Extension(access): Extension<Access>,
    Path(id): Path<i64>,
    body: Bytes,
) -> AppResult<Response> {
    let path = format!("/v1/admin/jobs/{id}/requeue");
    forward(&panel, &access, &path, Some(body)).await
}

async fn audit(
    State(panel): State<Arc<Panel>>,
    Extension(access): Extension<Access>,
    Query(query): Query<AuditQuery>,
) -> AppResult<Response> {
    let path = query.path().ok_or_else(AppError::malformed)?;
    forward(&panel, &access, &path, None).await
}
