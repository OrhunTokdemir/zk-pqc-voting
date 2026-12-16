// SPDX-License-Identifier: MIT OR Apache-2.0

//! Mock e-Devlet (phase 4): registration of K, the eligibility tree of each election and the permits
//! (e-Devlet's signature on a commitment C_e after it verified proof 1).
//!
//! The threat model behind its shape is in docs/decisions.md ("Faz 4"). In short:
//!
//! - **Two listeners.** The *identified* one serves registration (identity + password + K in one
//!   request, no session and no cookie), its status, the administration's eligibility request and the
//!   audit counts. The *anonymous* one, on another port, serves the eligibility tree and the permits; it
//!   has no registration code, refuses requests that carry cookies or credentials, never resumes TLS
//!   sessions and closes every connection after one request. Outside development permits are accepted
//!   only from the OHTTP gateway's addresses (phase 6, [`zkv_net::http::peers`]).
//! - **Nothing per request is recorded.** No log line names an address, identity, K or C_e; only
//!   aggregate counters ([`counters`]). The permit table holds (election, C_e, permit) and nothing else.
//! - **Every answer is signed** with e-Devlet's ML-DSA-65 key, and the device checks it
//!   (`zkv_api::edevlet::verify_registration_ack`, `verify_permit`).

pub mod accounts;
pub mod counters;
pub mod elections;
pub mod limiter;
pub mod permits;
pub mod registration;

// The request gate, the error answer and strict body parsing are shared with the voting server
// (crates/net, docs/decisions.md "Faz 5"); re-exported so the paths inside this crate stay the same.
pub use zkv_net::http::{error, guard, parse_body};

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use sqlx::PgPool;
use tokio::sync::Semaphore;
use zkv_net::http::peers::{PeerAllowList, Refusal, VoterAccess};
use zkv_pq_crypto::mldsa::{PublicKey, SigningKey};

use crate::accounts::Argon2Cost;
use crate::counters::Counters;
use crate::error::AppError;
use crate::guard::{AllowedOrigins, GateState, Listener, OnRefused};
use crate::limiter::Limiter;

/// Largest body on the identified listener (a signed manifest is ~15 KiB of JSON).
pub const IDENTIFIED_BODY_LIMIT: usize = 64 * 1024;
/// Largest body on the anonymous listener: a permit request with a proof of at most
/// `zkv_circuits::stark::MAX_PROOF_BYTES` in base64, plus the other fields.
pub const ANONYMOUS_BODY_LIMIT: usize = 1024 * 1024;
/// Argon2id verifications running at once (each takes ~19 MiB with the default cost).
pub const ARGON2_CONCURRENCY: usize = 4;
/// Proof verifications running at once (CPU bound).
pub const PROOF_CONCURRENCY: usize = 2;
/// How long a request waits for an Argon2 or proof slot before it is answered "busy".
pub const SLOT_WAIT: Duration = Duration::from_secs(5);

/// Current time as Unix seconds. Injected so that tests can move through an election's schedule.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// The system clock.
pub fn system_clock() -> Clock {
    Arc::new(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    })
}

/// Everything the handlers share.
pub struct AppState {
    pub pool: PgPool,
    /// e-Devlet's signing key (acknowledgements, eligibility roots, permits).
    pub signer: SigningKey,
    /// The administration's public key, trusted independently of any manifest.
    pub admin_key: PublicKey,
    pub argon2_cost: Argon2Cost,
    /// Hash of a random password, verified against when the identity does not exist, so that the time
    /// of an answer does not tell whether an identity exists.
    pub dummy_hash: String,
    pub limiter: Limiter,
    pub argon2_slots: Arc<Semaphore>,
    pub proof_slots: Arc<Semaphore>,
    pub counters: Arc<Counters>,
    pub origins: AllowedOrigins,
    /// Who may ask for permits (outside development: the OHTTP gateway only), and the two rate limits.
    pub access: VoterAccess,
    pub clock: Clock,
}

/// What [`AppState::new`] needs besides the database pool.
pub struct StateConfig {
    pub signer: SigningKey,
    pub admin_key: PublicKey,
    pub argon2_cost: Argon2Cost,
    pub origins: AllowedOrigins,
    pub access: VoterAccess,
    pub clock: Clock,
    /// Addresses exempt from the registration limit per address (development only:
    /// [`limiter::exempt_addresses`]); empty everywhere else.
    pub rate_exempt: PeerAllowList,
}

