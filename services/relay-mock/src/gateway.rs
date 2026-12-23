// SPDX-License-Identifier: MIT OR Apache-2.0

//! The gateway (RFC 9458 §6.3 "Oblivious Gateway Resource"): decrypts each request, forwards it to its
//! target and encrypts the answer.
//!
//! - **Only the relay may call it.** Outside development, connections from any address not on
//!   `OHTTP_RELAY_ADDRS` are refused (403), so every address the gateway sees is the relay's.
//! - **An allow list of targets.** The decrypted request names a target (`voting`, `edevlet`) and a path;
//!   exactly the voter endpoints are forwarded: e-Devlet's `POST /v1/permits` and the voting server's
//!   `POST /v1/commitments`, `/v1/commitments/status`, `/v1/ballots`, `/v1/ballots/status`, `/v1/survey`.
//!   The gateway cannot be used to reach anything else (the administration's endpoints, other hosts).
//! - **Only `content-type: application/json` passes.** Any other header inside the request is refused,
//!   and the forwarded request carries the gateway's fixed minimal headers: nothing the device sent can
//!   identify it to the target.
//! - **Every answer has the same size.** After decryption succeeded, every outcome, the target's answer
//!   or the gateway's own error, is padded to the answer size and encrypted, so the relay learns nothing
//!   from it (not even whether the request was accepted).
//! - **The key configuration** it serves at `GET /v1/ohttp-keys` is the one the administration signed;
//!   [`GatewayState::new`] refuses to start with a configuration that is unsigned, expired or for
//!   another key.
//! - **Nothing is logged**: only aggregate counters ([`GatewayCounters`]).

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequest as _, Request, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use tokio::sync::Semaphore;
use zkv_api::ohttp::{OhttpKeysResponse, verify_ohttp_keys};
use zkv_api::{ApiError, ErrorCode};
use zkv_net::client::Client;
use zkv_net::http::error::AppError;
use zkv_net::http::guard::{self, AllowedOrigins, GateState, Listener};
use zkv_net::http::peers::PeerAllowList;
use zkv_ohttp::padding::{self, InnerRequest};
use zkv_ohttp::{GatewayKey, RESPONSE_MEDIA_TYPE};
use zkv_pq_crypto::mldsa::PublicKey;

use crate::MAX_IN_FLIGHT;
use crate::relay::request_body_limit;

/// The voting server's endpoints the gateway forwards (all `POST`).
pub const VOTING_PATHS: [&str; 5] = [
    "/v1/commitments",
    "/v1/commitments/status",
    "/v1/ballots",
    "/v1/ballots/status",
    "/v1/survey",
];
/// e-Devlet's endpoint the gateway forwards (`POST`).
pub const EDEVLET_PATHS: [&str; 1] = ["/v1/permits"];

/// The gateway's only record of its traffic. Exported as metrics in phase 12.
#[derive(Debug, Default)]
pub struct GatewayCounters {
    /// Requests refused by the listener's gate (content type, cookies, method).
    pub rejected: AtomicU64,
    /// Requests decrypted, forwarded and answered (whatever the target answered).
    pub forwarded: AtomicU64,
    /// Requests that did not decrypt (wrong key, altered, malformed).
    pub undecryptable: AtomicU64,
    /// Decrypted requests refused by the gateway itself (target, path, method or headers).
    pub refused_inner: AtomicU64,
    /// Connections from an address that is not the relay's.
    pub not_from_relay: AtomicU64,
    /// The target did not answer (answered "busy" inside the encryption).
    pub target_errors: AtomicU64,
    /// Requests refused because [`MAX_IN_FLIGHT`] were already being handled.
    pub busy: AtomicU64,
}

/// Exports the gateway's counters as metrics, read at every scrape.
pub fn register_metrics(counters: Arc<GatewayCounters>) {
    zkv_metrics::global().collect(Box::new(move |enc| {
        let get = |a: &AtomicU64| GatewayCounters::get(a) as f64;
        enc.family(
            "ohttp_gateway_forwarded_total",
            "Requests the gateway decrypted, forwarded and answered.",
            zkv_metrics::Kind::Counter,
            &[],
            &[(&[], get(&counters.forwarded))],
        );
        enc.family(
            "ohttp_gateway_rejected_total",
            "Requests the gateway refused, by reason.",
            zkv_metrics::Kind::Counter,
            &["reason"],
            &[
                (&["refused"], get(&counters.rejected)),
                (&["undecryptable"], get(&counters.undecryptable)),
                (&["refused_inner"], get(&counters.refused_inner)),
                (&["not_from_relay"], get(&counters.not_from_relay)),
                (&["target_error"], get(&counters.target_errors)),
                (&["busy"], get(&counters.busy)),
            ],
        );
    }));
}

