// SPDX-License-Identifier: MIT OR Apache-2.0

//! The services for the voter application's browser tests (`apps/voter-web/browser/`): the in-memory world
//! of `crates/wasm/tests/world` behind real HTTP on loopback, one port per service, as a browser sees the
//! real ones (other origins, preflight requests). Public test keys only; no database, no chain.
//!
//! `voter_fixture [--profile babybear4|babybear8]`: the test election is of that proof profile (default
//! BabyBear⁴; docs/proof-profiles.md).
//!
//! Prints one JSON line with the ports and the two public keys, then serves until its standard input ends
//! (so it never outlives the test that started it). A control port changes the world:
//!
//! - `POST /reset`: a new world (e-Devlet knows nobody, registration phase, no faults, empty log)
//! - `POST /set` `{"phase": "voting", "faults": ["ForgedReceipt"], "slowDecisions": 1, "relayStatus": [429],
//!   "rotateGateway": 6}`: every field is optional; `relayStatus` are answers the relay gives instead of
//!   forwarding, one per request
//! - `GET /seen`: every request as the services read it, after the OHTTP decryption
//! - `GET /buckets`: the size of every request the relay forwarded, in OHTTP buckets

#[path = "../../../crates/wasm/tests/world/mod.rs"]
mod world;

use std::collections::VecDeque;
use std::io::Read as _;
use std::sync::{Arc, Mutex, MutexGuard};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Method, Response, StatusCode, Uri, header};
use serde::Deserialize;
use serde_json::json;
use tokio::net::TcpListener;
use world::{Fault, Serve, Services};
use zkv_api::voting::ElectionPhase;
use zkv_core::suite::{Narrow, Wide};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Service {
    Edevlet,
    EdevletAnon,
    Voting,
    Relay,
    Control,
}

/// The world of one proof profile `P`, and what the relay answers on its own.
struct Shared<P: Serve> {
    world: Services<P>,
    /// Answers of the relay itself, taken one per request before it forwards again.
    relay_status: VecDeque<u16>,
}

// By hand: a derive would ask `P` itself for a default, and the profiles are markers without one.
impl<P: Serve> Default for Shared<P> {
    fn default() -> Self {
        Self {
            world: Services::default(),
            relay_status: VecDeque::new(),
        }
    }
}

type App<P> = (Service, Arc<Mutex<Shared<P>>>);

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase", default)]
struct Change {
    phase: Option<ElectionPhase>,
    faults: Option<Vec<String>>,
    slow_decisions: Option<u32>,
    relay_status: Option<VecDeque<u16>>,
    rotate_gateway: Option<u8>,
}

/// An answer with the CORS headers of the real services: the asking page's origin, no credentials.
fn respond(headers: &HeaderMap, status: u16, kind: &str, body: Vec<u8>) -> Response<Body> {
    let mut r = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, kind)
        .header(header::VARY, "Origin");
    if let Some(origin) = headers.get(header::ORIGIN) {
        r = r
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin)
            .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, POST")
            .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "content-type")
            .header(header::ACCESS_CONTROL_EXPOSE_HEADERS, "retry-after");
    }
    if status == 429 {
        r = r.header(header::RETRY_AFTER, "0");
    }
    r.body(Body::from(body)).unwrap()
}

fn lock<P: Serve>(shared: &Mutex<Shared<P>>) -> MutexGuard<'_, Shared<P>> {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

