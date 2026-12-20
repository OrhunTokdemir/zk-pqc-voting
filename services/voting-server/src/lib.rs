// SPDX-License-Identifier: MIT OR Apache-2.0

//! Voting server (phase 5; docs/decisions.md, "Faz 5"): takes commitments C_e and ballots, records them
//! first and lets the verifier worker decide, serves the election, the voting tree and the states, and
//! moves each election through its schedule.
//!
//! - **One anonymous listener.** Voter requests come through the OHTTP relay and gateway (phase 6) and
//!   carry no identity: requests with a `Cookie` or `Authorization` header are refused, TLS sessions are
//!   never resumed and every connection serves one request ([`zkv_net::http::guard`]). Outside
//!   development the voter `POST`s are accepted only from the gateway's addresses
//!   ([`zkv_net::http::peers`]). The administration endpoints (manifest, voting root, result) are
//!   authorized by the administration's ML-DSA signature on their content, not by who calls them.
//! - **Record first, decide afterwards** (task.md §3.5). A request passes cheap checks (body, phase and
//!   time, permit signature, vote range, canonical proof bytes, limits on pending rows), is stored as
//!   `pending` together with a verification job in one transaction, and the answer waits up to
//!   [`DECISION_WAIT`] for the worker's decision. Proofs are verified by the worker, never here; the one
//!   exception is the survey ([`survey`]), whose answers are not part of the result and must not be stored
//!   before their proof is verified.
//! - **Nothing per request is logged.** Log lines are fixed texts with the (public) election id at most;
//!   no N_e, C_e, proof, vote or address. Rows hold no time stamp.
//! - **Schedule** ([`scheduler`]): after the registration cutoff the eligibility tree is fetched from
//!   e-Devlet and checked; after preparation the voting tree is frozen for the administration to sign;
//!   with the signed root voting opens; after voting the election closes, rejected proofs are deleted and
//!   the ballot proofs enter the Arweave queue; once they are all on Arweave the aggregation is queued;
//!   with the signed result on Ethereum and Arweave the election becomes final.
//! - **Arweave** ([`arweave`]): every published item's bytes are prepared here (or by the aggregator) and
//!   stored with an upload job; arweave-writer uploads them (docs/decisions.md, "Faz 8").

pub mod arweave;
pub mod ballots;
pub mod commitments;
pub mod decided;
pub mod elections;
pub mod scheduler;
pub mod store;
pub mod survey;

// The request gate, the error answer and strict body parsing are shared with e-Devlet (crates/net).
pub use zkv_net::http::{error, guard, parse_body};

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use sqlx::PgPool;
use zkv_core::ElectionId;
use zkv_net::client::Client;
use zkv_net::http::peers::{Refusal, VoterAccess};
use zkv_pq_crypto::hash::sha256;
use zkv_pq_crypto::mldsa::PublicKey;

use crate::decided::Decisions;
use crate::error::AppError;
use crate::guard::{AllowedOrigins, GateState, Listener, OnRefused};

/// Largest request body: a ballot or commitment with a proof of at most
/// `zkv_circuits::stark::MAX_PROOF_BYTES` in base64 (4/3 of it), plus a permit (~4.5 KiB of JSON).
pub const BODY_LIMIT: usize = 1024 * 1024;
/// Largest `POST /v1/elections` body: a signed manifest (e-Devlet takes at most 64 KiB of one) and the
/// candidates' pictures, at most `zkv_api::images::MAX_IMAGES_BYTES` in base64 (2.7 MB).
pub const PUBLISH_BODY_LIMIT: usize = 3 * 1024 * 1024;
/// Pending (recorded, not yet decided) commitments or ballots one election may have at once; more are
/// answered "busy". Bounds the work an attacker can queue with proofs that are expensive to verify.
pub const MAX_PENDING_PER_ELECTION: i64 = 2048;
/// Pending commitments with the same C_e, or pending ballots with the same N_e, at once.
pub const MAX_PENDING_PER_VALUE: i64 = 4;
/// How long a commitment or ballot answer waits for the worker's decision before answering `pending`.
pub const DECISION_WAIT: Duration = Duration::from_secs(1);
/// Largest eligibility tree accepted from e-Devlet (1,024 leaves are ~70 KiB of JSON).
pub const MAX_ELIGIBILITY_TREE_BYTES: usize = 4 << 20;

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