impl AppState {
    /// Builds the shared state (hashes the dummy password once: a fraction of a second).
    pub async fn new(pool: PgPool, config: StateConfig) -> Result<Arc<Self>, String> {
        let cost = config.argon2_cost;
        let dummy_hash = tokio::task::spawn_blocking(move || {
            let mut random = [0u8; 32];
            getrandom_fill(&mut random)?;
            accounts::hash_password(&hex_string(&random), cost)
        })
        .await
        .map_err(|_| "dummy password hashing failed".to_owned())??;
        Ok(Arc::new(Self {
            pool,
            signer: config.signer,
            admin_key: config.admin_key,
            argon2_cost: cost,
            dummy_hash,
            limiter: Limiter::with_exempt(config.rate_exempt),
            argon2_slots: Arc::new(Semaphore::new(ARGON2_CONCURRENCY)),
            proof_slots: Arc::new(Semaphore::new(PROOF_CONCURRENCY)),
            counters: Arc::new(Counters::default()),
            origins: config.origins,
            access: config.access,
            clock: config.clock,
        }))
    }

    pub fn now(&self) -> u64 {
        (self.clock)()
    }

    /// e-Devlet's public key (what devices and the manifest carry).
    pub fn public_key(&self) -> &PublicKey {
        self.signer.public_key()
    }
}

fn getrandom_fill(buf: &mut [u8]) -> Result<(), String> {
    getrandom::fill(buf).map_err(|_| "the random number generator failed".to_owned())
}

fn hex_string(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The gate's callback for refused requests: counts them, nothing else.
fn on_refused(counters: &Arc<Counters>) -> OnRefused {
    let counters = counters.clone();
    Arc::new(move || Counters::bump(&counters.rejected_requests))
}

/// The permit endpoint: outside development only from the OHTTP gateway, which shares one high
/// ceiling; direct peers (development) get the strict per-address limit (docs/decisions.md, "Faz 6").
/// Before phase 6 permits had no address limit, only the proof-verification slots.
async fn voter_access(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    match state.access.check(peer.ip(), Instant::now()) {
        Ok(()) => next.run(request).await,
        Err(Refusal::RateLimited(secs)) => {
            Counters::bump(&state.counters.rate_limited);
            AppError::rate_limited(secs).into_response()
        }
        Err(Refusal::NotFromGateway) => {
            Counters::bump(&state.counters.rejected_requests);
            AppError::new(
                zkv_api::ErrorCode::Forbidden,
                "permit requests are accepted only through the OHTTP relay",
            )
            .into_response()
        }
    }
}

/// The identified listener's routes.
pub fn identified_router(state: Arc<AppState>) -> Router {
    let gate = GateState {
        listener: Listener::Identified,
        origins: state.origins.clone(),
        on_refused: on_refused(&state.counters),
    };
    Router::new()
        .route("/v1/registration", post(registration::register))
        .route("/v1/registration/status", post(registration::status))
        .route("/v1/elections", post(elections::request_eligibility))
        .route("/v1/elections/{election_id}/counts", get(elections::counts))
        .route(
            "/v1/elections/{election_id}/preparation-end",
            post(elections::preparation_end),
        )
        .fallback(guard::not_found)
        .with_state(state)
        .layer(DefaultBodyLimit::max(IDENTIFIED_BODY_LIMIT))
        .layer(axum::middleware::from_fn_with_state(gate, guard::gate))
        .layer(axum::middleware::from_fn(guard::json_errors))
}

/// The anonymous listener's routes. No registration or account code is reachable from here.
pub fn anonymous_router(state: Arc<AppState>) -> Router {
    let gate = GateState {
        listener: Listener::Anonymous,
        origins: state.origins.clone(),
        on_refused: on_refused(&state.counters),
    };
    let voter = Router::new()
        .route("/v1/permits", post(permits::permit))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            voter_access,
        ));
    Router::new()
        .route(
            "/v1/elections/{election_id}/eligibility",
            get(permits::eligibility_tree),
        )
        .merge(voter)
        .fallback(guard::not_found)
        .with_state(state)
        .layer(DefaultBodyLimit::max(ANONYMOUS_BODY_LIMIT))
        .layer(axum::middleware::from_fn_with_state(gate, guard::gate))
        .layer(axum::middleware::from_fn(guard::json_errors))
}
