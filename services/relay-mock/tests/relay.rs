// SPDX-License-Identifier: MIT OR Apache-2.0

//! The relay and the gateway together (docs/decisions.md, "Faz 6"): the target never sees the device's
//! address or headers, the relay never sees the content, every request and answer has the same size on
//! the wire, the gateway forwards only the voter endpoints, the KEM can be switched, only the relay may
//! call the gateway, and the relay limits each device address.

mod common;

use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use common::*;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use zk_pqc_voting_relay_mock::gateway::{GatewayConfig, GatewayCounters, GatewayState};
use zk_pqc_voting_relay_mock::relay::RelayCounters;
use zkv_api::ProofBytes;
use zkv_api::voting::{BallotRequest, CommitmentRequest};
use zkv_core::statement::{Permit, Signed};
use zkv_core::{ElectionId, Secret, Vote};
use zkv_net::http::limiter::RateLimit;
use zkv_net::http::peers::PeerAllowList;
use zkv_ohttp::padding::{
    self, InnerRequest, REQUEST_BUCKET, encapsulated_request_len, encapsulated_response_len,
};
use zkv_ohttp::{GatewayKey, Kem};

#[tokio::test]
async fn the_target_sees_neither_the_device_address_nor_its_headers() {
    let net = Net::start(Options::default()).await;
    let me = device(7);
    let config = fetch_config(&net, me).await;

    let body = br#"{"v":1,"note":"MARKER-BODY"}"#;
    let padded = padding::encode_request("voting", "/v1/ballots/status", body).unwrap();
    // Everything a device (or a proxy in front of it) might add to identify itself.
    let x = send_padded(
        &net,
        me,
        &config,
        &padded,
        &[
            ("x-forwarded-for", "127.0.0.7"),
            ("forwarded", "for=127.0.0.7"),
            ("via", "1.1 device"),
            ("user-agent", "DeviceMarker/1.0"),
            ("x-device-marker", "MARKER-HEADER"),
            ("origin", ORIGIN),
        ],
    )
    .await;
    assert_eq!(x.outer_status, StatusCode::OK);
    let answer = x.answer.unwrap();
    assert_eq!(answer.status, 200);
    assert!(contains(&answer.body, b"ANSWER-MARKER"));

    // The target got the request, from the gateway's address, with only the gateway's own headers.
    let seen = net.voting.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].peer, device(1), "the gateway's address (127.0.0.1)");
    assert_ne!(seen[0].peer, me);
    assert_eq!(seen[0].path, "/v1/ballots/status");
    assert_eq!(seen[0].body, body);
    let mut names: Vec<&str> = seen[0].headers.iter().map(|(n, _)| n.as_str()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        ["connection", "content-length", "content-type", "host"]
    );
    for (_, value) in &seen[0].headers {
        for leak in ["127.0.0.7", "MARKER-HEADER", "DeviceMarker", "device"] {
            assert!(!value.contains(leak), "{value}");
        }
    }

    // What crossed the relay is ciphertext: neither the request's nor the answer's plain text.
    assert!(!contains(&x.enc_request, b"MARKER-BODY"));
    assert!(!contains(&x.enc_request, b"ballots"));
    assert!(!contains(&x.enc_response, b"ANSWER-MARKER"));

    // A request with a cookie is refused at the relay and never forwarded.
    let before = GatewayCounters::get(&net.gateway_state.counters.forwarded);
    let x = send_padded(&net, me, &config, &padded, &[("cookie", "session=1")]).await;
    assert_eq!(x.outer_status, StatusCode::BAD_REQUEST);
    assert_eq!(
        GatewayCounters::get(&net.gateway_state.counters.forwarded),
        before
    );
    // So is anything that is not an encapsulated request.
    let (status, _, _) = raw(
        me,
        net.relay,
        Method::POST,
        "/v1/ohttp",
        &[("content-type", "application/json")],
        b"{}".to_vec(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn every_request_and_answer_has_the_same_size_on_the_wire() {
    let net = Net::start(Options::default()).await;
    let me = device(7);
    let config = fetch_config(&net, me).await;

    // A permit request, a commitment, a ballot (each with a proof of about 122 KB in base64) and the
    // status queries; the stubs answer 40 to 5,000 bytes.
    let proof = format!(r#""{}""#, "A".repeat(163_000));
    let requests = [
        ("edevlet", "/v1/permits", proof.as_bytes().to_vec()),
        ("voting", "/v1/commitments", proof.as_bytes().to_vec()),
        ("voting", "/v1/commitments/status", br#"{"v":1}"#.to_vec()),
        ("voting", "/v1/ballots", proof.as_bytes().to_vec()),
        ("voting", "/v1/ballots/status", br#"{"v":1}"#.to_vec()),
    ];
    for (authority, path, body) in &requests {
        let x = send(&net, me, &config, authority, path, body).await;
        assert_eq!(x.outer_status, StatusCode::OK, "{path}");
        assert_eq!(
            x.enc_request.len(),
            encapsulated_request_len(Kem::XWing, 1),
            "{path}"
        );
        assert_eq!(x.enc_response.len(), encapsulated_response_len(1), "{path}");
        let answer = x.answer.unwrap();
        assert!(answer.body.len() >= answer_len(path), "{path}");
    }
    assert_eq!(net.edevlet.seen().len(), 1);
    assert_eq!(net.voting.seen().len(), 4);

    // A body of any other length is refused by the relay and never reaches the gateway.
    let mut odd = send(&net, me, &config, "voting", "/v1/ballots/status", b"{}")
        .await
        .enc_request;
    odd.push(0);
    let before = RelayCounters::get(&net.relay_state.counters.forwarded);
    let (status, _, _) = raw(
        me,
        net.relay,
        Method::POST,
        "/v1/ohttp",
        &[("content-type", zkv_ohttp::REQUEST_MEDIA_TYPE)],
        odd,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        RelayCounters::get(&net.relay_state.counters.forwarded),
        before
    );
}

#[test]
fn the_largest_real_request_fits_one_bucket() {
    // A commitment: e-Devlet's permit (an ML-DSA-65 signature) and a proof at the stated upper bound of
    // 200 KB (measured: about 122 KB, docs/METRICS.md). A ballot carries the same proof without the
    // permit.
    let signer = admin();
    let election = ElectionId::random().unwrap();
    let secret = Secret::from_bytes([3; 32]);
    let permit = Signed::sign(
        Permit {
            election_id: election,
            commitment: secret.commitment(&election),
        },
        &signer,
    )
    .unwrap();
    let proof = ProofBytes(vec![0xa5; 200_000]);
    let commitment = serde_json::to_vec(&CommitmentRequest {
        v: 1,
        permit,
        proof: proof.clone(),
    })
    .unwrap();
    let ballot = serde_json::to_vec(&BallotRequest {
        v: 1,
        election_id: election,
        nullifier: secret.nullifier(&election),
        vote: Vote(1),
        proof,
    })
    .unwrap();
    for (path, body) in [("/v1/commitments", commitment), ("/v1/ballots", ballot)] {
        let padded = padding::encode_request("voting", path, &body).unwrap();
        assert_eq!(padded.len(), REQUEST_BUCKET, "{path}: {} bytes", body.len());
    }
}

/// A BabyBear⁸ election (docs/decisions.md, "Faz 11b"): the wide permit and C_e, a proof at an upper bound of
/// 450 KB (measured: about 400 KB, reports/2026-12-18-babybear8-ic-katman.md) fit the two buckets its
/// requests are padded to.
#[test]
fn the_largest_real_babybear8_request_fits_two_buckets() {
    let signer = admin();
    let election = ElectionId::random().unwrap();
    let secret = Secret::from_bytes([3; 32]);
    let permit = Signed::sign(
        zkv_core::statement::wide::Permit {
            election_id: election,
            commitment: secret.commitment_wide(&election),
        },
        &signer,
    )
    .unwrap();
    let proof = ProofBytes(vec![0xa5; 450_000]);
    let commitment = serde_json::to_vec(&zkv_api::wide::CommitmentRequest {
        v: 1,
        permit,
        proof: proof.clone(),
    })
    .unwrap();
    let ballot = serde_json::to_vec(&zkv_api::wide::BallotRequest {
        v: 1,
        election_id: election,
        nullifier: secret.nullifier_wide(&election),
        vote: Vote(1),
        proof,
    })
    .unwrap();
    for (path, body) in [("/v1/commitments", commitment), ("/v1/ballots", ballot)] {
        let padded = padding::encode_request_padded(
            "voting",
            path,
            &body,
            padding::BABYBEAR8_REQUEST_BUCKETS,
        )
        .unwrap();
        assert_eq!(
            padded.len(),
            2 * REQUEST_BUCKET,
            "{path}: {} bytes",
            body.len()
        );
    }
}

#[tokio::test]
async fn the_gateway_forwards_only_the_voter_endpoints() {
    let net = Net::start(Options::default()).await;
    let me = device(7);
    let config = fetch_config(&net, me).await;
    let json = || ("content-type".to_owned(), "application/json".to_owned());
    let request = |method: &str, authority: &str, path: &str, headers| InnerRequest {
        method: method.into(),
        scheme: "https".into(),
        authority: authority.into(),
        path: path.into(),
        headers,
        body: b"{}".to_vec(),
    };
    let refused = [
        // The administration's endpoints and e-Devlet's registration are not reachable.
        (
            request("POST", "voting", "/v1/elections", vec![json()]),
            404,
        ),
        (
            request("POST", "edevlet", "/v1/registration", vec![json()]),
            404,
        ),
        (request("POST", "voting", "/v1/permits", vec![json()]), 404),
        // Nor another host, another method, or a header that could identify the device.
        (
            request("POST", "127.0.0.1:8080", "/v1/ballots", vec![json()]),
            404,
        ),
        (request("GET", "voting", "/v1/ballots", vec![json()]), 400),
        (
            request(
                "POST",
                "voting",
                "/v1/ballots",
                vec![json(), ("x-forwarded-for".into(), "127.0.0.7".into())],
            ),
            400,
        ),
        (request("POST", "voting", "/v1/ballots", vec![]), 400),
    ];
    for (inner, status) in refused {
        let padded = padding::encode_inner_request(&inner).unwrap();
        let x = send_padded(&net, me, &config, &padded, &[]).await;
        // Refusals are answered inside the encryption, at the normal size.
        assert_eq!(x.outer_status, StatusCode::OK);
        assert_eq!(x.enc_response.len(), encapsulated_response_len(1));
        assert_eq!(x.answer.unwrap().status, status, "{inner:?}");
    }
    assert!(net.voting.seen().is_empty());
    assert!(net.edevlet.seen().is_empty());
    assert_eq!(
        GatewayCounters::get(&net.gateway_state.counters.refused_inner),
        7
    );
}

#[tokio::test]
async fn a_kem_switch_takes_effect_with_the_new_signed_configuration() {
    let me = device(7);
    let xwing = Net::start(Options::default()).await;
    let old = fetch_config(&xwing, me).await;
    assert_eq!((old.kem, old.key_id), (Kem::XWing, 1));
    let x = send(&xwing, me, &old, "voting", "/v1/ballots/status", b"{}").await;
    assert_eq!(x.answer.unwrap().status, 200);

    // The same seed, OHTTP_GATEWAY_KEM=mlkem768, a new signed configuration.
    let mlkem = Net::start(Options {
        kem: Kem::MlKem768,
        ..Options::default()
    })
    .await;
    // A device still holding the X-Wing configuration is told to fetch it again.
    let x = send(&mlkem, me, &old, "voting", "/v1/ballots/status", b"{}").await;
    assert_eq!(x.outer_status, StatusCode::BAD_REQUEST);
    assert!(mlkem.voting.seen().is_empty());

    let new = fetch_config(&mlkem, me).await;
    assert_eq!((new.kem, new.key_id), (Kem::MlKem768, 2));
    let x = send(&mlkem, me, &new, "voting", "/v1/ballots/status", b"{}").await;
    assert_eq!(x.answer.unwrap().status, 200);
    assert_eq!(
        x.enc_request.len(),
        encapsulated_request_len(Kem::MlKem768, 1)
    );
}

#[test]
fn the_gateway_refuses_a_configuration_devices_would_refuse() {
    let admin = admin();
    let start = |key: GatewayKey, keys, relays: &str, any: bool| {
        let max = 1 << 20;
        let unused = "127.0.0.1:9".parse().unwrap();
        GatewayState::new(
            GatewayConfig {
                key,
                keys,
                relays: PeerAllowList::parse(relays).unwrap(),
                allow_any_relay: any,
                voting: client(unused, max),
                edevlet: client(unused, max),
            },
            admin.public_key(),
            NOW,
        )
    };
    let key = || GatewayKey::derive(Kem::XWing, &SEED).unwrap();
    let good = sign_keys(&admin, &key(), NOW + 60);
    assert!(start(key(), good.clone(), "127.0.0.1", false).is_ok());

    // Signed by someone else, expired, for another KEM or another seed.
    let stranger = zkv_pq_crypto::mldsa::SigningKey::from_seed(
        &zkv_pq_crypto::mldsa::Seed::from_bytes([9; 32]),
    )
    .unwrap();
    let cases = [
        sign_keys(&stranger, &key(), NOW + 60),
        sign_keys(&admin, &key(), NOW - 1),
        sign_keys(
            &admin,
            &GatewayKey::derive(Kem::MlKem768, &SEED).unwrap(),
            NOW + 60,
        ),
        sign_keys(
            &admin,
            &GatewayKey::derive(Kem::XWing, &[7; 32]).unwrap(),
            NOW + 60,
        ),
    ];
    for keys in cases {
        assert!(start(key(), keys, "127.0.0.1", false).is_err());
    }
    // Outside development an empty relay list would refuse every request.
    assert!(start(key(), good.clone(), "", false).is_err());
    assert!(start(key(), good, "", true).is_ok());
}

#[tokio::test]
async fn only_the_relay_may_call_the_gateway() {
    let net = Net::start(Options::default()).await;
    let stranger = device(9);
    let config = fetch_config(&net, device(7)).await;
    let (enc_request, _) = zkv_ohttp::encapsulate(
        &config,
        zkv_ohttp::SymmetricSuite::DEFAULT,
        &padding::encode_request("voting", "/v1/ballots/status", b"{}").unwrap(),
    )
    .unwrap();

    // Directly to the gateway from another address: refused, for requests and for the keys.
    let (status, _, _) = raw(
        stranger,
        net.gateway,
        Method::POST,
        "/v1/ohttp",
        &[("content-type", zkv_ohttp::REQUEST_MEDIA_TYPE)],
        enc_request.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = raw(
        stranger,
        net.gateway,
        Method::GET,
        "/v1/ohttp-keys",
        &[],
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(net.voting.seen().is_empty());
    assert_eq!(
        GatewayCounters::get(&net.gateway_state.counters.not_from_relay),
        2
    );

    // In development any address is accepted (the devtool may call the gateway directly).
    let dev = Net::start(Options {
        allow_any_relay: true,
        relays: "",
        ..Options::default()
    })
    .await;
    let (status, _, _) = raw(
        stranger,
        dev.gateway,
        Method::GET,
        "/v1/ohttp-keys",
        &[],
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn the_relay_limits_each_device_address_except_exempt_ones() {
    let net = Net::start(Options {
        relay_limit: RateLimit::new(2, 1).unwrap(),
        exempt: "127.0.0.8",
        ..Options::default()
    })
    .await;
    let keys = |from| raw(from, net.relay, Method::GET, "/v1/ohttp-keys", &[], vec![]);

    for _ in 0..2 {
        assert_eq!(keys(device(7)).await.0, StatusCode::OK);
    }
    let (status, headers, _) = keys(device(7)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(headers.contains_key("retry-after"));
    // Another device is not affected; the exempt address (one machine running the mock election) is
    // never limited.
    assert_eq!(keys(device(6)).await.0, StatusCode::OK);
    for _ in 0..10 {
        assert_eq!(keys(device(8)).await.0, StatusCode::OK);
    }
    assert_eq!(
        net.relay_state
            .counters
            .rate_limited
            .load(Ordering::Relaxed),
        1
    );
}

/// The status line of the answer to a request whose body never arrives: the header announces 1 MB, and nothing
/// follows.
async fn status_without_the_body(from: IpAddr, to: SocketAddr) -> String {
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.bind(SocketAddr::new(from, 0)).unwrap();
    let mut tcp = socket.connect(to).await.unwrap();
    let head = format!(
        "POST /v1/ohttp HTTP/1.1\r\nHost: x\r\nContent-Type: {}\r\nContent-Length: 1000000\r\n\r\n",
        zkv_ohttp::REQUEST_MEDIA_TYPE
    );
    tcp.write_all(head.as_bytes()).await.unwrap();
    let mut status = [0u8; 12];
    // Far below the 60 s a body may take: the answer does not wait for it.
    tokio::time::timeout(Duration::from_secs(10), tcp.read_exact(&mut status))
        .await
        .expect("an answer before the body")
        .unwrap();
    String::from_utf8(status.to_vec()).unwrap()
}

/// Who may ask is decided before the body (up to 1.25 MiB) is read, at the relay and at the gateway: a refused
/// client cannot make either hold memory for it.
#[tokio::test]
async fn a_refused_client_is_answered_before_its_body_is_read() {
    let net = Net::start(Options {
        relay_limit: RateLimit::new(1, 1).unwrap(),
        ..Options::default()
    })
    .await;
    // The device's only attempt is used up.
    let keys = raw(
        device(7),
        net.relay,
        Method::GET,
        "/v1/ohttp-keys",
        &[],
        vec![],
    );
    assert_eq!(keys.await.0, StatusCode::OK);
    assert_eq!(
        status_without_the_body(device(7), net.relay).await,
        "HTTP/1.1 429"
    );
    // Not the relay's address.
    assert_eq!(
        status_without_the_body(device(9), net.gateway).await,
        "HTTP/1.1 403"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_small_mock_election_from_one_machine_passes_with_the_dev_exemption() {
    // Every voter from 127.0.0.1, as when the automated mock election runs on one computer
    // (docs/decisions.md, "Faz 6"). The full 1,024-voter measurement is the `relay_load` example.
    let limit = RateLimit::new(20, 60).unwrap();
    let exempt = std::sync::Arc::new(
        Net::start(Options {
            relay_limit: limit,
            exempt: "127.0.0.1",
            keep_bodies: false,
            ..Options::default()
        })
        .await,
    );
    let r = simulate(&exempt, device(1), 64, 8).await;
    assert_eq!((r.voters, r.requests, r.ok), (64, 320, 320), "{r:?}");
    assert_eq!(exempt.voting.seen().len(), 256);
    assert_eq!(exempt.edevlet.seen().len(), 64);

    // Without the exemption one address gets the relay's 20 at once and then 1 a second: the
    // production setting is unusable for a one-machine simulation, which is why the exemption exists.
    let limited = std::sync::Arc::new(
        Net::start(Options {
            relay_limit: limit,
            keep_bodies: false,
            ..Options::default()
        })
        .await,
    );
    let r = simulate(&limited, device(1), 16, 8).await;
    assert!(r.rate_limited > 0, "{r:?}");
    assert_eq!(r.errors, 0, "{r:?}");
}
