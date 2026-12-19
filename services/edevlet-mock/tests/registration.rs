// SPDX-License-Identifier: MIT OR Apache-2.0

//! Registration (identified listener): only TEST- identities, one active K, rate limits, the CSRF
//! layer, strict parsing, and bit-flipped requests (docs/decisions.md, "Faz 4").

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use serde_json::json;
use zkv_api::edevlet::{
    ClientCheckError, RegisterResponse, StatusResponse, verify_registration_ack,
};
use zkv_core::RegistrationKey;
use zkv_core::derive::Secret;

fn k(byte: u8) -> RegistrationKey {
    Secret::from_bytes([byte; 32]).registration_key()
}

fn register_body(identity: &str, password: &str, key: &RegistrationKey) -> String {
    json!({"v": 1, "identity": identity, "password": password, "registration_key": key.to_hex(),
           "registration_key_wide": wide_of(key).to_hex()})
    .to_string()
}

async fn register(h: &Harness, identity: &str, key: &RegistrationKey) -> Answer {
    h.state.limiter.clear();
    send(
        &h.identified,
        post("/v1/registration", register_body(identity, PASSWORD, key)),
        peer(1),
    )
    .await
}

async fn active_key(h: &Harness, identity: &str) -> Option<RegistrationKey> {
    let body = json!({"v": 1, "identity": identity, "password": PASSWORD}).to_string();
    let a = send(
        &h.identified,
        post("/v1/registration/status", body),
        peer(1),
    )
    .await;
    assert_eq!(a.status, StatusCode::OK);
    let status: StatusResponse = a.json();
    assert_eq!(
        status.fingerprint,
        status.registration_key.map(|k| k.fingerprint())
    );
    status.registration_key
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn only_test_identities_are_accepted() {
    let h = Harness::new().await;
    // An 11-digit identity number is refused before any password check or database access.
    let a = register(&h, "12345678901", &k(1)).await;
    assert_eq!(a.status, StatusCode::BAD_REQUEST);
    assert_eq!(h.count("SELECT count(*) FROM registrations").await, 0);
    // Accounts cannot be created for it either.
    let err = zk_pqc_voting_edevlet_mock::accounts::create_test_account(
        &h.db.pool,
        &zk_pqc_voting_edevlet_mock::accounts::TestAccount {
            identity: "12345678901".into(),
            password: PASSWORD.into(),
            birth_date: "1990-01-01".into(),
            province: 6,
        },
        zk_pqc_voting_edevlet_mock::accounts::Argon2Cost::OWASP_MINIMUM,
    )
    .await;
    assert!(err.is_err());
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn one_active_key_and_a_key_never_twice() {
    let h = Harness::new().await;
    h.add_account("TEST-0001", "1990-01-01", 6).await;
    h.add_account("TEST-0002", "1990-01-01", 6).await;
    assert_eq!(active_key(&h, "TEST-0001").await, None);

    // First registration: a signed acknowledgement of exactly this K.
    let a = register(&h, "TEST-0001", &k(1)).await;
    assert_eq!(a.status, StatusCode::OK);
    let ack: RegisterResponse = a.json();
    assert_eq!(
        verify_registration_ack(&ack, &h.edevlet_public, &k(1), &wide_of(&k(1))),
        Ok(())
    );
    // The device would reject the same answer for another K (a swapped K is detected).
    assert_eq!(
        verify_registration_ack(&ack, &h.edevlet_public, &k(2), &wide_of(&k(2))),
        Err(ClientCheckError::WrongValue)
    );
    assert_eq!(
        verify_registration_ack(&ack, &h.edevlet_public, &k(1), &wide_of(&k(2))),
        Err(ClientCheckError::WrongValue)
    );
    assert_eq!(active_key(&h, "TEST-0001").await, Some(k(1)));

    // The same K again: idempotent.
    assert_eq!(
        register(&h, "TEST-0001", &k(1)).await.status,
        StatusCode::OK
    );
    assert_eq!(h.count("SELECT count(*) FROM registrations").await, 1);

    // A new K replaces the old one.
    assert_eq!(
        register(&h, "TEST-0001", &k(2)).await.status,
        StatusCode::OK
    );
    assert_eq!(active_key(&h, "TEST-0001").await, Some(k(2)));
    assert_eq!(
        h.count("SELECT count(*) FROM registrations WHERE revoked")
            .await,
        1
    );

    // A K that was ever registered is refused, for the same or another identity, and nothing changes.
    let again = register(&h, "TEST-0001", &k(1)).await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(active_key(&h, "TEST-0001").await, Some(k(2)));
    let theirs = register(&h, "TEST-0002", &k(2)).await;
    assert_eq!(theirs.status, StatusCode::CONFLICT);
    assert_eq!(active_key(&h, "TEST-0002").await, None);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn wrong_passwords_wait_longer_and_unknown_identities_look_the_same() {
    let h = Harness::new().await;
    h.add_account("TEST-0001", "1990-01-01", 6).await;
    let attempt = |identity: &'static str, password: &'static str, from: u8| {
        let h = &h;
        async move {
            send(
                &h.identified,
                post("/v1/registration", register_body(identity, password, &k(1))),
                peer(from),
            )
            .await
        }
    };

    // Unknown identity and wrong password: the same answer.
    let unknown = attempt("TEST-9999", PASSWORD, 1).await;
    let wrong = attempt("TEST-0001", "wrong", 2).await;
    assert_eq!(unknown.status, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    assert_eq!(unknown.body, wrong.body);

    // Two more wrong passwords (3 in total) are free; the 4th starts the waiting.
    for from in 3..=5 {
        assert_eq!(
            attempt("TEST-0001", "wrong", from).await.status,
            StatusCode::UNAUTHORIZED
        );
    }
    // Now even the right password waits, from any address.
    let blocked = attempt("TEST-0001", PASSWORD, 6).await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(blocked.headers.contains_key("retry-after"));
    assert_eq!(h.count("SELECT count(*) FROM registrations").await, 0);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn an_address_is_limited() {
    let h = Harness::new().await;
    // 20 attempts from one address pass the address limit (and fail on the password: no account)...
    for i in 0..20 {
        let identity = format!("TEST-a{i}");
        let a = send(
            &h.identified,
            post(
                "/v1/registration",
                register_body(&identity, PASSWORD, &k(1)),
            ),
            peer(9),
        )
        .await;
        assert_eq!(a.status, StatusCode::UNAUTHORIZED);
    }
    // ...the 21st is refused before any password work, another address is not.
    let a = send(
        &h.identified,
        post("/v1/registration", register_body("TEST-b", PASSWORD, &k(1))),
        peer(9),
    )
    .await;
    assert_eq!(a.status, StatusCode::TOO_MANY_REQUESTS);
    let b = send(
        &h.identified,
        post("/v1/registration", register_body("TEST-b", PASSWORD, &k(1))),
        peer(10),
    )
    .await;
    assert_eq!(b.status, StatusCode::UNAUTHORIZED);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn csrf_layer() {
    let h = Harness::new().await;
    h.add_account("TEST-0001", "1990-01-01", 6).await;
    let body = register_body("TEST-0001", PASSWORD, &k(1));
    let with = |origin: Option<&str>, content_type: &str| {
        let mut b = Request::post("/v1/registration").header("content-type", content_type);
        if let Some(o) = origin {
            b = b.header("origin", o);
        }
        b.body(Body::from(body.clone())).unwrap()
    };

    // No Origin, a foreign Origin, the "null" origin: 403.
    for origin in [None, Some("http://evil.example"), Some("null")] {
        let a = send(&h.identified, with(origin, "application/json"), peer(1)).await;
        assert_eq!(a.status, StatusCode::FORBIDDEN, "{origin:?}");
    }
    // What an HTML form can send: refused even from the right origin.
    for ct in [
        "application/x-www-form-urlencoded",
        "text/plain",
        "multipart/form-data; boundary=x",
    ] {
        let a = send(&h.identified, with(Some(ORIGIN), ct), peer(1)).await;
        assert_eq!(a.status, StatusCode::BAD_REQUEST, "{ct}");
    }
    assert_eq!(h.count("SELECT count(*) FROM registrations").await, 0);

    // A preflight from the voter app gets CORS without credentials; from elsewhere it gets none.
    let preflight = |origin: &str| {
        Request::options("/v1/registration")
            .header("origin", origin)
            .header("access-control-request-method", "POST")
            .body(Body::empty())
            .unwrap()
    };
    let ok = send(&h.identified, preflight(ORIGIN), peer(1)).await;
    assert_eq!(ok.headers["access-control-allow-origin"], ORIGIN);
    assert!(!ok.headers.contains_key("access-control-allow-credentials"));
    let foreign = send(&h.identified, preflight("http://evil.example"), peer(1)).await;
    assert!(!foreign.headers.contains_key("access-control-allow-origin"));

    // The real request from the voter app works and sets no cookie.
    let a = send(
        &h.identified,
        with(Some(ORIGIN), "application/json"),
        peer(1),
    )
    .await;
    assert_eq!(a.status, StatusCode::OK);
    assert!(!a.headers.contains_key("set-cookie"));
    assert_eq!(a.headers["cache-control"], "no-store");
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn strict_parsing() {
    let h = Harness::new().await;
    h.add_account("TEST-0001", "1990-01-01", 6).await;
    let key = k(1);
    let wide = wide_of(&key).to_hex();
    let cases = [
        // Unknown field.
        json!({"v": 1, "identity": "TEST-0001", "password": PASSWORD,
               "registration_key": key.to_hex(), "registration_key_wide": wide, "session": "x"}),
        // Uppercase hex: another spelling of the same K.
        json!({"v": 1, "identity": "TEST-0001", "password": PASSWORD,
               "registration_key": key.to_hex().to_ascii_uppercase(), "registration_key_wide": wide}),
        // Missing fields (either key), wrong version.
        json!({"v": 1, "identity": "TEST-0001", "password": PASSWORD}),
        json!({"v": 1, "identity": "TEST-0001", "password": PASSWORD,
               "registration_key": key.to_hex()}),
        json!({"v": 1, "identity": "TEST-0001", "password": PASSWORD,
               "registration_key_wide": wide}),
        json!({"v": 2, "identity": "TEST-0001", "password": PASSWORD,
               "registration_key": key.to_hex(), "registration_key_wide": wide}),
        // The wide K where the narrow one goes.
        json!({"v": 1, "identity": "TEST-0001", "password": PASSWORD,
               "registration_key": wide, "registration_key_wide": wide}),
    ];
    for case in cases {
        let a = send(
            &h.identified,
            post("/v1/registration", case.to_string()),
            peer(1),
        )
        .await;
        assert_eq!(a.status, StatusCode::BAD_REQUEST, "{case}");
        // The answer does not echo the request.
        assert!(!String::from_utf8_lossy(&a.body).contains("TEST-0001"));
    }
    // Oversized body: 413 with the JSON error body.
    let big = format!("{{\"v\":1,\"identity\":\"{}\"}}", "x".repeat(70_000));
    let a = send(&h.identified, post("/v1/registration", big), peer(1)).await;
    assert_eq!(a.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(a.code(), "payload_too_large");
    assert_eq!(h.count("SELECT count(*) FROM registrations").await, 0);
    h.cleanup().await;
}

/// Flips every bit of a valid registration request. Each altered request is either refused (4xx, and
/// the database does not change) or, when the flip turned K into another valid K, accepted for that
/// other K: then the device's check of the signed acknowledgement fails. Nothing else can happen.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn bit_flipped_registrations_are_refused_or_detected() {
    let h = Harness::new().await;
    h.add_account("TEST-0001", "1990-01-01", 6).await;
    let mine = k(1);
    let body = register_body("TEST-0001", PASSWORD, &mine).into_bytes();

    let (mut refused, mut detected) = (0, 0);
    for i in 0..body.len() {
        for bit in 0..8 {
            let mut flipped = body.clone();
            flipped[i] ^= 1 << bit;
            h.state.limiter.clear();
            let before = h.count("SELECT count(*) FROM registrations").await;
            let a = send(
                &h.identified,
                post("/v1/registration", flipped.clone()),
                peer(1),
            )
            .await;
            if a.status.is_client_error() {
                refused += 1;
                assert_eq!(
                    h.count("SELECT count(*) FROM registrations").await,
                    before,
                    "byte {i} bit {bit}: refused but stored"
                );
            } else {
                assert_eq!(a.status, StatusCode::OK, "byte {i} bit {bit}");
                let ack: RegisterResponse = a.json();
                assert!(
                    verify_registration_ack(&ack, &h.edevlet_public, &mine, &wide_of(&mine))
                        .is_err(),
                    "byte {i} bit {bit}: accepted and the device would not notice"
                );
                detected += 1;
            }
        }
    }
    assert_eq!(refused + detected, body.len() * 8);
    assert!(refused > 0);
    // No flipped request registered the original pair of keys. (A flip inside the wide K can register the
    // original K with another wide K: the device's check of the acknowledgements catches it, counted above.)
    let original: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM registrations \
         WHERE registration_key = $1 AND registration_key_wide = $2",
    )
    .bind(mine.digest().to_bytes().to_vec())
    .bind(wide_of(&mine).digest().to_bytes().to_vec())
    .fetch_one(&h.db.pool)
    .await
    .unwrap();
    assert_eq!(original, 0);
    h.cleanup().await;
}
