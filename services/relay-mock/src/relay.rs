// SPDX-License-Identifier: MIT OR Apache-2.0

//! The relay (RFC 9458 §6.2 "Oblivious Relay Resource"): takes a device's encapsulated request and
//! passes it to the gateway; passes the encapsulated answer back.
//!
//! What it does with what it sees:
//!
//! - **The device's address** is used for one thing only, the per-address rate limit (in memory, IPv6
//!   by /64; [`zkv_net::http::limiter`]). It is never forwarded: the request to the gateway is built
//!   anew with a fixed set of headers ([`zkv_net::client::Client::post`]), so `Forwarded`,
//!   `X-Forwarded-For`, `Via`, cookies, the user agent or any other header the device sent never reach
//!   the gateway.
//! - **The content** is ciphertext to a key the relay does not hold. The relay checks only its length:
//!   every request must be one of the fixed padded sizes ([`zkv_ohttp::padding`]), every answer too, so
//!   the relay (or anyone watching it) cannot tell a status query from a ballot.
//! - **Nothing is logged**: no address, no size, no time. Only aggregate counters ([`RelayCounters`]).
//!
//! TLS sessions are never resumed and every connection serves one request (the binary's settings), so
//! two requests of one device are not linked by a session ticket.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequest as _, Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use tokio::sync::Semaphore;
use zkv_net::client::Client;
use zkv_net::http::error::AppError;
use zkv_net::http::guard::{self, AllowedOrigins, GateState, Listener};
use zkv_net::http::limiter::{AddressLimiter, RateLimit};
use zkv_net::http::peers::PeerAllowList;
use zkv_ohttp::padding::{
    self, MAX_REQUEST_BUCKETS, MAX_RESPONSE_BUCKETS, encapsulated_request_len,
    encapsulated_response_len,
};
use zkv_ohttp::{Kem, REQUEST_MEDIA_TYPE, RESPONSE_MEDIA_TYPE};

use crate::MAX_IN_FLIGHT;

/// The largest body the relay reads: the largest valid encapsulated request. Larger bodies are cut off
/// by the body limit before they are read whole.
pub fn request_body_limit() -> usize {
    Kem::ALL
        .into_iter()
        .map(|kem| encapsulated_request_len(kem, MAX_REQUEST_BUCKETS))
        .max()
        .unwrap_or(0)
}

/// The largest body the relay accepts from the gateway: the largest valid encapsulated answer (the key
/// configuration is far smaller).
pub fn gateway_body_limit() -> usize {
    encapsulated_response_len(MAX_RESPONSE_BUCKETS)
}

/// The relay's only record of its traffic. Exported as metrics in phase 12.
#[derive(Debug, Default)]
pub struct RelayCounters {
    /// Requests passed to the gateway and answered.
    pub forwarded: AtomicU64,
    /// Requests refused by the relay (size, content type, cookies) or by the gateway (undecryptable).
    pub rejected: AtomicU64,
    /// Requests over an address's limit.
    pub rate_limited: AtomicU64,
    /// Requests refused because [`MAX_IN_FLIGHT`] were already being handled.
    pub busy: AtomicU64,
    /// The gateway did not answer, or answered with something that is not a valid encapsulated answer.
    pub gateway_errors: AtomicU64,
}

/// Exports the relay's counters as metrics, read at every scrape. `relay_rejected_total` splits the
/// refusals by reason; none of them carries anything of a request.
pub fn register_metrics(counters: Arc<RelayCounters>) {
    zkv_metrics::global().collect(Box::new(move |enc| {
        let get = |a: &AtomicU64| RelayCounters::get(a) as f64;
        enc.family(
            "relay_forwarded_total",
            "Requests the relay passed to the gateway and answered.",
            zkv_metrics::Kind::Counter,
            &[],
            &[(&[], get(&counters.forwarded))],
        );
        enc.family(
            "relay_rejected_total",
            "Requests the relay refused, by reason.",
            zkv_metrics::Kind::Counter,
            &["reason"],
            &[
                (&["refused"], get(&counters.rejected)),
                (&["rate_limited"], get(&counters.rate_limited)),
                (&["busy"], get(&counters.busy)),
                (&["gateway_error"], get(&counters.gateway_errors)),
            ],
        );
    }));
}

impl RelayCounters {
    pub fn get(counter: &AtomicU64) -> u64 {
        counter.load(Ordering::Relaxed)
    }

