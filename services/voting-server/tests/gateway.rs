// SPDX-License-Identifier: MIT OR Apache-2.0

//! The voting server behind the OHTTP relay and gateway (docs/decisions.md, "Faz 6"):
//!
//! - outside development the voter endpoints answer only the gateway's address; a device that connects
//!   directly is refused (403), the reads and the administration's endpoints stay reachable, and the two
//!   limits (the gateway's shared ceiling, the strict per-address one) apply;
//! - end to end, with real proofs and the real verifier worker: a device sends its commitment and its
//!   ballot through the relay and the gateway, and checks the receipt it gets back.

mod common;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::StatusCode;
use common::*;
use tokio::sync::oneshot;
use zk_pqc_voting_relay_mock::gateway::{GatewayConfig, GatewayState};
use zk_pqc_voting_relay_mock::relay::{RelayConfig, RelayState, gateway_body_limit};
use zk_pqc_voting_relay_mock::{gateway, relay};
use zkv_api::API_VERSION;
use zkv_api::ohttp::{OhttpKeysResponse, verify_ohttp_keys};
use zkv_api::voting::{
    BallotResponse, BallotState, CommitmentResponse, CommitmentState, verify_receipt,
};
use zkv_core::Vote;
use zkv_core::statement::{KeyConfigBytes, OhttpKeys, Signed};
use zkv_net::ServeOptions;
use zkv_net::client::{Client, Endpoint};
use zkv_net::http::guard::AllowedOrigins;
use zkv_net::http::limiter::RateLimit;
use zkv_net::http::peers::{PeerAllowList, VoterAccess};
use zkv_ohttp::padding::{self, InnerResponse};
use zkv_ohttp::{GatewayKey, Kem, KeyConfig, SymmetricSuite, encode_list};

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn outside_development_voter_requests_come_only_from_the_gateway() {
    let gateway_peer = peer(1); // 127.0.0.1, on VOTING_GATEWAY_ADDRS
    let direct = peer(2); // a device that skipped the relay
    let h = Harness::with_access(VoterAccess::new(
        PeerAllowList::parse("127.0.0.1").unwrap(),
        false,
        RateLimit::new(3, 1).unwrap(),
        RateLimit::new(2, 1).unwrap(),
    ))
    .await;

    for path in [
        "/v1/commitments",
        "/v1/commitments/status",
        "/v1/ballots",
        "/v1/ballots/status",
    ] {
        let a = send_from(&h, post(path, "{}"), direct).await;
        assert_eq!(
            (a.status, a.code().as_str()),
            (StatusCode::FORBIDDEN, "forbidden"),
            "{path}"
        );
    }
    // From the gateway the request reaches the handler (which refuses the empty body).
    let a = send_from(&h, post("/v1/ballots/status", "{}"), gateway_peer).await;
    assert_eq!(a.status, StatusCode::BAD_REQUEST);

    // Reads stay open to anyone and are not limited.
    let path = format!("/v1/elections/{}", election().to_hex());
    for _ in 0..5 {
        assert_eq!(
            send_from(&h, get(&path), direct).await.status,
            StatusCode::NOT_FOUND
        );
    }
    // The administration's POSTs come directly, under the strict per-address limit.
    for _ in 0..2 {
        let a = send_from(&h, post("/v1/elections", "{}"), direct).await;
        assert_eq!(a.status, StatusCode::BAD_REQUEST);
    }
    let a = send_from(&h, post("/v1/elections", "{}"), direct).await;
    assert_eq!(a.status, StatusCode::TOO_MANY_REQUESTS);

    // The gateway's shared ceiling (3 at once here; one was used above).
    for _ in 0..2 {
        let a = send_from(&h, post("/v1/ballots/status", "{}"), gateway_peer).await;
        assert_eq!(a.status, StatusCode::BAD_REQUEST);
    }
    let a = send_from(&h, post("/v1/ballots/status", "{}"), gateway_peer).await;
    assert_eq!(a.status, StatusCode::TOO_MANY_REQUESTS);
    h.cleanup().await;
}

/// Serves `app` on 127.0.0.1 until the sender is dropped.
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

fn client(addr: SocketAddr, max_body: usize) -> Client {
    Client::new(
        Endpoint::parse(&format!("http://127.0.0.1:{}", addr.port())).unwrap(),
        None,
        Duration::from_secs(60),
        max_body,
    )
    .unwrap()
}

