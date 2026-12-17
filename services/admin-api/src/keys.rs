// SPDX-License-Identifier: MIT OR Apache-2.0

//! The public keys' fingerprints and the audit log, both reading only.

use std::path::PathBuf;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use zkv_api::API_VERSION;
use zkv_api::admin::{AuditEntry, AuditPage, AuditQuery, KeyFingerprints, OhttpFingerprint};
use zkv_api::ohttp::OhttpKeysResponse;
use zkv_core::ElectionId;
use zkv_db::audit::{self, Action, Filter};
use zkv_net::client::Client;
use zkv_net::http::error::{AppError, AppResult};
use zkv_pq_crypto::hash::sha256;
use zkv_pq_crypto::mldsa::PublicKey;

use crate::AppState;

/// Entries of one audit page.
const PAGE: i64 = 100;

fn fingerprint(key: &PublicKey) -> String {
    hex::encode(sha256(key.as_bytes()))
}

/// Where the gateway's key configuration is read.
pub enum OhttpKeys {
    /// The signed file the gateway is started with (`OHTTP_KEYS_SIGNED_PATH`).
    File(PathBuf),
    /// The gateway itself: in development it signs its configuration at every start.
    Gateway(Client),
}

/// The gateway's key configuration, only if the administration signed it. Why there is none (gateway down,
/// not signed) is not told apart here: devices would refuse both.
async fn ohttp(state: &AppState) -> Option<OhttpFingerprint> {
    let body = match &state.ohttp_keys {
        OhttpKeys::File(path) => tokio::fs::read(path).await.ok()?,
        OhttpKeys::Gateway(gateway) => {
            let (status, body) = gateway.get("/v1/ohttp-keys").await.ok()?;
            status.is_success().then(|| body.to_vec())?
        }
    };
    let answer: OhttpKeysResponse = serde_json::from_slice(&body).ok()?;
    let keys = answer.signed.verify(&state.admin_key).ok()?;
    Some(OhttpFingerprint {
        sha256: hex::encode(sha256(&keys.key_configs.0)),
        not_after: keys.not_after,
    })
}

/// `GET /v1/admin/keys`.
pub async fn fingerprints(State(state): State<Arc<AppState>>) -> Json<KeyFingerprints> {
    Json(KeyFingerprints {
        v: API_VERSION,
        admin: fingerprint(&state.admin_key),
        e_devlet: fingerprint(&state.template.e_devlet),
        server: fingerprint(&state.template.server),
        ohttp: ohttp(&state).await,
    })
}

/// `GET /v1/admin/audit`.
pub async fn audit(
    State(state): State<Arc<AppState>>,
    Query(query): Query<AuditQuery>,
) -> AppResult<Json<AuditPage>> {
    let filter = Filter {
        before: query.before,
        election: query.election_id,
        action: query
            .action
            .map(|a| Action::from_name(&a).ok_or_else(|| AppError::bad_request("unknown action")))
            .transpose()?,
    };
    // One more than shown, to know whether there are older ones.
    let mut rows = audit::page(&state.pool, &filter, PAGE + 1)
        .await
        .map_err(|_| AppError::internal())?;
    let more = rows.len() as i64 > PAGE;
    rows.truncate(PAGE as usize);
    Ok(Json(AuditPage {
        v: API_VERSION,
        entries: rows
            .into_iter()
            .map(|e| AuditEntry {
                id: e.id,
                at: u64::try_from(e.at).unwrap_or(0),
                actor: e.actor.map(hex::encode),
                action: e.action,
                election_id: e.election_id.and_then(|b| ElectionId::from_bytes(&b).ok()),
                detail: e.detail,
            })
            .collect(),
        more,
    }))
}
