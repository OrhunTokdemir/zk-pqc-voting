// SPDX-License-Identifier: MIT OR Apache-2.0

//! A whole OHTTP path on loopback for the tests and the load example: a device (a socket bound to its
//! own address 127.0.0.x), the relay, the gateway, and two stub targets in place of e-Devlet and the
//! voting server that record everything they receive.

#![allow(dead_code)]

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use http_body_util::{BodyExt as _, Full};
use hyper_util::rt::TokioIo;
use tokio::net::TcpSocket;
use tokio::sync::oneshot;
use zk_pqc_voting_relay_mock::gateway::{GatewayConfig, GatewayState};
use zk_pqc_voting_relay_mock::relay::{RelayConfig, RelayState, gateway_body_limit};
use zk_pqc_voting_relay_mock::{gateway, relay};
use zkv_api::API_VERSION;
use zkv_api::ohttp::{OhttpKeysResponse, verify_ohttp_keys};
use zkv_core::statement::{KeyConfigBytes, OhttpKeys, Signed};
use zkv_net::ServeOptions;
use zkv_net::client::{Client, Endpoint};
use zkv_net::http::guard::AllowedOrigins;
use zkv_net::http::limiter::RateLimit;
use zkv_net::http::peers::PeerAllowList;
use zkv_ohttp::padding::{self, InnerResponse};
use zkv_ohttp::{GatewayKey, Kem, KeyConfig, SymmetricSuite, encode_list};
use zkv_pq_crypto::mldsa::{Seed, SigningKey};

/// "Now" for the signed key configurations (2027-01-15).
pub const NOW: u64 = 1_800_000_000;
/// The gateway's key seed in the tests.
pub const SEED: [u8; 32] = [0x42; 32];
/// The voter app's origin (on the relay's allow list).
pub const ORIGIN: &str = "http://127.0.0.1:3000";

/// The administration's test key.
pub fn admin() -> SigningKey {
    SigningKey::from_seed(&Seed::from_bytes([2; 32])).unwrap()
}

/// A device's own loopback address, distinct from the relay's and the gateway's 127.0.0.1.
pub fn device(last: u8) -> IpAddr {
    IpAddr::from([127, 0, 0, last])
}

/// One request a stub target received.
#[derive(Clone, Debug)]
pub struct Seen {
    pub peer: IpAddr,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// A stand-in for e-Devlet or the voting server: records each request and answers JSON whose size
/// depends on the path (as the real answers do), always containing `ANSWER-MARKER`.
pub struct Stub {
    pub addr: SocketAddr,
    pub seen: Arc<Mutex<Vec<Seen>>>,
}

impl Stub {
    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
}

/// The answer's size by path: a permit or receipt is a few KB, a status a few dozen bytes.
pub fn answer_len(path: &str) -> usize {
    match path {
        "/v1/permits" | "/v1/commitments" | "/v1/ballots" => 5_000,
        _ => 40,
    }
}

/// `keep_bodies: false` records the path and the peer only (the load example sends gigabytes).
async fn start_stub(stops: &mut Vec<oneshot::Sender<()>>, keep_bodies: bool) -> Stub {
    let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
    let record = seen.clone();
    let app = Router::new().fallback(
        move |ConnectInfo(peer): ConnectInfo<SocketAddr>,
              uri: Uri,
              headers: HeaderMap,
              body: Bytes| {
            let record = record.clone();
            async move {
                record.lock().unwrap().push(Seen {
                    peer: peer.ip(),
                    path: uri.path().to_owned(),
                    headers: headers
                        .iter()
                        .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("?").to_owned()))
                        .collect(),
                    body: if keep_bodies {
                        body.to_vec()
                    } else {
                        Vec::new()
                    },
                });
                let filler = "x".repeat(answer_len(uri.path()));
                (
                    StatusCode::OK,
                    [("content-type", "application/json")],
                    format!(r#"{{"v":1,"answer":"ANSWER-MARKER","filler":"{filler}"}}"#),
                )
            }
        },
    );
    let addr = serve(app, stops).await;
    Stub { addr, seen }
}

/// Serves `app` on 127.0.0.1 with the services' listener (peer addresses reach the handlers).
async fn serve(app: Router, stops: &mut Vec<oneshot::Sender<()>>) -> SocketAddr {
    let options = ServeOptions {
        tls: None,
        keep_alive: false,
    };
    let listener = zkv_net::bind("127.0.0.1:0".parse().unwrap(), &options)
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel::<()>();
    stops.push(stop);
    tokio::spawn(zkv_net::serve(listener, app, options, async {
        let _ = stopped.await;
    }));
    addr
}

