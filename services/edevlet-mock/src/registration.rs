// SPDX-License-Identifier: MIT OR Apache-2.0

//! Registration and its status (identified listener). Sessionless: each request carries the identity,
//! the password and (for registration) K, and is authenticated on its own.
//!
//! A registration carries both proof profiles' K from the same secret (docs/decisions.md, "Faz 11b"): they
//! are stored in one row, acknowledged together and replaced together.
//!
//! Order of checks for each request, cheapest first:
//! 1. the body parses strictly and has the right API version;
//! 2. the identity has the `TEST-` shape (a real identity number is refused before anything else);
//! 3. the caller's address and the identity are within their rate limits;
//! 4. an Argon2 slot is free (bounded memory), then the password is verified on a blocking thread;
//!    an unknown identity is verified against a dummy hash, so it costs the same time.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, State};
use zeroize::Zeroizing;
use zkv_api::edevlet::{
    MAX_PASSWORD_BYTES, Password, RegisterRequest, RegisterResponse, StatusRequest, StatusResponse,
};
use zkv_api::{API_VERSION, ErrorCode};
use zkv_core::RegistrationKey;
use zkv_core::derive::wide::RegistrationKey as WideRegistrationKey;
use zkv_core::field::{Digest, WideDigest};
use zkv_core::statement::wide::RegistrationAck as WideRegistrationAck;
use zkv_core::statement::{RegistrationAck, Signed};

use crate::accounts::{is_test_identity, verify_password};
use crate::counters::Counters;
use crate::error::{AppError, AppResult};
use crate::{AppState, SLOT_WAIT, parse_body};

/// Checks identity and password for one request; `Ok` if they match. All failures of the password
/// itself give the same answer ([`AppError::unauthorized`]).
pub async fn authenticate(
    state: &AppState,
    peer: SocketAddr,
    identity: &str,
    password: &Password,
) -> AppResult<()> {
    if !is_test_identity(identity) {
        Counters::bump(&state.counters.rejected_requests);
        return Err(AppError::bad_request(
            "only TEST- identities exist in the mock",
        ));
    }
    if password.expose().len() > MAX_PASSWORD_BYTES {
        Counters::bump(&state.counters.rejected_requests);
        return Err(AppError::bad_request("password is too long"));
    }

    let now = Instant::now();
    let limited = state
        .limiter
        .check_address(peer.ip(), now)
        .and_then(|()| state.limiter.check_identity(identity, now));
    if let Err(secs) = limited {
        Counters::bump(&state.counters.rate_limited);
        return Err(AppError::rate_limited(secs));
    }

    let stored: Option<String> =
        sqlx::query_scalar("SELECT password_hash FROM credentials WHERE identity = $1")
            .bind(identity)
            .fetch_optional(&state.pool)
            .await?;
    let exists = stored.is_some();
    let hash = stored.unwrap_or_else(|| state.dummy_hash.clone());

    // Bounded concurrency: each verification holds ~19 MiB for its duration.
    let slot = tokio::time::timeout(SLOT_WAIT, state.argon2_slots.clone().acquire_owned())
        .await
        .map_err(|_| AppError::unavailable())?
        .map_err(|_| AppError::unavailable())?;
    let candidate = Zeroizing::new(password.expose().to_owned());
    let matches = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        verify_password(&candidate, &hash)
    })
    .await
    .map_err(|_| AppError::internal())?;

    if matches && exists {
        state.limiter.record_success(identity);
        Ok(())
    } else {
        state.limiter.record_failure(identity, Instant::now());
        Counters::bump(&state.counters.wrong_passwords);
        Err(AppError::unauthorized())
    }
}

/// The signed acknowledgements for both keys, with the BabyBear⁴ K's fingerprint.
fn acknowledge(
    state: &AppState,
    key: RegistrationKey,
    key_wide: WideRegistrationKey,
) -> AppResult<RegisterResponse> {
    let acknowledgement = Signed::sign(
        RegistrationAck {
            registration_key: key,
        },
        &state.signer,
    )
    .map_err(|_| AppError::internal())?;
    let acknowledgement_wide = Signed::sign(
        WideRegistrationAck {
            registration_key: key_wide,
        },
        &state.signer,
    )
    .map_err(|_| AppError::internal())?;
    Ok(RegisterResponse {
        v: API_VERSION,
        acknowledgement,
        acknowledgement_wide,
        fingerprint: key.fingerprint(),
    })
}

