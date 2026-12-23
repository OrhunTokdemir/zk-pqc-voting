// SPDX-License-Identifier: MIT OR Apache-2.0

//! HTTP serving shared by the services (docs/decisions.md, phase 4, "TLS").
//!
//! - TLS is rustls with the aws-lc-rs provider, **TLS 1.3 only**, and the key exchange prefers the hybrid
//!   post-quantum group X25519MLKEM768 (falling back to plain X25519 for clients without it). Recorded
//!   traffic therefore cannot be decrypted later by a quantum computer ("harvest now, decrypt later").
//!   Certificates stay classical (an allowed exception, CLAUDE.md §4); every protocol message the
//!   services return is ML-DSA signed anyway.
//! - TLS is optional on a loopback address (local development uses plain HTTP) and **required** on any
//!   other address: [`check_plaintext_allowed`] refuses to start a plain listener there.
//! - [`serve`] is our own accept loop over hyper. It inserts the peer address as axum's
//!   [`ConnectInfo`] (used only for in-memory rate limits, never stored or logged), bounds how many
//!   connections are served at once and how long each step of one may take ([`limits`]), and can turn
//!   keep-alive off so that two requests never share a connection.
//! - [`http`] holds what the services' handlers share (request gate, error answer, rate limit, strict
//!   body parsing); [`client`] is a small GET client for service-to-service reads, under the same rules.
//! - [`metrics`]: the loopback-only `/metrics` listener and the HTTP request metrics.

pub mod client;
pub mod http;
pub mod limits;
pub mod metrics;
pub mod settings;

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::ConnectInfo;
use hyper::body::Incoming;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use rustls::crypto::CryptoProvider;
use rustls::crypto::aws_lc_rs::{self as provider, kx_group};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::{NoServerSessionStorage, ServerConfig};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio_rustls::TlsAcceptor;
use tower::ServiceExt as _;

use crate::limits::{Limits, TimedBody};

/// How long a client may take for the TLS handshake, and separately for sending the request header.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
pub const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(10);
/// Pause after a failed `accept`. When the process has no file descriptor left, every call fails at once;
/// without a pause the loop would use a whole CPU core until one comes free.
const ACCEPT_PAUSE: Duration = Duration::from_millis(50);

/// Errors of this crate. Messages never contain key material.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("refusing plain HTTP with non-loopback address {0}: use TLS")]
    PlaintextNonLoopback(SocketAddr),
    #[error("TLS certificate: {0}")]
    Certificate(String),
    #[error("TLS private key: {0}")]
    PrivateKey(String),
    #[error("TLS configuration: {0}")]
    Tls(#[from] rustls::Error),
    #[error("network: {0}")]
    Io(#[from] std::io::Error),
    #[error("endpoint: {0}")]
    Url(String),
    #[error("HTTP: {0}")]
    Http(String),
    #[error("response body larger than {0} bytes")]
    BodyTooLarge(usize),
}

/// Whether TLS session resumption is offered. A listener for anonymous requests turns it off: a
/// resumption ticket would let the server link two connections of the same client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resumption {
    Enabled,
    Disabled,
}

/// The crypto provider of every TLS endpoint: aws-lc-rs with the key exchange groups limited to
/// X25519MLKEM768 (preferred) and X25519.
pub fn crypto_provider() -> CryptoProvider {
    CryptoProvider {
        kx_groups: vec![kx_group::X25519MLKEM768, kx_group::X25519],
        ..provider::default_provider()
    }
}