/// A plain-HTTP loopback client.
pub fn client(addr: SocketAddr, max_body: usize) -> Client {
    Client::new(
        Endpoint::parse(&format!("http://127.0.0.1:{}", addr.port())).unwrap(),
        None,
        Duration::from_secs(30),
        max_body,
    )
    .unwrap()
}

/// The administration's signature on `key`'s configuration, valid until `not_after`.
pub fn sign_keys(admin: &SigningKey, key: &GatewayKey, not_after: u64) -> OhttpKeysResponse {
    OhttpKeysResponse {
        v: API_VERSION,
        signed: Signed::sign(
            OhttpKeys {
                key_configs: KeyConfigBytes(encode_list(std::slice::from_ref(key.config()))),
                not_after,
            },
            admin,
        )
        .unwrap(),
    }
}

/// How a test network is set up.
#[derive(Clone)]
pub struct Options {
    pub kem: Kem,
    /// Per device address at the relay.
    pub relay_limit: RateLimit,
    pub exempt: &'static str,
    /// Addresses the gateway accepts, and whether it accepts any (development).
    pub relays: &'static str,
    pub allow_any_relay: bool,
    /// Whether the stub targets keep the bodies they receive.
    pub keep_bodies: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            kem: Kem::XWing,
            relay_limit: RateLimit::new(10_000, 10_000).unwrap(),
            exempt: "",
            relays: "127.0.0.1",
            allow_any_relay: false,
            keep_bodies: true,
        }
    }
}

/// A running relay, gateway and two stub targets.
pub struct Net {
    pub relay: SocketAddr,
    pub gateway: SocketAddr,
    pub relay_state: Arc<RelayState>,
    pub gateway_state: Arc<GatewayState>,
    pub voting: Stub,
    pub edevlet: Stub,
    stops: Vec<oneshot::Sender<()>>,
}

impl Net {
    pub async fn start(options: Options) -> Self {
        let mut stops = Vec::new();
        let voting = start_stub(&mut stops, options.keep_bodies).await;
        let edevlet = start_stub(&mut stops, options.keep_bodies).await;
        let key = GatewayKey::derive(options.kem, &SEED).unwrap();
        let keys = sign_keys(&admin(), &key, NOW + 86_400);
        let max_answer = padding::MAX_RESPONSE_BUCKETS * padding::RESPONSE_BUCKET;
        let gateway_state = Arc::new(
            GatewayState::new(
                GatewayConfig {
                    key,
                    keys,
                    relays: PeerAllowList::parse(options.relays).unwrap(),
                    allow_any_relay: options.allow_any_relay,
                    voting: client(voting.addr, max_answer),
                    edevlet: client(edevlet.addr, max_answer),
                },
                admin().public_key(),
                NOW,
            )
            .unwrap(),
        );
        let gateway = serve(gateway::router(gateway_state.clone()), &mut stops).await;
        let relay_state = RelayState::new(RelayConfig {
            gateway: client(gateway, gateway_body_limit()),
            origins: AllowedOrigins::parse(ORIGIN).unwrap(),
            limit: options.relay_limit,
            exempt: PeerAllowList::parse(options.exempt).unwrap(),
        });
        let relay = serve(relay::router(relay_state.clone()), &mut stops).await;
        Self {
            relay,
            gateway,
            relay_state,
            gateway_state,
            voting,
            edevlet,
            stops,
        }
    }
}

/// An HTTP exchange from the address `from` (a device), with exactly the given headers.
pub async fn raw(
    from: IpAddr,
    to: SocketAddr,
    method: Method,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (StatusCode, HeaderMap, Bytes) {
    let socket = TcpSocket::new_v4().unwrap();
    socket.bind(SocketAddr::new(from, 0)).unwrap();
    let tcp = socket.connect(to).await.unwrap();
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(tcp))
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = connection.await;
    });
    let mut request = hyper::Request::builder()
        .method(method)
        .uri(path)
        .header("host", to.to_string());
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = sender
        .send_request(request.body(Full::new(Bytes::from(body))).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, body)
}

/// The device fetches the key configuration through the relay and checks the administration's
/// signature, as the voter application does.
pub async fn fetch_config(net: &Net, from: IpAddr) -> KeyConfig {
    let (status, _, body) = raw(from, net.relay, Method::GET, "/v1/ohttp-keys", &[], vec![]).await;
    assert_eq!(status, StatusCode::OK);
    let keys: OhttpKeysResponse = serde_json::from_slice(&body).unwrap();
    verify_ohttp_keys(&keys, admin().public_key(), NOW).unwrap()
}