/// Where log lines go. Injected so that tests can read every line the service writes and check that
/// none carries a voter's value.
pub type Log = Arc<dyn Fn(&str) + Send + Sync>;

/// Log lines on standard error, prefixed with the program name.
pub fn stderr_log(program: &'static str) -> Log {
    Arc::new(move |line| eprintln!("{program}: {line}"))
}

/// Aggregate counters (no per-request data), in memory only.
#[derive(Debug, Default)]
pub struct Counters {
    /// Requests the gate, the rate limit or a cheap check refused before anything was recorded.
    pub refused: AtomicU64,
    pub commitments_recorded: AtomicU64,
    pub ballots_recorded: AtomicU64,
}

impl Counters {
    pub fn bump(counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

/// Exports the server's counters as metrics, read at every scrape. Totals for the whole server: no
/// election label (an election id is a 56-hex value; per-election counts are in the database and the
/// panel), docs/decisions.md, "Faz 12".
pub fn register_metrics(state: &AppState) {
    let c = state.counters.clone();
    zkv_metrics::global().collect(Box::new(move |enc| {
        let get = |a: &AtomicU64| a.load(Ordering::Relaxed) as f64;
        for (name, help, value) in [
            (
                "commitments_received_total",
                "Commitments recorded (each then waits for the worker's decision).",
                get(&c.commitments_recorded),
            ),
            (
                "ballots_received_total",
                "Ballots recorded (each then waits for the worker's decision).",
                get(&c.ballots_recorded),
            ),
            (
                "voter_requests_refused_total",
                "Voter requests the gate, a rate limit or a cheap check refused before anything was recorded.",
                get(&c.refused),
            ),
        ] {
            enc.family(name, help, zkv_metrics::Kind::Counter, &[], &[(&[], value)]);
        }
    }));
}

/// Everything the handlers and the scheduler share.
pub struct AppState {
    pub pool: PgPool,
    /// This server's receipt key (public half; the worker holds the signing key). A manifest must
    /// name it, or the receipts devices get would not verify.
    pub server_key: PublicKey,
    /// The administration's public key, trusted independently of any manifest.
    pub admin_key: PublicKey,
    /// SHA-256 of `admin_key`: who acted, in the audit log.
    pub admin_hash: [u8; 32],
    pub origins: AllowedOrigins,
    /// Who may send voter requests, and the two rate limits.
    pub access: VoterAccess,
    pub decisions: Decisions,
    /// e-Devlet's anonymous listener, where the eligibility trees are fetched.
    pub edevlet: Client,
    pub counters: Arc<Counters>,
    /// Survey proofs being verified ([`survey::SURVEY_CHECKS`] at most).
    pub survey_checks: tokio::sync::Semaphore,
    pub clock: Clock,
    pub log: Log,
    /// (election, message) pairs already logged by [`AppState::log_once`].
    reported: Mutex<HashSet<(ElectionId, &'static str)>>,
}

/// What [`AppState::new`] needs besides the database pool.
pub struct StateConfig {
    pub server_key: PublicKey,
    pub admin_key: PublicKey,
    pub origins: AllowedOrigins,
    pub access: VoterAccess,
    pub edevlet: Client,
    pub clock: Clock,
    pub log: Log,
}

impl AppState {
    /// Builds the shared state and starts listening for decisions (one pooled connection).
    pub async fn new(pool: PgPool, config: StateConfig) -> Result<Arc<Self>, String> {
        let decisions = Decisions::start(&pool)
            .await
            .map_err(|e| format!("listening for decisions failed: {e}"))?;
        Ok(Arc::new(Self {
            pool,
            server_key: config.server_key,
            admin_hash: sha256(config.admin_key.as_bytes()),
            admin_key: config.admin_key,
            origins: config.origins,
            access: config.access,
            decisions,
            edevlet: config.edevlet,
            counters: Arc::new(Counters::default()),
            survey_checks: tokio::sync::Semaphore::new(survey::SURVEY_CHECKS),
            clock: config.clock,
            log: config.log,
            reported: Mutex::default(),
        }))
    }

    pub fn now(&self) -> u64 {
        (self.clock)()
    }

    pub fn log(&self, line: &str) {
        (self.log)(line);
    }

    /// Logs `message` for `election` the first time only (a step retried every few seconds would
    /// otherwise repeat it). The election id is public; nothing about a voter is in these lines.
    pub fn log_once(&self, election: &ElectionId, message: &'static str) {
        let new = self
            .reported
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((*election, message));
        if new {
            self.log(&format!("election {}: {message}", election.to_hex()));
        }
    }

    /// Counts a refused request and passes the error on.
    pub fn refuse(&self, error: AppError) -> AppError {
        Counters::bump(&self.counters.refused);
        error
    }
}

/// The gate's callback for refused requests: counts them, nothing else.
fn on_refused(counters: &Arc<Counters>) -> OnRefused {
    let counters = counters.clone();
    Arc::new(move || Counters::bump(&counters.refused))
}

/// The voter endpoints (commitments, ballots and their status): outside development only from the
/// OHTTP gateway, which shares one high ceiling; direct peers (development) get the strict per-address
/// limit (docs/decisions.md, "Faz 6").
async fn voter_access(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    match state.access.check(peer.ip(), Instant::now()) {
        Ok(()) => next.run(request).await,
        Err(Refusal::RateLimited(secs)) => {
            state.refuse(AppError::rate_limited(secs)).into_response()
        }
        Err(Refusal::NotFromGateway) => state
            .refuse(AppError::new(
                zkv_api::ErrorCode::Forbidden,
                "voter requests are accepted only through the OHTTP relay",
            ))
            .into_response(),
    }
}

/// The other endpoints: the administration's `POST`s get the strict per-address limit; the reads are
/// cheap and cacheable and not limited.
async fn direct_limit(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    if request.method() == Method::POST
        && let Err(secs) = state.access.check_direct(peer.ip(), Instant::now())
    {
        return state.refuse(AppError::rate_limited(secs)).into_response();
    }
    next.run(request).await
}

/// The listener's routes.
pub fn router(state: Arc<AppState>) -> Router {
    let gate = GateState {
        listener: Listener::Anonymous,
        origins: state.origins.clone(),
        on_refused: on_refused(&state.counters),
    };
    let voter = Router::new()
        .route("/v1/commitments", post(commitments::submit))
        .route("/v1/commitments/status", post(commitments::status))
        .route("/v1/ballots", post(ballots::submit))
        .route("/v1/ballots/status", post(ballots::status))
        .route("/v1/survey", post(survey::answer))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            voter_access,
        ));
    Router::new()
        .route(
            "/v1/elections",
            get(elections::list)
                .post(elections::publish)
                .layer(DefaultBodyLimit::max(PUBLISH_BODY_LIMIT)),
        )
        .route("/v1/elections/{election_id}", get(elections::info))
        .route("/v1/elections/{election_id}/images", get(elections::images))
        .route(
            "/v1/elections/{election_id}/preparation-end",
            post(elections::preparation_end),
        )
        .route(
            "/v1/elections/{election_id}/voting-tree",
            get(elections::voting_tree),
        )
        .route(
            "/v1/elections/{election_id}/voting-tree/draft",
            get(elections::draft),
        )
        .route(
            "/v1/elections/{election_id}/voting-root",
            post(elections::voting_root),
        )
        .route(
            "/v1/elections/{election_id}/result/draft",
            get(elections::result_draft),
        )
        .route(
            "/v1/elections/{election_id}/result",
            get(elections::signed_result).post(elections::result),
        )
        .route(
            "/v1/elections/{election_id}/publication",
            get(elections::publication),
        )
        .route("/v1/elections/{election_id}/survey", get(survey::totals))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            direct_limit,
        ))
        .merge(voter)
        .fallback(guard::not_found)
        .with_state(state)
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(axum::middleware::from_fn_with_state(gate, guard::gate))
        .layer(axum::middleware::from_fn(guard::json_errors))
}
