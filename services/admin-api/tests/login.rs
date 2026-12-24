// SPDX-License-Identifier: MIT OR Apache-2.0

//! Login and sessions: a question is answered once, a link opens one session within two minutes, a session
//! ends by time, by standing idle and by logging out, and nothing else of the API answers without one.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{Harness, IDLE, START, TTL, key, login_body};
use zk_pqc_voting_admin_api::auth::{CHALLENGE_SECS, LINK_SECS};
use zkv_api::admin::{AdminLoginResponse, BACKGROUND_HEADER, EmptyRequest, SessionInfo};

const SESSION: &str = "/v1/admin/session";

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_link_opens_one_session() {
    let h = Harness::new().await;
    let a = h.login(&h.admin).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    let login: AdminLoginResponse = a.json();
    assert_eq!(login.expires_in, LINK_SECS);

    let first = h.open(&login.token).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text());
    let info: SessionInfo = first.json();
    assert_eq!((info.expires_at, info.idle_seconds), (START + TTL, IDLE));
    let cookie = first.set_cookie().to_owned();
    for part in [
        "Path=/v1/admin",
        "HttpOnly",
        "Secure",
        "SameSite=Strict",
        "Max-Age=28800",
    ] {
        assert!(cookie.contains(part), "{part} is missing");
    }
    // The cookie is not the link's token, and the answer's body does not hold it.
    assert!(!cookie.contains(&login.token));
    assert!(!first.text().contains(&first.cookie()["zkv_admin=".len()..]));
    let same: SessionInfo = h.get(SESSION, Some(&first.cookie())).await.json();
    assert_eq!(same, info);

    // The link was used up.
    let second = h.open(&login.token).await;
    assert_eq!(
        (second.status, second.code().as_str()),
        (StatusCode::UNAUTHORIZED, "unauthorized")
    );
    assert!(second.headers.get("set-cookie").is_none());

    // The database holds neither token.
    let stored: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT token_hash FROM admin_sessions UNION ALL SELECT token_hash FROM admin_login_links",
    )
    .fetch_all(&h.db.pool)
    .await
    .unwrap();
    assert_eq!(stored.len(), 1);
    let session = hex::decode(&first.cookie()["zkv_admin=".len()..]).unwrap();
    assert_ne!(stored[0], session);

    let actions: Vec<String> = h.audit().await.into_iter().map(|a| a.0).collect();
    assert_eq!(actions, ["login_link", "login"]);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn links_and_questions_run_out() {
    let h = Harness::new().await;
    // The link.
    let login: AdminLoginResponse = h.login(&h.admin).await.json();
    h.set_time(START + LINK_SECS);
    assert_eq!(h.open(&login.token).await.status, StatusCode::UNAUTHORIZED);
    h.set_time(START);
    assert_eq!(
        h.open(&login.token).await.status,
        StatusCode::UNAUTHORIZED,
        "an expired link is gone, not only refused"
    );

    // The question: once, in time, and only with the administration's key.
    let challenge = h.challenge().await;
    let body = login_body(&h.admin, &challenge);
    h.set_time(START + CHALLENGE_SECS);
    assert_eq!(
        h.post("/v1/admin/login", None, &body).await.status,
        StatusCode::UNAUTHORIZED
    );
    h.set_time(START);
    let challenge = h.challenge().await;
    let body = login_body(&h.admin, &challenge);
    assert_eq!(
        h.post("/v1/admin/login", None, &body).await.status,
        StatusCode::OK
    );
    assert_eq!(
        h.post("/v1/admin/login", None, &body).await.status,
        StatusCode::UNAUTHORIZED,
        "answered twice"
    );
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn only_the_administrations_signature_logs_in() {
    let h = Harness::new().await;
    // A valid signature of another key.
    assert_eq!(h.login(&key(9)).await.status, StatusCode::UNAUTHORIZED);
    // Another key's signature under the administration's name.
    let challenge = h.challenge().await;
    let mut body = login_body(&key(9), &challenge);
    body.public_key = h.admin.public_key().clone();
    assert_eq!(
        h.post("/v1/admin/login", None, &body).await.status,
        StatusCode::UNAUTHORIZED
    );
    // A wrong answer uses the question up.
    let right = login_body(&h.admin, &challenge);
    assert_eq!(
        h.post("/v1/admin/login", None, &right).await.status,
        StatusCode::UNAUTHORIZED
    );
    // A question this server never asked.
    let foreign = login_body(&h.admin, &"00".repeat(32));
    assert_eq!(
        h.post("/v1/admin/login", None, &foreign).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert!(h.audit().await.is_empty());
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_session_ends_by_time_and_idle() {
    let h = Harness::new().await;
    // Used all the time, it still ends after its longest time.
    let cookie = h.session().await;
    let mut now = START;
    while now + IDLE - 1 < START + TTL {
        now += IDLE - 1;
        h.set_time(now);
        assert_eq!(h.get(SESSION, Some(&cookie)).await.status, StatusCode::OK);
    }
    h.set_time(START + TTL);
    assert_eq!(
        h.get(SESSION, Some(&cookie)).await.status,
        StatusCode::UNAUTHORIZED
    );

    // Unused, it ends earlier. A screen that refreshes itself does not count as use.
    h.set_time(START);
    let cookie = h.session().await;
    h.set_time(START + IDLE - 1);
    let refresh = Request::get("/v1/admin/elections")
        .header("cookie", &cookie)
        .header(BACKGROUND_HEADER, "1")
        .body(Body::empty())
        .unwrap();
    assert_eq!(h.send(refresh).await.status, StatusCode::OK);
    h.set_time(START + IDLE);
    assert_eq!(
        h.get("/v1/admin/elections", Some(&cookie)).await.status,
        StatusCode::UNAUTHORIZED
    );
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn logging_out_ends_the_session_at_once() {
    let h = Harness::new().await;
    let (one, other) = (h.session().await, h.session().await);
    let a = h
        .post("/v1/admin/logout", Some(&one), &EmptyRequest::default())
        .await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    assert!(a.set_cookie().starts_with("zkv_admin=;") && a.set_cookie().contains("Max-Age=0"));
    assert_eq!(
        h.get(SESSION, Some(&one)).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(h.get(SESSION, Some(&other)).await.status, StatusCode::OK);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn nothing_else_answers_without_a_session() {
    let h = Harness::new().await;
    let id = "05".repeat(28);
    let gets = [
        "session".to_owned(),
        "drafts".into(),
        format!("drafts/{id}"),
        "elections".into(),
        format!("elections/{id}"),
        format!("elections/{id}/progress"),
        format!("elections/{id}/report"),
        format!("elections/{id}/tally"),
        format!("elections/{id}/result-files"),
        format!("elections/{id}/result-files/election.json"),
        "jobs/failed".into(),
        "wallets".into(),
        "keys".into(),
        "audit".into(),
    ];
    let posts = [
        "logout".to_owned(),
        "drafts".into(),
        format!("drafts/{id}/discard"),
        "jobs/1/requeue".into(),
        format!("elections/{id}/allow-spending"),
    ];
    let wrong = format!("zkv_admin={}", "ab".repeat(32));
    for cookie in [None, Some(wrong.as_str())] {
        for path in &gets {
            let a = h.get(&format!("/v1/admin/{path}"), cookie).await;
            assert_eq!(a.status, StatusCode::UNAUTHORIZED, "GET {path}");
        }
        for path in &posts {
            let a = h
                .post(
                    &format!("/v1/admin/{path}"),
                    cookie,
                    &EmptyRequest::default(),
                )
                .await;
            assert_eq!(a.status, StatusCode::UNAUTHORIZED, "POST {path}");
        }
    }

    // With a session, a POST another site started is still refused (its Origin gives it away).
    let cookie = h.session().await;
    for origin in [None, Some("http://evil.example")] {
        let mut request = Request::post("/v1/admin/logout")
            .header("content-type", "application/json")
            .header("cookie", &cookie);
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        let a = h.send(request.body("{\"v\":1}".into()).unwrap()).await;
        assert_eq!(a.status, StatusCode::FORBIDDEN);
    }
    assert_eq!(h.get(SESSION, Some(&cookie)).await.status, StatusCode::OK);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn login_requests_are_limited() {
    let h = Harness::new().await;
    let mut refused = None;
    for n in 0..100 {
        let a = h
            .post("/v1/admin/challenge", None, &EmptyRequest::default())
            .await;
        if a.status == StatusCode::TOO_MANY_REQUESTS {
            refused = Some(n);
            break;
        }
    }
    assert_eq!(
        refused,
        Some(zk_pqc_voting_admin_api::LOGIN_RATE.0 as usize)
    );
    h.cleanup().await;
}