async fn serve<P: Serve + Send + Sync + 'static>(
    State((service, shared)): State<App<P>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    const JSON: &str = "application/json";
    if method == Method::OPTIONS {
        return respond(&headers, StatusCode::NO_CONTENT.as_u16(), JSON, Vec::new());
    }
    let (method, path) = (method.as_str(), uri.path());
    let mut s = lock(&shared);
    let (status, answer) = match service {
        Service::Edevlet => s.world.edevlet_identified(method, path, &body),
        Service::EdevletAnon => s.world.edevlet_anonymous(false, method, path, &body),
        Service::Voting => s.world.voting(false, method, path, &body),
        Service::Relay => match (method, path) {
            ("GET", "/v1/ohttp-keys") => s.world.ohttp_keys(),
            ("POST", "/v1/ohttp") => {
                let refused = s.relay_status.pop_front();
                return match refused {
                    Some(status) => respond(&headers, status, JSON, b"{}".to_vec()),
                    None => match s.world.relay(&body) {
                        Some(encrypted) => {
                            respond(&headers, 200, zkv_ohttp::RESPONSE_MEDIA_TYPE, encrypted)
                        }
                        None => respond(&headers, 400, JSON, b"{}".to_vec()),
                    },
                };
            }
            _ => (404, b"{}".to_vec()),
        },
        Service::Control => control(&mut s, method, path, &body),
    };
    respond(&headers, status, JSON, answer)
}

fn control<P: Serve>(s: &mut Shared<P>, method: &str, path: &str, body: &[u8]) -> world::Answer {
    match (method, path) {
        ("POST", "/reset") => {
            *s = Shared::default();
            (200, b"{}".to_vec())
        }
        ("GET", "/seen") => (200, serde_json::to_vec(&s.world.seen).unwrap()),
        ("GET", "/buckets") => (200, serde_json::to_vec(&s.world.relayed_buckets).unwrap()),
        ("POST", "/set") => {
            let Ok(change) = serde_json::from_slice::<Change>(body) else {
                return (400, b"{}".to_vec());
            };
            if let Some(names) = change.faults {
                let faults = names.iter().map(|n| Fault::from_name(n)).collect();
                // A misspelt fault must not make a test pass by testing nothing.
                let Some(faults) = faults else {
                    return (400, b"{}".to_vec());
                };
                s.world.faults = faults;
            }
            if let Some(phase) = change.phase {
                s.world.phase = phase;
            }
            if let Some(n) = change.slow_decisions {
                s.world.slow_decisions = n;
            }
            if let Some(statuses) = change.relay_status {
                s.relay_status = statuses;
            }
            if let Some(seed) = change.rotate_gateway {
                s.world.rotate_gateway_key(seed);
            }
            (200, b"{}".to_vec())
        }
        _ => (404, b"{}".to_vec()),
    }
}

#[tokio::main]
async fn main() {
    // The one option: the test election's proof profile.
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] | ["--profile", "babybear4"] => run::<Narrow>("babybear4").await,
        ["--profile", "babybear8"] => run::<Wide>("babybear8").await,
        _ => panic!("usage: voter_fixture [--profile babybear4|babybear8]"),
    }
}

/// Serves the world of profile `P` (named `profile` in the first line) until standard input ends.
async fn run<P: Serve + Send + Sync + 'static>(profile: &str) {
    let shared = Arc::new(Mutex::new(Shared::<P>::default()));
    let mut ports = serde_json::Map::new();
    for (name, service) in [
        ("edevlet", Service::Edevlet),
        ("edevletAnon", Service::EdevletAnon),
        ("voting", Service::Voting),
        ("relay", Service::Relay),
        ("control", Service::Control),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        ports.insert(name.into(), origin.into());
        let app = Router::new()
            .fallback(serve::<P>)
            .with_state((service, shared.clone()));
        tokio::spawn(async move { axum::serve(listener, app).await });
    }
    let (admin, edevlet) = lock(&shared).world.anchors();
    println!(
        "{}",
        json!({
            "profile": profile,
            "adminKey": admin,
            "edevletKey": edevlet,
            "services": ports,
            "election": world::election_id().to_hex(),
            "identity": world::IDENTITY,
            "password": world::PASSWORD,
        })
    );
    // Ends with the test process: its end of the pipe closes.
    tokio::task::spawn_blocking(|| std::io::stdin().read_to_end(&mut Vec::new()))
        .await
        .unwrap()
        .unwrap();
}
