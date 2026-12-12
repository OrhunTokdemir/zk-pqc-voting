// SPDX-License-Identifier: MIT OR Apache-2.0

//! TLS acceptance tests (docs/decisions.md, phase 4): the handshake uses X25519MLKEM768, TLS 1.2 is
//! refused, and a listener with resumption disabled never resumes a session.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::extract::ConnectInfo;
use axum::routing::get;
use rustls::client::{ClientSessionMemoryCache, Resumption as ClientResumption};
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, HandshakeKind, NamedGroup, RootCertStore};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use zk_pqc_voting_net::{Resumption, ServeOptions, bind, serve, server_config};

struct TestServer {
    addr: SocketAddr,
    cert: CertificateDer<'static>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

/// A TLS server on 127.0.0.1 with a fresh self-signed certificate for "localhost". `/` answers "ok";
/// `/peer` answers whether the peer address reached the handler.
async fn start(resumption: Resumption) -> TestServer {
    let key = rcgen::KeyPair::generate().unwrap();
    let params = rcgen::CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
    let cert = params.self_signed(&key).unwrap();
    let tls = server_config(
        cert.pem().as_bytes(),
        key.serialize_pem().as_bytes(),
        resumption,
    )
    .unwrap();

    let router = Router::new().route("/", get(|| async { "ok" })).route(
        "/peer",
        get(|ConnectInfo(peer): ConnectInfo<SocketAddr>| async move {
            if peer.ip().is_loopback() {
                "loopback"
            } else {
                "other"
            }
        }),
    );
    let options = ServeOptions {
        tls: Some(tls),
        keep_alive: false,
    };
    let listener = bind("127.0.0.1:0".parse().unwrap(), &options)
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(serve(listener, router, options, async {
        let _ = stopped.await;
    }));
    TestServer {
        addr,
        cert: cert.der().clone(),
        stop: Some(stop),
    }
}

fn client(
    cert: &CertificateDer<'static>,
    versions: &[&'static rustls::SupportedProtocolVersion],
) -> ClientConfig {
    let mut roots = RootCertStore::empty();
    roots.add(cert.clone()).unwrap();
    // The library's default aws-lc-rs provider: it offers X25519MLKEM768 first, like a current browser.
    ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_protocol_versions(versions)
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth()
}

/// One HTTPS GET; returns the response text and the client connection state after the exchange.
async fn get_over_tls(
    server: &TestServer,
    config: Arc<ClientConfig>,
    path: &str,
) -> std::io::Result<(String, Option<NamedGroup>, Option<HandshakeKind>)> {
    let tcp = TcpStream::connect(server.addr).await?;
    let mut tls = TlsConnector::from(config)
        .connect(ServerName::try_from("localhost").unwrap(), tcp)
        .await?;
    tls.write_all(
        format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").as_bytes(),
    )
    .await?;
    let mut response = String::new();
    tls.read_to_string(&mut response).await?;
    let (_, conn) = tls.get_ref();
    let group = conn.negotiated_key_exchange_group().map(|g| g.name());
    Ok((response, group, conn.handshake_kind()))
}

#[tokio::test]
async fn handshake_uses_x25519mlkem768() {
    let server = start(Resumption::Enabled).await;
    let config = Arc::new(client(&server.cert, &[&rustls::version::TLS13]));
    let (response, group, _) = get_over_tls(&server, config, "/").await.unwrap();
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.ends_with("ok"));
    assert_eq!(group, Some(NamedGroup::X25519MLKEM768));
}

#[tokio::test]
async fn tls12_is_refused() {
    let server = start(Resumption::Enabled).await;
    let config = Arc::new(client(&server.cert, &[&rustls::version::TLS12]));
    assert!(get_over_tls(&server, config, "/").await.is_err());
}

#[tokio::test]
async fn peer_address_reaches_handlers() {
    let server = start(Resumption::Enabled).await;
    let config = Arc::new(client(&server.cert, &[&rustls::version::TLS13]));
    let (response, _, _) = get_over_tls(&server, config, "/peer").await.unwrap();
    assert!(response.ends_with("loopback"), "{response}");
}

/// Two connections from one client that keeps a session cache: resumed only when the listener allows it.
async fn second_handshake_kind(resumption: Resumption) -> HandshakeKind {
    let server = start(resumption).await;
    let mut config = client(&server.cert, &[&rustls::version::TLS13]);
    config.resumption = ClientResumption::store(Arc::new(ClientSessionMemoryCache::new(8)));
    let config = Arc::new(config);
    let (_, _, first) = get_over_tls(&server, config.clone(), "/").await.unwrap();
    assert_eq!(first, Some(HandshakeKind::Full));
    let (_, _, second) = get_over_tls(&server, config, "/").await.unwrap();
    second.unwrap()
}

#[tokio::test]
async fn resumption_can_be_turned_off() {
    assert_eq!(
        second_handshake_kind(Resumption::Enabled).await,
        HandshakeKind::Resumed
    );
    assert_eq!(
        second_handshake_kind(Resumption::Disabled).await,
        HandshakeKind::Full
    );
}

#[tokio::test]
async fn plain_listener_refused_off_loopback() {
    let options = ServeOptions {
        tls: None,
        keep_alive: true,
    };
    let err = bind("0.0.0.0:0".parse().unwrap(), &options)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        zk_pqc_voting_net::Error::PlaintextNonLoopback(_)
    ));
}
