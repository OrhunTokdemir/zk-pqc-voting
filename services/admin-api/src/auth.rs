// SPDX-License-Identifier: MIT OR Apache-2.0

//! Login and sessions (docs/decisions.md, "Faz 10").
//!
//! 1. `POST challenge`: 32 random bytes, kept in memory for [`CHALLENGE_SECS`], used up by the first login
//!    that names them.
//! 2. `POST login`: `admin-cli` signs the challenge with the administration's key. The answer is a token
//!    that opens one session within [`LINK_SECS`].
//! 3. `POST session`: the token (from the link's `#` part in the browser, or from the tool itself) becomes
//!    a session. The cookie holds another random token; a link that was read over someone's shoulder after
//!    its use is worth nothing.
//!
//! The database keeps only SHA-256 of the two tokens, so reading it gives no session. A session belongs to
//! the administration's key: when the configured key changes, every older session ends.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, Extension, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Json, RequestPartsExt as _};
use zkv_api::admin::{
    AdminLoginRequest, AdminLoginResponse, BACKGROUND_HEADER, CHALLENGE_LEN, ChallengeResponse,
    EmptyRequest, SESSION_COOKIE, SessionInfo, SessionRequest,
};
use zkv_api::{API_VERSION, Ack, ErrorCode};
use zkv_core::domains;
use zkv_db::audit::{self, Action};
use zkv_net::http::error::{AppError, AppResult};
use zkv_net::http::parse_body;
use zkv_pq_crypto::hash::sha256;
use zkv_pq_crypto::mldsa;

use crate::AppState;

/// How long a challenge can be answered.
pub const CHALLENGE_SECS: u64 = 120;
/// How long the one-use token of a login opens a session.
pub const LINK_SECS: u64 = 120;
/// Challenges waiting at once; more are answered "busy".
const MAX_CHALLENGES: usize = 1024;

/// `SESSION_TTL_SECONDS` and `SESSION_IDLE_SECONDS`.
#[derive(Clone, Copy, Debug)]
pub struct SessionLimits {
    /// A session ends after this many seconds at the latest …
    pub ttl: u64,
    /// … and after this many without use.
    pub idle: u64,
}

/// The challenges that were given out and not answered yet, with the time each runs out.
#[derive(Default)]
pub struct Challenges(Mutex<HashMap<String, u64>>);

impl Challenges {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, u64>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A new challenge; `None` while too many wait.
    fn issue(&self, now: u64) -> AppResult<Option<String>> {
        let challenge = random_token()?;
        let mut open = self.lock();
        open.retain(|_, until| *until > now);
        if open.len() >= MAX_CHALLENGES {
            return Ok(None);
        }
        open.insert(challenge.clone(), now + CHALLENGE_SECS);
        Ok(Some(challenge))
    }

    /// Uses `challenge` up. True if it was given out here and has not run out.
    fn take(&self, challenge: &str, now: u64) -> bool {
        self.lock()
            .remove(challenge)
            .is_some_and(|until| until > now)
    }
}

/// 32 random bytes from the operating system, lowercase hex.
fn random_token() -> AppResult<String> {
    let mut bytes = [0u8; CHALLENGE_LEN];
    getrandom::fill(&mut bytes).map_err(|_| AppError::internal())?;
    Ok(hex::encode(bytes))
}

/// What the database keeps of a token.
fn token_hash(token: &str) -> Vec<u8> {
    sha256(token.as_bytes()).to_vec()
}

/// Every refusal of a login, a link or a session looks the same.
fn not_logged_in() -> AppError {
    AppError::new(ErrorCode::Unauthorized, "not logged in")
}

/// A time as PostgreSQL gets it.
pub(crate) fn db_time(t: u64) -> i64 {
    i64::try_from(t).unwrap_or(i64::MAX)
}

/// The login requests' limit per address.
pub async fn login_limit(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    if request.method() == Method::POST
        && let Err(secs) = state.login_limit.check(peer.ip(), Instant::now())
    {
        return AppError::rate_limited(secs).into_response();
    }
    next.run(request).await
}