/// What crossed the relay for one request: the bytes the device sent and got back.
pub struct Exchange {
    pub outer_status: StatusCode,
    pub enc_request: Vec<u8>,
    pub enc_response: Bytes,
    /// The decrypted answer, if the relay answered 200.
    pub answer: Option<InnerResponse>,
}

/// Encrypts an already padded request to `config`, sends it through the relay from `from` with the
/// extra outer `headers`, and decrypts the answer.
pub async fn send_padded(
    net: &Net,
    from: IpAddr,
    config: &KeyConfig,
    padded: &[u8],
    headers: &[(&str, &str)],
) -> Exchange {
    let (enc_request, client) =
        zkv_ohttp::encapsulate(config, SymmetricSuite::DEFAULT, padded).unwrap();
    let mut all = vec![("content-type", zkv_ohttp::REQUEST_MEDIA_TYPE)];
    all.extend_from_slice(headers);
    let (outer_status, _, enc_response) = raw(
        from,
        net.relay,
        Method::POST,
        "/v1/ohttp",
        &all,
        enc_request.clone(),
    )
    .await;
    let answer = (outer_status == StatusCode::OK)
        .then(|| padding::decode_response(&client.decapsulate(&enc_response).unwrap()).unwrap());
    Exchange {
        outer_status,
        enc_request,
        enc_response,
        answer,
    }
}

/// A device's JSON `POST` to `authority` and `path` through the relay.
pub async fn send(
    net: &Net,
    from: IpAddr,
    config: &KeyConfig,
    authority: &str,
    path: &str,
    json: &[u8],
) -> Exchange {
    let padded = padding::encode_request(authority, path, json).unwrap();
    send_padded(net, from, config, &padded, &[]).await
}

/// Whether `needle` occurs in `haystack`.
pub fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// The outcome of a simulated election.
#[derive(Debug, Default)]
pub struct LoadReport {
    pub voters: usize,
    pub requests: usize,
    /// Answered 200 by the relay and decrypted.
    pub ok: usize,
    /// Refused by the relay's rate limit.
    pub rate_limited: usize,
    /// Anything else.
    pub errors: usize,
    pub seconds: f64,
}

/// One voter's five requests, in the order a device sends them: permit, commitment and its status,
/// ballot and its status. The proofs are stand-ins of the measured size (about 122 KB, base64 in JSON).
pub fn voter_requests() -> Vec<(&'static str, &'static str, Vec<u8>)> {
    let proof = format!(r#"{{"v":1,"proof":"{}"}}"#, "A".repeat(163_000)).into_bytes();
    let status = br#"{"v":1}"#.to_vec();
    vec![
        ("edevlet", "/v1/permits", proof.clone()),
        ("voting", "/v1/commitments", proof.clone()),
        ("voting", "/v1/commitments/status", status.clone()),
        ("voting", "/v1/ballots", proof),
        ("voting", "/v1/ballots/status", status),
    ]
}

/// `voters` voters from one address (`from`), `concurrency` of them at a time: an automated mock
/// election on one machine.
pub async fn simulate(
    net: &Arc<Net>,
    from: IpAddr,
    voters: usize,
    concurrency: usize,
) -> LoadReport {
    let config = Arc::new(fetch_config(net, from).await);
    let next = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let started = std::time::Instant::now();
    let mut tasks = Vec::new();
    for _ in 0..concurrency.max(1) {
        let (net, config, next) = (net.clone(), config.clone(), next.clone());
        tasks.push(tokio::spawn(async move {
            let mut report = LoadReport::default();
            let requests = voter_requests();
            while next.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < voters {
                report.voters += 1;
                for (authority, path, body) in &requests {
                    report.requests += 1;
                    let x = send(&net, from, &config, authority, path, body).await;
                    match (x.outer_status, x.answer) {
                        (StatusCode::OK, Some(a)) if a.status == 200 => report.ok += 1,
                        (StatusCode::TOO_MANY_REQUESTS, _) => report.rate_limited += 1,
                        _ => report.errors += 1,
                    }
                }
            }
            report
        }));
    }
    let mut total = LoadReport::default();
    for task in tasks {
        let r = task.await.unwrap();
        total.voters += r.voters;
        total.requests += r.requests;
        total.ok += r.ok;
        total.rate_limited += r.rate_limited;
        total.errors += r.errors;
    }
    total.seconds = started.elapsed().as_secs_f64();
    total
}