/// The relay and the gateway in front of the harness's server; returns the device's client for the
/// relay.
async fn ohttp_path(h: &Harness, stops: &mut Vec<oneshot::Sender<()>>) -> Client {
    let server = serve(h.router.clone(), stops).await;
    let key = GatewayKey::derive(Kem::XWing, &[0x42; 32]).unwrap();
    let keys = OhttpKeysResponse {
        v: API_VERSION,
        signed: Signed::sign(
            OhttpKeys {
                key_configs: KeyConfigBytes(encode_list(std::slice::from_ref(key.config()))),
                not_after: VOTE_END,
            },
            &h.admin,
        )
        .unwrap(),
    };
    let max_answer = padding::MAX_RESPONSE_BUCKETS * padding::RESPONSE_BUCKET;
    let state = GatewayState::new(
        GatewayConfig {
            key,
            keys,
            relays: PeerAllowList::parse("127.0.0.1").unwrap(),
            allow_any_relay: false,
            voting: client(server, max_answer),
            // Not used here: e-Devlet's permits go the same way (services/relay-mock/tests).
            edevlet: client("127.0.0.1:9".parse().unwrap(), max_answer),
        },
        h.admin.public_key(),
        CUTOFF,
    )
    .unwrap();
    let gateway = serve(gateway::router(Arc::new(state)), stops).await;
    let relay_state = RelayState::new(RelayConfig {
        gateway: client(gateway, gateway_body_limit()),
        origins: AllowedOrigins::default(),
        limit: RateLimit::new(100, 100).unwrap(),
        exempt: PeerAllowList::default(),
    });
    let relay = serve(relay::router(relay_state), stops).await;
    client(relay, gateway_body_limit())
}

/// The device: the gateway's key configuration, checked against the administration's key.
async fn fetch_config(h: &Harness, relay: &Client) -> KeyConfig {
    let (status, body) = relay.get("/v1/ohttp-keys").await.unwrap();
    assert_eq!(status, StatusCode::OK);
    let keys: OhttpKeysResponse = serde_json::from_slice(&body).unwrap();
    verify_ohttp_keys(&keys, h.admin.public_key(), CUTOFF).unwrap()
}

/// The device: one JSON request to the voting server through the relay.
async fn through(
    relay: &Client,
    config: &KeyConfig,
    path: &str,
    body: &serde_json::Value,
) -> InnerResponse {
    let padded =
        padding::encode_request("voting", path, &serde_json::to_vec(body).unwrap()).unwrap();
    let (enc_request, state) =
        zkv_ohttp::encapsulate(config, SymmetricSuite::DEFAULT, &padded).unwrap();
    let reply = relay
        .post(
            "/v1/ohttp",
            zkv_ohttp::REQUEST_MEDIA_TYPE,
            enc_request.into(),
        )
        .await
        .unwrap();
    assert_eq!(reply.status, StatusCode::OK);
    padding::decode_response(&state.decapsulate(&reply.body).unwrap()).unwrap()
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_commitment_and_a_ballot_through_the_relay_get_verifiable_answers() {
    let mut h = Harness::new().await;
    let eligibility = to_preparation(&h, &[1, 2, 3]).await;
    h.start_worker();
    let mut stops = Vec::new();
    let relay = ohttp_path(&h, &mut stops).await;
    let config = fetch_config(&h, &relay).await;

    // Proof 1 through the relay: the commitment is verified and accepted.
    let body = commitment_body(1, &permit_proof(1, &eligibility));
    let answer = through(&relay, &config, "/v1/commitments", &body).await;
    assert_eq!(
        answer.status,
        200,
        "{}",
        String::from_utf8_lossy(&answer.body)
    );
    let mut state = serde_json::from_slice::<CommitmentResponse>(&answer.body)
        .unwrap()
        .state;
    let status = serde_json::json!({
        "v": API_VERSION,
        "election_id": election(),
        "commitment": voter(1).commitment(&election()),
    });
    for _ in 0..50 {
        if state != CommitmentState::Pending {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        let a = through(&relay, &config, "/v1/commitments/status", &status).await;
        state = serde_json::from_slice::<CommitmentResponse>(&a.body)
            .unwrap()
            .state;
    }
    assert_eq!(state, CommitmentState::Accepted);

    // Proof 2 through the relay: the receipt names this N_e and vote under the server's key.
    let tree = to_voting(&h).await;
    let body = ballot_body(1, 2, &ballot_proof(1, &tree, 2));
    let answer = through(&relay, &config, "/v1/ballots", &body).await;
    assert_eq!(
        answer.status,
        200,
        "{}",
        String::from_utf8_lossy(&answer.body)
    );
    let mut response: BallotResponse = serde_json::from_slice(&answer.body).unwrap();
    let status = serde_json::json!({
        "v": API_VERSION,
        "election_id": election(),
        "nullifier": voter(1).nullifier(&election()),
    });
    for _ in 0..50 {
        if response.state != BallotState::Pending {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        let a = through(&relay, &config, "/v1/ballots/status", &status).await;
        response = serde_json::from_slice(&a.body).unwrap();
    }
    assert_eq!(response.state, BallotState::Verified);
    verify_receipt(
        &response,
        h.server.public_key(),
        &election(),
        &voter(1).nullifier(&election()),
        Vote(2),
    )
    .unwrap();

    drop(stops);
    h.cleanup().await;
}