/// `POST /v1/admin/challenge`.
pub async fn challenge(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> AppResult<Json<ChallengeResponse>> {
    parse_body(&body, |r: &EmptyRequest| r.v)?;
    let challenge = state
        .challenges
        .issue(state.now())?
        .ok_or_else(AppError::unavailable)?;
    Ok(Json(ChallengeResponse {
        v: API_VERSION,
        challenge,
    }))
}

/// `POST /v1/admin/login`: the administration's signature on an open challenge, answered with the one-use
/// token.
pub async fn login(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> AppResult<Json<AdminLoginResponse>> {
    let request: AdminLoginRequest = parse_body(&body, |r: &AdminLoginRequest| r.v)?;
    let now = state.now();
    // Used up even if the signature is wrong: nobody gets two tries on one question.
    if !state.challenges.take(&request.challenge, now) || request.public_key != state.admin_key {
        return Err(not_logged_in());
    }
    mldsa::verify(
        &state.admin_key,
        domains::ADMIN_LOGIN,
        request.challenge.as_bytes(),
        &request.signature,
    )
    .map_err(|_| not_logged_in())?;

    let token = random_token()?;
    let mut tx = state.pool.begin().await?;
    for sql in [
        "DELETE FROM admin_login_links WHERE expires_at <= to_timestamp($1)",
        "DELETE FROM admin_sessions WHERE expires_at <= to_timestamp($1)",
    ] {
        sqlx::query(sql)
            .bind(db_time(now) as f64)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "INSERT INTO admin_login_links (token_hash, admin_key, expires_at) \
         VALUES ($1, $2, to_timestamp($3))",
    )
    .bind(token_hash(&token))
    .bind(state.admin_hash.as_slice())
    .bind(db_time(now + LINK_SECS) as f64)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut *tx,
        Some(&state.admin_hash),
        Action::LoginLink,
        None,
        &[],
    )
    .await
    .map_err(|_| AppError::internal())?;
    tx.commit().await?;
    Ok(Json(AdminLoginResponse {
        v: API_VERSION,
        token,
        expires_in: LINK_SECS,
    }))
}

/// `POST /v1/admin/session`: opens the session a token stands for. The token is used up with it.
pub async fn open_session(State(state): State<Arc<AppState>>, body: Bytes) -> AppResult<Response> {
    let request: SessionRequest = parse_body(&body, |r: &SessionRequest| r.v)?;
    let now = state.now();
    let mut tx = state.pool.begin().await?;
    // Deleting the row is what makes it one use: of two requests at once, the second finds none.
    let valid: Option<bool> = sqlx::query_scalar(
        "DELETE FROM admin_login_links WHERE token_hash = $1 \
         RETURNING admin_key = $2 AND expires_at > to_timestamp($3)",
    )
    .bind(token_hash(&request.token))
    .bind(state.admin_hash.as_slice())
    .bind(db_time(now) as f64)
    .fetch_optional(&mut *tx)
    .await?;
    if valid != Some(true) {
        // Commits the deletion of a token that ran out.
        tx.commit().await?;
        return Err(not_logged_in());
    }
    let session = random_token()?;
    let expires_at = now + state.session.ttl;
    sqlx::query(
        "INSERT INTO admin_sessions (token_hash, admin_key, created_at, last_used_at, expires_at) \
         VALUES ($1, $2, to_timestamp($3), to_timestamp($3), to_timestamp($4))",
    )
    .bind(token_hash(&session))
    .bind(state.admin_hash.as_slice())
    .bind(db_time(now) as f64)
    .bind(db_time(expires_at) as f64)
    .execute(&mut *tx)
    .await?;
    audit::record(&mut *tx, Some(&state.admin_hash), Action::Login, None, &[])
        .await
        .map_err(|_| AppError::internal())?;
    tx.commit().await?;
    let body = info(&state, expires_at);
    with_cookie(Json(body).into_response(), &session, state.session.ttl)
}

fn info(state: &AppState, expires_at: u64) -> SessionInfo {
    SessionInfo {
        v: API_VERSION,
        admin_key: hex::encode(state.admin_hash),
        expires_at,
        idle_seconds: state.session.idle,
    }
}

/// Sets the session cookie (an empty `token` and `max_age` 0 delete it). `Secure`: browsers send it over
/// TLS, or to this machine itself. `Strict`: never with a request another site started.
fn with_cookie(mut response: Response, token: &str, max_age: u64) -> AppResult<Response> {
    let cookie = format!(
        "{SESSION_COOKIE}={token}; Path=/v1/admin; Max-Age={max_age}; HttpOnly; Secure; SameSite=Strict"
    );
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie).map_err(|_| AppError::internal())?,
    );
    Ok(response)
}

/// The session token of the request's cookies; `None` without one, or with more than one of that name.
fn session_token(headers: &HeaderMap) -> Option<&str> {
    let mut found = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .filter(|(name, _)| *name == SESSION_COOKIE)
        .map(|(_, value)| value);
    let token = found.next()?;
    found.next().is_none().then_some(token)
}

/// The session a request came with.
#[derive(Clone)]
pub struct Session {
    token_hash: Vec<u8>,
    expires_at: u64,
}

