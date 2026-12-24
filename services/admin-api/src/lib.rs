// SPDX-License-Identifier: MIT OR Apache-2.0

//! Admin API (docs/decisions.md, "Faz 10"): what the administration's panel and tool (`admin-cli`) ask the
//! system. Bodies: `zkv_api::admin`.
//!
//! - **It signs nothing and holds no private key.** Every gate of an election opens with the
//!   administration's ML-DSA signature, made by `admin-cli` on the administration's computer and checked by
//!   e-Devlet and the voting server themselves. This service has no endpoint that moves an election on.
//! - **Login** ([`auth`]): the tool signs a question, gets a token that works once for two minutes, and
//!   whoever opens the session with it gets the cookie. Tokens are stored as SHA-256 only.
//! - **Numbers per candidate** ([`elections::tally`], [`files`]) are refused with 403 until the election is
//!   closed. While voting runs the answers hold counts only.
//! - **Who may connect:** the local network of the institution. The listener is loopback by default, needs
//!   TLS elsewhere, and is not a target of the OHTTP gateway. The panel and this API are served from one
//!   origin (the panel's server passes `/v1/admin/` on), so no cross-origin access is opened.
//! - **Every action is recorded** in `audit_log` (`zkv_db::audit`), in the transaction that does it.

pub mod auth;
pub mod drafts;
pub mod elections;
pub mod files;
pub mod jobs;
pub mod keys;
pub mod prices;
pub mod wallets;

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};
use sqlx::PgPool;
use zkv_net::http::guard::{self, AllowedOrigins, GateState, Listener};
use zkv_net::http::limiter::{AddressLimiter, RateLimit};
use zkv_pq_crypto::hash::sha256;
use zkv_pq_crypto::mldsa::PublicKey;

use crate::auth::{Challenges, SessionLimits};
use crate::drafts::Template;
use crate::keys::OhttpKeys;
use crate::prices::Prices;
use crate::wallets::Wallets;

/// Largest body of every request but a draft.
pub const BODY_LIMIT: usize = 64 * 1024;
/// Largest draft: the candidates' pictures, at most `zkv_api::images::MAX_IMAGES_BYTES` in base64 (2.7 MB).
pub const DRAFT_BODY_LIMIT: usize = 3 * 1024 * 1024;
/// Login requests (challenge, login, session) per address: at once, and per minute. The tool sends three
/// per command.
pub const LOGIN_RATE: (u32, u32) = (30, 60);

/// Current time as Unix seconds. Injected so that tests can let a link or a session run out.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// The system clock.
pub fn system_clock() -> Clock {
    Arc::new(zkv_net::settings::now)
}

/// What [`AppState::new`] needs besides the database pool.
pub struct StateConfig {
    /// The administration's public key, from the server's own settings.
    pub admin_key: PublicKey,
    pub origins: AllowedOrigins,
    pub session: SessionLimits,
    /// What the server adds to a draft.
    pub template: Template,
    pub wallets: Wallets,
    /// `SEPOLIA_BUDGET_ETH` in wei: how much one approval adds to an election's Sepolia limit.
    pub sepolia_step_wei: u128,
    /// USD rates of the election report.
    pub prices: Prices,
    /// Where the OHTTP gateway's signed key configuration is read, for its fingerprint.
    pub ohttp_keys: OhttpKeys,
    /// `AGGREGATOR_RESULTS_PATH`: the aggregator's result folders.
    pub results_dir: PathBuf,
    pub clock: Clock,
}

/// Everything the handlers share.
pub struct AppState {
    pub pool: PgPool,
    pub admin_key: PublicKey,
    /// SHA-256 of `admin_key`: who acted, in `audit_log` and `admin_sessions`.
    pub admin_hash: [u8; 32],
    pub session: SessionLimits,
    pub template: Template,
    pub wallets: Wallets,
    pub sepolia_step_wei: u128,
    pub prices: Prices,
    pub ohttp_keys: OhttpKeys,
    pub results_dir: PathBuf,
    pub clock: Clock,
    pub challenges: Challenges,
    pub login_limit: AddressLimiter,
    origins: AllowedOrigins,
}

impl AppState {
    pub fn new(pool: PgPool, config: StateConfig) -> Result<Arc<Self>, String> {
        Ok(Arc::new(Self {
            pool,
            admin_hash: sha256(config.admin_key.as_bytes()),
            admin_key: config.admin_key,
            session: config.session,
            template: config.template,
            wallets: config.wallets,
            sepolia_step_wei: config.sepolia_step_wei,
            prices: config.prices,
            ohttp_keys: config.ohttp_keys,
            results_dir: config.results_dir,
            clock: config.clock,
            challenges: Challenges::default(),
            login_limit: AddressLimiter::new(RateLimit::new(LOGIN_RATE.0, LOGIN_RATE.1)?),
            origins: config.origins,
        }))
    }

    pub fn now(&self) -> u64 {
        (self.clock)()
    }
}

/// The listener's routes. Everything except the three login requests needs a session.
pub fn router(state: Arc<AppState>) -> Router {
    let gate = GateState {
        listener: Listener::Identified,
        origins: state.origins.clone(),
        on_refused: Arc::new(|| {}),
    };
    let login = Router::new()
        .route("/v1/admin/challenge", post(auth::challenge))
        .route("/v1/admin/login", post(auth::login))
        .route(
            "/v1/admin/session",
            post(auth::open_session).get(auth::session_info),
        )
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth::login_limit,
        ));
    let with_session = Router::new()
        .route("/v1/admin/logout", post(auth::logout))
        .route(
            "/v1/admin/drafts",
            get(drafts::list)
                .post(drafts::create)
                .layer(DefaultBodyLimit::max(DRAFT_BODY_LIMIT)),
        )
        .route("/v1/admin/drafts/{election_id}", get(drafts::read))
        .route(
            "/v1/admin/drafts/{election_id}/discard",
            post(drafts::discard),
        )
        .route("/v1/admin/elections", get(elections::list))
        .route("/v1/admin/elections/{election_id}", get(elections::detail))
        .route(
            "/v1/admin/elections/{election_id}/progress",
            get(elections::progress),
        )
        .route(
            "/v1/admin/elections/{election_id}/report",
            get(elections::report),
        )
        .route(
            "/v1/admin/elections/{election_id}/allow-spending",
            post(elections::allow_spending),
        )
        .route(
            "/v1/admin/elections/{election_id}/tally",
            get(elections::tally),
        )
        .route(
            "/v1/admin/elections/{election_id}/result-files",
            get(files::list),
        )
        .route(
            "/v1/admin/elections/{election_id}/result-files/{*name}",
            get(files::read),
        )
        .route("/v1/admin/jobs/failed", get(jobs::failed))
        .route("/v1/admin/jobs/{id}/requeue", post(jobs::requeue))
        .route("/v1/admin/wallets", get(wallets::read))
        .route("/v1/admin/keys", get(keys::fingerprints))
        .route("/v1/admin/audit", get(keys::audit))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth::require_session,
        ));
    login
        .merge(with_session)
        .fallback(guard::not_found)
        .with_state(state)
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(axum::middleware::from_fn_with_state(gate, guard::gate))
        .layer(axum::middleware::from_fn(guard::json_errors))
}