/// SQLSTATE of a unique violation.
const UNIQUE_VIOLATION: &str = "23505";

fn is_unique_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.code().as_deref() == Some(UNIQUE_VIOLATION))
}

/// `POST /v1/registration`: registers K (both profiles' keys) for the identity. The same keys again are
/// idempotent (fresh acknowledgements); new keys revoke the old ones in the same transaction; a key that was
/// ever registered (by anyone) is refused.
pub async fn register(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    body: Bytes,
) -> AppResult<Json<RegisterResponse>> {
    let request: RegisterRequest = parse_body(&body, |r: &RegisterRequest| r.v)?;
    authenticate(&state, peer, &request.identity, &request.password).await?;

    let (key, key_wide) = (request.registration_key, request.registration_key_wide);
    let key_bytes = key.digest().to_bytes().to_vec();
    let key_wide_bytes = key_wide.digest().to_bytes().to_vec();
    let mut tx = state.pool.begin().await?;
    // Lock the identity's active registration (if any) so two requests for one identity serialize.
    let active: Option<(i64, Vec<u8>, Option<Vec<u8>>)> = sqlx::query_as(
        "SELECT id, registration_key, registration_key_wide FROM registrations \
         WHERE identity = $1 AND NOT revoked FOR UPDATE",
    )
    .bind(&request.identity)
    .fetch_optional(&mut *tx)
    .await?;

    match active {
        Some((_, current, current_wide))
            if current == key_bytes && current_wide.as_deref() == Some(&key_wide_bytes[..]) =>
        {
            // Already the active keys: nothing changes.
        }
        other => {
            if let Some((id, _, _)) = other {
                sqlx::query("UPDATE registrations SET revoked = true WHERE id = $1")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
            }
            let inserted = sqlx::query(
                "INSERT INTO registrations (identity, registration_key, registration_key_wide) \
                 VALUES ($1, $2, $3)",
            )
            .bind(&request.identity)
            .bind(&key_bytes)
            .bind(&key_wide_bytes)
            .execute(&mut *tx)
            .await;
            match inserted {
                Ok(_) => {}
                // This K was registered before (or a concurrent request won): never twice.
                Err(e) if is_unique_violation(&e) => {
                    Counters::bump(&state.counters.rejected_requests);
                    return Err(AppError::new(
                        ErrorCode::Conflict,
                        "this registration key cannot be used; generate a new one",
                    ));
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
    tx.commit().await?;
    Counters::bump(&state.counters.registrations);
    Ok(Json(acknowledge(&state, key, key_wide)?))
}

/// `POST /v1/registration/status`: the identity's active K, so a voter can see whether it was replaced.
pub async fn status(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    body: Bytes,
) -> AppResult<Json<StatusResponse>> {
    let request: StatusRequest = parse_body(&body, |r: &StatusRequest| r.v)?;
    authenticate(&state, peer, &request.identity, &request.password).await?;

    let active: Option<(Vec<u8>, Option<Vec<u8>>)> = sqlx::query_as(
        "SELECT registration_key, registration_key_wide FROM registrations \
         WHERE identity = $1 AND NOT revoked",
    )
    .bind(&request.identity)
    .fetch_optional(&state.pool)
    .await?;
    let (key, key_wide) = match active {
        None => (None, None),
        Some((bytes, wide)) => {
            let key = Digest::from_bytes(&bytes)
                .map(RegistrationKey)
                .map_err(|_| AppError::internal())?;
            let key_wide = wide
                .map(|b| WideDigest::from_bytes(&b).map(WideRegistrationKey))
                .transpose()
                .map_err(|_| AppError::internal())?;
            (Some(key), key_wide)
        }
    };
    Counters::bump(&state.counters.status_queries);
    Ok(Json(StatusResponse {
        v: API_VERSION,
        fingerprint: key.map(|k| k.fingerprint()),
        registration_key: key,
        registration_key_wide: key_wide,
    }))
}
