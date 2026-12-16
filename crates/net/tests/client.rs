// SPDX-License-Identifier: MIT OR Apache-2.0

//! The service-to-service client (docs/decisions.md, "Faz 5", "Faz 6"): reads over loopback HTTP, refuses
//! plain HTTP to any other address before connecting, enforces the body limit, and over TLS trusts only
//! the configured trust anchor. `POST` sends only a fixed, minimal set of headers.

use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use axum::http::HeaderMap;
use axum::routing::{get, post};
use hyper::StatusCode;
use zk_pqc_voting_net::client::{Client, Endpoint, client_config};
use zk_pqc_voting_net::{Error, Resumption, ServeOptions, bind, serve, server_config};

const TIMEOUT: Duration = Duration::from_secs(5);

/// `/small` answers 100 bytes, `/large` 10 000; `/echo` answers a POST with the names of the request's
/// headers and its body; anything else is 404.
fn router() -> Router {
    Router::new()
        .route("/small", get(|| async { "s".repeat(100) }))
        .route("/large", get(|| async { "L".repeat(10_000) }))
        .route(
            "/echo",
            post(|headers: HeaderMap, body: String| async move {
                let mut names: Vec<&str> = headers.keys().map(|k| k.as_str()).collect();
                names.sort_unstable();
                (
                    [("content-type", "text/x-echo")],
                    format!("{}|{body}", names.join(",")),
                )
            }),
        )
}

/// Serves [`router`] on 127.0.0.1 until the returned sender is dropped.
async fn start(options: ServeOptions) -> (SocketAddr, tokio::sync::oneshot::Sender<()>) {
    let listener = bind("127.0.0.1:0".parse().unwrap(), &options)
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(serve(listener, router(), options, async {
        let _ = stopped.await;
    }));
    (addr, stop)
}

#[tokio::test]
async fn plain_http_on_loopback_with_a_body_limit() {
    let (addr, _stop) = start(ServeOptions {
        tls: None,
        keep_alive: false,
    })
    .await;
    let endpoint = Endpoint::parse(&format!("http://127.0.0.1:{}", addr.port())).unwrap();
    let client = Client::new(endpoint, None, TIMEOUT, 1_000).unwrap();

    let (status, body) = client.get("/small").await.unwrap();
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.len(), 100);

    let (status, _) = client.get("/missing").await.unwrap();
    assert_eq!(status, StatusCode::NOT_FOUND);

    assert!(matches!(
        client.get("/large").await,
        Err(Error::BodyTooLarge(1_000))
    ));
    assert!(client.get("no-slash").await.is_err());
}

#[tokio::test]
async fn post_sends_only_the_minimal_headers() {
    let (addr, _stop) = start(ServeOptions {
        tls: None,
        keep_alive: false,
    })
    .await;
    let endpoint = Endpoint::parse(&format!("http://127.0.0.1:{}", addr.port())).unwrap();
    let client = Client::new(endpoint, None, TIMEOUT, 1_000).unwrap();

    let reply = client
        .post("/echo", "message/ohttp-req", "payload".into())
        .await
        .unwrap();
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.content_type.as_deref(), Some("text/x-echo"));
    // Host, Connection, Content-Type and Content-Length: no User-Agent, Forwarded or anything else that
    // could identify where a forwarded request came from.
    assert_eq!(
        reply.body,
        "connection,content-length,content-type,host|payload"
    );
    assert!(client.post("relative", "x/y", "".into()).await.is_err());

    // A client standing in for a web application (devtool) adds its fixed Origin, and nothing else.
    let browser = client.clone().with_origin("http://127.0.0.1:3000").unwrap();
    let reply = browser
        .post("/echo", "application/json", "{}".into())
        .await
        .unwrap();
    assert_eq!(
        reply.body,
        "connection,content-length,content-type,host,origin|{}"
    );
    assert!(client.clone().with_origin("bad\norigin").is_err());
    // Only the administration's panel marks its requests as made by the page itself.
    let reply = client
        .in_background()
        .post("/echo", "application/json", "x".into())
        .await
        .unwrap();
    let text = String::from_utf8(reply.body.to_vec()).unwrap();
    assert!(text.contains("x-zkv-background"), "{text}");
}

#[tokio::test]
async fn plain_http_to_another_address_is_refused_before_connecting() {
    // 192.0.2.1 (TEST-NET-1) is never routed; the refusal comes from the address check, at once.
    let endpoint = Endpoint::parse("http://192.0.2.1:8084").unwrap();
    let client = Client::new(endpoint, None, TIMEOUT, 1_000).unwrap();
    let started = std::time::Instant::now();
    assert!(matches!(
        client.get("/small").await,
        Err(Error::PlaintextNonLoopback(_))
    ));
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn tls_trusts_only_the_configured_anchor() {
    let key = rcgen::KeyPair::generate().unwrap();
    let cert = rcgen::CertificateParams::new(vec!["localhost".to_owned()])
        .unwrap()
        .self_signed(&key)
        .unwrap();
    let tls = server_config(
        cert.pem().as_bytes(),
        key.serialize_pem().as_bytes(),
        Resumption::Disabled,
    )
    .unwrap();
    let (addr, _stop) = start(ServeOptions {
        tls: Some(tls),
        keep_alive: false,
    })
    .await;
    let endpoint = Endpoint::parse(&format!("https://localhost:{}", addr.port())).unwrap();

    let trusted = client_config(cert.pem().as_bytes()).unwrap();
    let client = Client::new(endpoint.clone(), Some(trusted), TIMEOUT, 1_000).unwrap();
    let (status, body) = client.get("/small").await.unwrap();
    assert_eq!((status, body.len()), (StatusCode::OK, 100));

    // Another certificate as the anchor: the handshake fails.
    let other_key = rcgen::KeyPair::generate().unwrap();
    let other = rcgen::CertificateParams::new(vec!["localhost".to_owned()])
        .unwrap()
        .self_signed(&other_key)
        .unwrap();
    let untrusted = client_config(other.pem().as_bytes()).unwrap();
    let client = Client::new(endpoint, Some(untrusted), TIMEOUT, 1_000).unwrap();
    assert!(matches!(client.get("/small").await, Err(Error::Http(_))));
}