/// Server TLS configuration from a PEM certificate chain and a PEM private key (the key file is a
/// secret: the caller reads it with the 0600 check of `zkv_config::read_secret_file`).
pub fn server_config(
    cert_chain_pem: &[u8],
    key_pem: &[u8],
    resumption: Resumption,
) -> Result<Arc<ServerConfig>, Error> {
    let certs = CertificateDer::pem_slice_iter(cert_chain_pem)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| Error::Certificate(e.to_string()))?;
    if certs.is_empty() {
        return Err(Error::Certificate("no certificate in the PEM data".into()));
    }
    // The error text of a key parse failure names the problem, not the key.
    let key = PrivateKeyDer::from_pem_slice(key_pem)
        .map_err(|_| Error::PrivateKey("not a PEM private key (PKCS#8, SEC1 or PKCS#1)".into()))?;

    let mut config = ServerConfig::builder_with_provider(Arc::new(crypto_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(certs, key)?;
    // Only HTTP/1.1 is served.
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    if resumption == Resumption::Disabled {
        // No stateful session cache and no TLS 1.3 tickets: every connection is a full handshake.
        config.session_storage = Arc::new(NoServerSessionStorage {});
        config.send_tls13_tickets = 0;
    }
    Ok(Arc::new(config))
}

/// Plain HTTP is allowed only on a loopback address.
pub fn check_plaintext_allowed(addr: SocketAddr, tls: bool) -> Result<(), Error> {
    if tls || addr.ip().is_loopback() {
        Ok(())
    } else {
        Err(Error::PlaintextNonLoopback(addr))
    }
}

/// How one listener serves its connections.
#[derive(Clone)]
pub struct ServeOptions {
    /// `None`: plain HTTP (only allowed on loopback, see [`bind`]).
    pub tls: Option<Arc<ServerConfig>>,
    /// HTTP keep-alive. Off for anonymous listeners, so each request gets its own connection.
    pub keep_alive: bool,
}

/// Binds a listener, enforcing the loopback rule first.
pub async fn bind(addr: SocketAddr, options: &ServeOptions) -> Result<TcpListener, Error> {
    check_plaintext_allowed(addr, options.tls.is_some())?;
    Ok(TcpListener::bind(addr).await?)
}

/// Serves `router` on `listener` until `shutdown` completes, within the default [`Limits`]. Connections still
/// open at shutdown finish on their own tasks. Failed handshakes and broken connections are dropped silently:
/// nothing about a client (address, timing) is logged here.
pub async fn serve(
    listener: TcpListener,
    router: Router,
    options: ServeOptions,
    shutdown: impl Future<Output = ()>,
) -> Result<(), Error> {
    serve_within(Limits::default(), listener, router, options, shutdown).await
}

/// [`serve`] with other limits (tests).
pub async fn serve_within(
    limits: Limits,
    listener: TcpListener,
    router: Router,
    options: ServeOptions,
    shutdown: impl Future<Output = ()>,
) -> Result<(), Error> {
    let acceptor = options.tls.map(TlsAcceptor::from);
    let keep_alive = options.keep_alive;
    let slots = Arc::new(Semaphore::new(limits.connections));
    tokio::pin!(shutdown);
    loop {
        // A free slot first, then the next connection: while all slots are taken, new connections wait in the
        // system's queue and cost this process nothing.
        let next = async {
            let slot = slots.clone().acquire_owned().await;
            (slot, listener.accept().await)
        };
        let (slot, (tcp, peer)) = tokio::select! {
            (slot, accepted) = next => match accepted {
                Ok(pair) => (slot, pair),
                // One client's error (it reset the connection) or no file descriptor left: neither stops
                // the server.
                Err(_) => {
                    tokio::time::sleep(ACCEPT_PAUSE).await;
                    continue;
                }
            },
            () = &mut shutdown => return Ok(()),
        };
        let router = router.clone();
        let acceptor = acceptor.clone();
        tokio::spawn(async move {
            // Held until this connection ends, however it ends.
            let _slot = slot;
            match acceptor {
                Some(acceptor) => {
                    if let Ok(Ok(tls)) =
                        tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(tcp)).await
                    {
                        connection(tls, peer, router, keep_alive, limits).await;
                    }
                }
                None => connection(tcp, peer, router, keep_alive, limits).await,
            }
        });
    }
}

/// Serves the requests of one connection until it ends or its time is over.
async fn connection(
    io: impl AsyncRead + AsyncWrite + Unpin,
    peer: SocketAddr,
    router: Router,
    keep_alive: bool,
    limits: Limits,
) {
    // Each request carries the peer address for the rate limiters, as axum's ConnectInfo.
    let service = TowerToHyperService::new(router.map_request(
        move |req: axum::http::Request<Incoming>| {
            let mut req = req.map(|body| TimedBody::new(body, limits.body_read));
            req.extensions_mut().insert(ConnectInfo(peer));
            req
        },
    ));
    let mut http = hyper::server::conn::http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(HEADER_READ_TIMEOUT)
        .keep_alive(keep_alive);
    let mut conn = std::pin::pin!(http.serve_connection(TokioIo::new(io), service));
    if tokio::time::timeout(limits.lifetime, conn.as_mut())
        .await
        .is_err()
    {
        // Time is over: finish the request that runs, read no further one, then cut.
        conn.as_mut().graceful_shutdown();
        let _ = tokio::time::timeout(limits.last_request, conn).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_http_only_on_loopback() {
        let v4: SocketAddr = "127.0.0.1:8081".parse().unwrap();
        let v6: SocketAddr = "[::1]:8081".parse().unwrap();
        let any: SocketAddr = "0.0.0.0:8081".parse().unwrap();
        let lan: SocketAddr = "192.168.1.10:8081".parse().unwrap();
        assert!(check_plaintext_allowed(v4, false).is_ok());
        assert!(check_plaintext_allowed(v6, false).is_ok());
        assert!(matches!(
            check_plaintext_allowed(any, false),
            Err(Error::PlaintextNonLoopback(_))
        ));
        assert!(check_plaintext_allowed(lan, false).is_err());
        // With TLS any address is fine.
        assert!(check_plaintext_allowed(any, true).is_ok());
    }

    #[test]
    fn post_quantum_group_is_preferred() {
        let p = crypto_provider();
        assert_eq!(
            p.kx_groups[0].name(),
            rustls::NamedGroup::X25519MLKEM768,
            "first offered/selected group"
        );
        assert_eq!(p.kx_groups.len(), 2);
    }

    #[test]
    fn garbage_pem_is_refused_without_echoing_it() {
        let err = server_config(b"not pem", b"SECRET-KEY-BYTES", Resumption::Enabled).unwrap_err();
        assert!(!err.to_string().contains("SECRET"));
    }
}