    fn bump(counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

/// What the relay is built from.
pub struct RelayConfig {
    /// The gateway (`OHTTP_GATEWAY_URL`).
    pub gateway: Client,
    /// Browser origins allowed to call the relay (`RELAY_ALLOWED_ORIGINS`).
    pub origins: AllowedOrigins,
    /// Per device address (`RELAY_RATE_BURST`, `RELAY_RATE_PER_MINUTE`).
    pub limit: RateLimit,
    /// Addresses exempt from the limit (`RELAY_RATE_EXEMPT_ADDRS`, development only: the automated mock
    /// elections send every voter's requests from one machine).
    pub exempt: PeerAllowList,
}

pub struct RelayState {
    gateway: Client,
    origins: AllowedOrigins,
    limiter: AddressLimiter,
    exempt: PeerAllowList,
    in_flight: Arc<Semaphore>,
    pub counters: Arc<RelayCounters>,
}

impl RelayState {
    pub fn new(config: RelayConfig) -> Arc<Self> {
        Arc::new(Self {
            gateway: config.gateway,
            origins: config.origins,
            limiter: AddressLimiter::new(config.limit),
            exempt: config.exempt,
            in_flight: Arc::new(Semaphore::new(MAX_IN_FLIGHT)),
            counters: Arc::default(),
        })
    }

    /// The per-address limit, unless the address is exempt.
    fn admit(&self, ip: IpAddr) -> Result<(), Response> {
        if self.exempt.contains(ip) {
            return Ok(());
        }
        self.limiter.check(ip, Instant::now()).map_err(|secs| {
            RelayCounters::bump(&self.counters.rate_limited);
            AppError::rate_limited(secs).into_response()
        })
    }

    /// Forgets every bucket (tests).
    pub fn clear_limits(&self) {
        self.limiter.clear();
    }
}

/// `POST /v1/ohttp`: an encapsulated request.
async fn forward(
    State(state): State<Arc<RelayState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
) -> Response {
    // Before the body is read: an address over its limit must not make the relay hold 1.25 MiB for it.
    if let Err(refused) = state.admit(peer.ip()) {
        return refused;
    }
    let body = match Bytes::from_request(request, &()).await {
        Ok(body) => body,
        Err(refused) => return refused.into_response(),
    };
    if !padding::is_valid_request_len(body.len()) {
        RelayCounters::bump(&state.counters.rejected);
        return AppError::bad_request("not a padded OHTTP request").into_response();
    }
    let Ok(_slot) = state.in_flight.clone().try_acquire_owned() else {
        RelayCounters::bump(&state.counters.busy);
        return AppError::unavailable().into_response();
    };
    match state
        .gateway
        .post("/v1/ohttp", REQUEST_MEDIA_TYPE, body)
        .await
    {
        Ok(reply)
            if reply.status == StatusCode::OK
                && reply.content_type.as_deref() == Some(RESPONSE_MEDIA_TYPE)
                && padding::is_valid_response_len(reply.body.len()) =>
        {
            RelayCounters::bump(&state.counters.forwarded);
            ([(header::CONTENT_TYPE, RESPONSE_MEDIA_TYPE)], reply.body).into_response()
        }
        // The gateway could not decrypt the request: most likely the device holds an old key
        // configuration and should fetch it again.
        Ok(reply) if reply.status == StatusCode::BAD_REQUEST => {
            RelayCounters::bump(&state.counters.rejected);
            AppError::bad_request("the gateway could not decrypt the request").into_response()
        }
        _ => {
            RelayCounters::bump(&state.counters.gateway_errors);
            AppError::unavailable().into_response()
        }
    }
}

/// `GET /v1/ohttp-keys`: the gateway's signed key configuration, passed through unchanged. The relay
/// cannot alter it unnoticed: the device checks the administration's signature.
async fn keys(
    State(state): State<Arc<RelayState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
) -> Response {
    if let Err(refused) = state.admit(peer.ip()) {
        return refused;
    }
    let Ok(_slot) = state.in_flight.clone().try_acquire_owned() else {
        RelayCounters::bump(&state.counters.busy);
        return AppError::unavailable().into_response();
    };
    match state.gateway.get("/v1/ohttp-keys").await {
        Ok((StatusCode::OK, body)) => {
            ([(header::CONTENT_TYPE, "application/json")], body).into_response()
        }
        _ => {
            RelayCounters::bump(&state.counters.gateway_errors);
            AppError::unavailable().into_response()
        }
    }
}

/// The relay's routes, behind the oblivious listener's gate (no cookies or credentials, `POST` only as
/// `message/ohttp-req`, CORS for the allowed origins).
pub fn router(state: Arc<RelayState>) -> Router {
    let counters = state.counters.clone();
    let gate = GateState {
        listener: Listener::Oblivious,
        origins: state.origins.clone(),
        on_refused: Arc::new(move || RelayCounters::bump(&counters.rejected)),
    };
    Router::new()
        .route("/v1/ohttp", post(forward))
        .route("/v1/ohttp-keys", get(keys))
        .fallback(guard::not_found)
        .with_state(state)
        .layer(DefaultBodyLimit::max(request_body_limit()))
        .layer(axum::middleware::from_fn_with_state(gate, guard::gate))
        .layer(axum::middleware::from_fn(guard::json_errors))
}