impl GatewayCounters {
    pub fn get(counter: &AtomicU64) -> u64 {
        counter.load(Ordering::Relaxed)
    }

    fn bump(counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

/// What the gateway is built from.
pub struct GatewayConfig {
    /// The private key (from `OHTTP_GATEWAY_KEY_FILE` and `OHTTP_GATEWAY_KEM`).
    pub key: GatewayKey,
    /// The administration-signed configuration of that key (`OHTTP_KEYS_SIGNED_PATH`).
    pub keys: OhttpKeysResponse,
    /// The relay's addresses (`OHTTP_RELAY_ADDRS`).
    pub relays: PeerAllowList,
    /// Accept any address (development only).
    pub allow_any_relay: bool,
    /// The voting server (`VOTING_SERVER_URL`).
    pub voting: Client,
    /// e-Devlet's anonymous listener (`EDEVLET_ANON_URL`).
    pub edevlet: Client,
}

pub struct GatewayState {
    key: GatewayKey,
    /// The signed configuration as served, encoded once.
    keys_json: Bytes,
    relays: PeerAllowList,
    allow_any_relay: bool,
    voting: Client,
    edevlet: Client,
    in_flight: Arc<Semaphore>,
    pub counters: Arc<GatewayCounters>,
}

impl GatewayState {
    /// Checks the signed configuration as a device would (the administration's signature, not expired at
    /// `now`, exactly one key, the project's suite) and that its key is this gateway's: a gateway that
    /// served a configuration for another key would make every device's request undecryptable.
    pub fn new(config: GatewayConfig, admin_key: &PublicKey, now: u64) -> Result<Self, String> {
        let signed = verify_ohttp_keys(&config.keys, admin_key, now)
            .map_err(|e| format!("signed OHTTP key configuration: {e}"))?;
        if &signed != config.key.config() {
            return Err(
                "signed OHTTP key configuration: it is not this gateway's key (KEM or seed differ)"
                    .into(),
            );
        }
        if !config.allow_any_relay && config.relays.is_empty() {
            return Err(
                "OHTTP_RELAY_ADDRS: empty; outside development the gateway accepts only the relay"
                    .into(),
            );
        }
        let keys_json = serde_json::to_vec(&config.keys)
            .map_err(|_| "signed OHTTP key configuration: cannot be encoded".to_owned())?;
        Ok(Self {
            key: config.key,
            keys_json: keys_json.into(),
            relays: config.relays,
            allow_any_relay: config.allow_any_relay,
            voting: config.voting,
            edevlet: config.edevlet,
            in_flight: Arc::new(Semaphore::new(MAX_IN_FLIGHT)),
            counters: Arc::default(),
        })
    }

    /// Whether `peer` may call the gateway.
    fn check_relay(&self, peer: SocketAddr) -> Result<(), Response> {
        if self.allow_any_relay || self.relays.contains(peer.ip()) {
            Ok(())
        } else {
            GatewayCounters::bump(&self.counters.not_from_relay);
            Err(AppError::new(
                ErrorCode::Forbidden,
                "only the OHTTP relay may call the gateway",
            )
            .into_response())
        }
    }

    /// The target a decrypted request may go to, or the gateway's own refusal.
    fn target(&self, request: &InnerRequest) -> Result<&Client, Inner> {
        if request.method != "POST" || request.scheme != "https" {
            return Err(Inner::error(
                ErrorCode::BadRequest,
                "only POST over https is forwarded",
            ));
        }
        let target = match request.authority.as_str() {
            "voting" if VOTING_PATHS.contains(&request.path.as_str()) => &self.voting,
            "edevlet" if EDEVLET_PATHS.contains(&request.path.as_str()) => &self.edevlet,
            _ => return Err(Inner::error(ErrorCode::NotFound, "not found")),
        };
        // Exactly one header, `content-type: application/json`: a device's other headers could
        // identify it to the target.
        let json = [("content-type".to_owned(), "application/json".to_owned())];
        if request.headers != json {
            return Err(Inner::error(
                ErrorCode::BadRequest,
                "only the header content-type: application/json is forwarded",
            ));
        }
        Ok(target)
    }
}

/// An answer inside the encryption.
struct Inner {
    status: u16,
    content_type: Option<String>,
    body: Vec<u8>,
}

impl Inner {
    /// The shared JSON error body (fixed texts only).
    fn error(code: ErrorCode, message: &str) -> Self {
        Self {
            status: code.http_status(),
            content_type: Some("application/json".into()),
            body: serde_json::to_vec(&ApiError::new(code, message)).unwrap_or_default(),
        }
    }
}

/// Forwards a decrypted request and returns the answer to encrypt.
async fn handle(state: &GatewayState, plain: &[u8]) -> Inner {
    let Ok(request) = padding::decode_request(plain) else {
        GatewayCounters::bump(&state.counters.refused_inner);
        return Inner::error(ErrorCode::BadRequest, "malformed inner request");
    };
    let target = match state.target(&request) {
        Ok(target) => target,
        Err(refusal) => {
            GatewayCounters::bump(&state.counters.refused_inner);
            return refusal;
        }
    };
    match target
        .post(&request.path, "application/json", request.body.into())
        .await
    {
        Ok(reply) => {
            GatewayCounters::bump(&state.counters.forwarded);
            Inner {
                status: reply.status.as_u16(),
                content_type: reply.content_type,
                body: reply.body.to_vec(),
            }
        }
        Err(_) => {
            GatewayCounters::bump(&state.counters.target_errors);
            Inner::error(ErrorCode::Unavailable, "busy; try again later")
        }
    }
}

/// `POST /v1/ohttp`: an encapsulated request from the relay.
async fn decapsulate(
    State(state): State<Arc<GatewayState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
) -> Response {
    // Before the body is read: only an allowed peer may make the gateway hold 1.25 MiB for it.
    if let Err(refused) = state.check_relay(peer) {
        return refused;
    }
    let body = match Bytes::from_request(request, &()).await {
        Ok(body) => body,
        Err(refused) => return refused.into_response(),
    };
    let Ok(_slot) = state.in_flight.clone().try_acquire_owned() else {
        GatewayCounters::bump(&state.counters.busy);
        return AppError::unavailable().into_response();
    };
    // Before decryption nothing can be answered inside the encryption: a plain 400, which tells the
    // relay only that the request was not for this key (RFC 9458 §5.2).
    let Ok((plain, response)) = state.key.decapsulate(&body) else {
        GatewayCounters::bump(&state.counters.undecryptable);
        return AppError::bad_request("cannot decrypt the request").into_response();
    };
    let inner = handle(&state, &plain).await;
    // An answer too large for the padded sizes is replaced by an error of the normal size.
    let padded = padding::encode_response(inner.status, inner.content_type.as_deref(), &inner.body)
        .or_else(|_| {
            let e = Inner::error(ErrorCode::Unavailable, "the answer is too large");
            padding::encode_response(e.status, e.content_type.as_deref(), &e.body)
        });
    match padded.and_then(|padded| response.encapsulate(&padded)) {
        Ok(encrypted) => ([(header::CONTENT_TYPE, RESPONSE_MEDIA_TYPE)], encrypted).into_response(),
        Err(_) => AppError::internal().into_response(),
    }
}

/// `GET /v1/ohttp-keys`: the signed key configuration.
async fn keys(
    State(state): State<Arc<GatewayState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
) -> Response {
    if let Err(refused) = state.check_relay(peer) {
        return refused;
    }
    (
        [(header::CONTENT_TYPE, "application/json")],
        state.keys_json.clone(),
    )
        .into_response()
}

/// The gateway's routes, behind the oblivious listener's gate. No browser calls the gateway, so no
/// origin is allowed.
pub fn router(state: Arc<GatewayState>) -> Router {
    let counters = state.counters.clone();
    let gate = GateState {
        listener: Listener::Oblivious,
        origins: AllowedOrigins::default(),
        on_refused: Arc::new(move || GatewayCounters::bump(&counters.rejected)),
    };
    Router::new()
        .route("/v1/ohttp", post(decapsulate))
        .route("/v1/ohttp-keys", get(keys))
        .fallback(guard::not_found)
        .with_state(state)
        .layer(DefaultBodyLimit::max(request_body_limit()))
        .layer(axum::middleware::from_fn_with_state(gate, guard::gate))
        .layer(axum::middleware::from_fn(guard::json_errors))
}