/// Looks the request's session up; a request of the panel's user also counts as its use.
async fn find_session(state: &AppState, headers: &HeaderMap) -> AppResult<Session> {
    let hash = token_hash(session_token(headers).ok_or_else(not_logged_in)?);
    let expires_at: Option<i64> = sqlx::query_scalar(
        "UPDATE admin_sessions \
         SET last_used_at = CASE WHEN $5 THEN last_used_at \
                                 ELSE greatest(last_used_at, to_timestamp($3)) END \
         WHERE token_hash = $1 AND admin_key = $2 AND expires_at > to_timestamp($3) \
           AND last_used_at > to_timestamp($3 - $4) \
         RETURNING extract(epoch FROM expires_at)::bigint",
    )
    .bind(&hash)
    .bind(state.admin_hash.as_slice())
    .bind(db_time(state.now()) as f64)
    .bind(db_time(state.session.idle) as f64)
    .bind(headers.contains_key(BACKGROUND_HEADER))
    .fetch_optional(&state.pool)
    .await?;
    let expires_at = expires_at
        .and_then(|t| u64::try_from(t).ok())
        .ok_or_else(not_logged_in)?;
    Ok(Session {
        token_hash: hash,
        expires_at,
    })
}

/// Lets a request through only with a session, which the handlers find in the request's extensions.
pub async fn require_session(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Response {
    let (mut parts, body) = request.into_parts();
    match find_session(&state, &parts.headers).await {
        Ok(session) => {
            parts.extensions.insert(session);
            next.run(Request::from_parts(parts, body)).await
        }
        Err(e) => e.into_response(),
    }
}

/// `GET /v1/admin/session`: whether the cookie is a running session, and until when.
pub async fn session_info(
    State(state): State<Arc<AppState>>,
    request: Request,
) -> AppResult<Json<SessionInfo>> {
    let (mut parts, _) = request.into_parts();
    let headers: HeaderMap = parts.extract().await.map_err(|_| AppError::internal())?;
    let session = find_session(&state, &headers).await?;
    Ok(Json(info(&state, session.expires_at)))
}

/// `POST /v1/admin/logout`: ends the session of the request.
pub async fn logout(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Session>,
    body: Bytes,
) -> AppResult<Response> {
    parse_body(&body, |r: &EmptyRequest| r.v)?;
    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM admin_sessions WHERE token_hash = $1")
        .bind(&session.token_hash)
        .execute(&mut *tx)
        .await?;
    audit::record(&mut *tx, Some(&state.admin_hash), Action::Logout, None, &[])
        .await
        .map_err(|_| AppError::internal())?;
    tx.commit().await?;
    with_cookie(Json(Ack::default()).into_response(), "", 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_challenge_is_used_once_and_runs_out() {
        let c = Challenges::default();
        let a = c.issue(1000).unwrap().unwrap();
        let b = c.issue(1000).unwrap().unwrap();
        assert_ne!(a, b);
        assert_eq!(a.len(), 2 * CHALLENGE_LEN);
        assert!(!c.take("00", 1000), "never given out");
        assert!(c.take(&a, 1000 + CHALLENGE_SECS - 1));
        assert!(!c.take(&a, 1000), "used up");
        assert!(!c.take(&b, 1000 + CHALLENGE_SECS), "ran out");
    }

    #[test]
    fn open_challenges_are_bounded() {
        let c = Challenges::default();
        for _ in 0..MAX_CHALLENGES {
            assert!(c.issue(1000).unwrap().is_some());
        }
        assert!(c.issue(1000).unwrap().is_none());
        // The old ones make room once they have run out.
        assert!(c.issue(1000 + CHALLENGE_SECS).unwrap().is_some());
    }

    #[test]
    fn the_session_cookie_is_read_strictly() {
        let headers = |values: &[&str]| {
            let mut h = HeaderMap::new();
            for v in values {
                h.append(header::COOKIE, HeaderValue::from_str(v).unwrap());
            }
            h
        };
        assert_eq!(session_token(&headers(&["zkv_admin=abc"])), Some("abc"));
        assert_eq!(
            session_token(&headers(&["lang=tr; zkv_admin=abc; x=1"])),
            Some("abc")
        );
        assert_eq!(session_token(&headers(&[])), None);
        assert_eq!(session_token(&headers(&["xzkv_admin=abc"])), None);
        // Two cookies of the name: one was put there by someone else.
        assert_eq!(session_token(&headers(&["zkv_admin=a; zkv_admin=b"])), None);
        assert_eq!(
            session_token(&headers(&["zkv_admin=a", "zkv_admin=b"])),
            None
        );
    }
}
