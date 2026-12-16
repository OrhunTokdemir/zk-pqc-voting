// SPDX-License-Identifier: MIT OR Apache-2.0

//! A small HTTP/1.1 client for service-to-service calls: `GET` for reads (the voting server fetching
//! e-Devlet's eligibility tree, docs/decisions.md "Faz 5") and `POST` for forwarding (the OHTTP relay to
//! the gateway, the gateway to e-Devlet and the voting server, "Faz 6"). Same rules as the server side of
//! this crate:
//!
//! - **Plain HTTP only to loopback.** An `http://` endpoint whose host resolves to any non-loopback
//!   address is refused before a connection is made.
//! - **TLS 1.3 only**, key exchange X25519MLKEM768 first ([`crate::crypto_provider`]). The server is
//!   authenticated against a configured trust anchor (a PEM certificate file), not the system's root
//!   store: the services talk to a few known peers. Whatever the transport, the content read here is
//!   ML-DSA signed and the caller checks that signature.
//! - Bounded: the whole request has a time limit and the body a size limit. One request per
//!   connection (`Connection: close`).
//! - Nothing about the request or the peer is logged.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use http_body_util::{BodyExt as _, Full, Limited};
use hyper::body::Bytes;
use hyper::header::HeaderValue;
use hyper::{Method, Request, StatusCode, header};
use hyper_util::rt::TokioIo;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use crate::Error;

/// `http` or `https`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Http,
    Https,
}

/// Where a peer service listens: `scheme://host[:port]`, nothing else (no path, query or user info).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub scheme: Scheme,
    /// Host name or IP address; IPv6 without the brackets.
    pub host: String,
    pub port: u16,
}

impl Endpoint {
    /// Parses `http://host[:port]` or `https://host[:port]` (one trailing `/` allowed).
    pub fn parse(text: &str) -> Result<Self, Error> {
        let bad = |why: &str| Error::Url(format!("{why} (expected scheme://host[:port])"));
        let (scheme, rest) = if let Some(rest) = text.strip_prefix("http://") {
            (Scheme::Http, rest)
        } else if let Some(rest) = text.strip_prefix("https://") {
            (Scheme::Https, rest)
        } else {
            return Err(bad("the scheme must be http or https"));
        };
        let rest = rest.strip_suffix('/').unwrap_or(rest);
        if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ']) {
            return Err(bad("only a host and a port may follow the scheme"));
        }
        // Split off the port; an IPv6 address is written in brackets.
        let (host, port) = if let Some(v6) = rest.strip_prefix('[') {
            let (host, after) = v6.split_once(']').ok_or_else(|| bad("unclosed '['"))?;
            match after {
                "" => (host, None),
                p => (
                    host,
                    Some(p.strip_prefix(':').ok_or_else(|| bad("text after ']'"))?),
                ),
            }
        } else {
            match rest.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (rest, None),
            }
        };
        if host.is_empty() {
            return Err(bad("empty host"));
        }
        let port = match port {
            None => match scheme {
                Scheme::Http => 80,
                Scheme::Https => 443,
            },
            Some(p) => p
                .parse::<u16>()
                .ok()
                .filter(|p| *p != 0)
                .ok_or_else(|| bad("invalid port"))?,
        };
        Ok(Self {
            scheme,
            host: host.to_owned(),
            port,
        })
    }

    /// The `Host` header value.
    pub fn authority(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

/// Client TLS configuration trusting only the certificates in `trust_anchor_pem` (TLS 1.3, the
/// post-quantum key exchange first, HTTP/1.1).
pub fn client_config(trust_anchor_pem: &[u8]) -> Result<Arc<ClientConfig>, Error> {
    let mut roots = RootCertStore::empty();
    for cert in CertificateDer::pem_slice_iter(trust_anchor_pem) {
        let cert = cert.map_err(|e| Error::Certificate(e.to_string()))?;
        roots
            .add(cert)
            .map_err(|e| Error::Certificate(e.to_string()))?;
    }
    if roots.is_empty() {
        return Err(Error::Certificate("no certificate in the PEM data".into()));
    }
    let mut config = ClientConfig::builder_with_provider(Arc::new(crate::crypto_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

/// The answer to a `POST`.
#[derive(Clone, Debug)]
pub struct Reply {
    pub status: StatusCode,
    /// The `Content-Type` header, if present and valid text.
    pub content_type: Option<String>,
    /// The first cookie the answer sets, as `name=value`. Only the administration's tool reads it.
    pub set_cookie: Option<String>,
    pub body: Bytes,
}

/// A client for one peer.
#[derive(Clone)]
pub struct Client {
    endpoint: Endpoint,
    tls: Option<Arc<ClientConfig>>,
    timeout: Duration,
    max_body: usize,
    /// A fixed `Origin` sent with every request ([`Client::with_origin`]); `None` for every service.
    origin: Option<HeaderValue>,
    /// A fixed `Cookie` ([`Client::with_cookie`]); `None` for every service.
    cookie: Option<HeaderValue>,
    /// Whether requests say that nobody asked for them just now ([`Client::in_background`]).
    background: bool,
}

impl Client {
    /// `tls` is required for an `https` endpoint and refused for an `http` one.
    pub fn new(
        endpoint: Endpoint,
        tls: Option<Arc<ClientConfig>>,
        timeout: Duration,
        max_body: usize,
    ) -> Result<Self, Error> {
        match (endpoint.scheme, &tls) {
            (Scheme::Http, None) | (Scheme::Https, Some(_)) => Ok(Self {
                endpoint,
                tls,
                timeout,
                max_body,
                origin: None,
                cookie: None,
                background: false,
            }),
            (Scheme::Http, Some(_)) => Err(Error::Url("a TLS trust anchor needs https".into())),
            (Scheme::Https, None) => Err(Error::Url("https needs a TLS trust anchor".into())),
        }
    }

    /// The same client, marking every request as one a screen made by itself
    /// ([`zkv_api::admin::BACKGROUND_HEADER`]): such a request does not keep the administration's session
    /// alive. Only the administration's panel uses it.
    pub fn in_background(mut self) -> Self {
        self.background = true;
        self
    }

    /// Where this client's peer listens.
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// The same client, sending `Origin: origin` with every request, as a browser on that site does.
    /// Only for a client that stands in for the voter's or the administration's web application (devtool,
    /// against e-Devlet's identified listener, which accepts a `POST` only from an allowed origin). The
    /// services never use it: a forwarded request must carry nothing of its sender.
    pub fn with_origin(mut self, origin: &str) -> Result<Self, Error> {
        let value =
            HeaderValue::from_str(origin).map_err(|_| Error::Url("invalid origin".into()))?;
        self.origin = Some(value);
        Ok(self)
    }

    /// The same client, sending `Cookie: cookie` with every request: the administration's tool in its
    /// session with the admin API. The services never use it.
    pub fn with_cookie(mut self, cookie: &str) -> Result<Self, Error> {
        let mut value =
            HeaderValue::from_str(cookie).map_err(|_| Error::Url("invalid cookie".into()))?;
        value.set_sensitive(true);
        self.cookie = Some(value);
        Ok(self)
    }

    /// `GET path` (which must start with `/`): the status and the body, within the time and size limits.
    pub async fn get(&self, path: &str) -> Result<(StatusCode, Bytes), Error> {
        let reply = self
            .send(Method::GET, path, "application/json", None)
            .await?;
        Ok((reply.status, reply.body))
    }

    /// `POST path` with `body` of type `content_type`, within the time and size limits. Only the
    /// `Host`, `Connection`, `Content-Type` and `Content-Length` headers are sent: nothing that could
    /// identify the original sender of a forwarded request (plus the fixed `Origin` and `Cookie` of a
    /// client made with [`Client::with_origin`] and [`Client::with_cookie`], which no service uses).
    pub async fn post(&self, path: &str, content_type: &str, body: Bytes) -> Result<Reply, Error> {
        self.send(Method::POST, path, content_type, Some(body))
            .await
    }

    /// One exchange: for a `GET`, `media` is the `Accept` value; for a `POST`, the body's type.
    async fn send(
        &self,
        method: Method,
        path: &str,
        media: &str,
        body: Option<Bytes>,
    ) -> Result<Reply, Error> {
        if !path.starts_with('/') {
            return Err(Error::Url("the path must start with '/'".into()));
        }
        tokio::time::timeout(self.timeout, self.send_inner(method, path, media, body))
            .await
            .map_err(|_| Error::Http("timed out".into()))?
    }

    async fn send_inner(
        &self,
        method: Method,
        path: &str,
        media: &str,
        body: Option<Bytes>,
    ) -> Result<Reply, Error> {
        let addrs: Vec<SocketAddr> =
            tokio::net::lookup_host((self.endpoint.host.as_str(), self.endpoint.port))
                .await?
                .collect();
        if addrs.is_empty() {
            return Err(Error::Url("the host does not resolve".into()));
        }
        // Plain HTTP only if every address the name stands for is loopback.
        if self.tls.is_none()
            && let Some(addr) = addrs.iter().find(|a| !a.ip().is_loopback())
        {
            return Err(Error::PlaintextNonLoopback(*addr));
        }
        let request = self.request(method, path, media, body)?;
        let tcp = connect_any(&addrs).await?;
        match &self.tls {
            None => self.exchange(tcp, request).await,
            Some(config) => {
                let name = ServerName::try_from(self.endpoint.host.clone())
                    .map_err(|_| Error::Url("invalid TLS server name".into()))?;
                let tls = TlsConnector::from(config.clone())
                    .connect(name, tcp)
                    .await
                    .map_err(|e| Error::Http(format!("TLS handshake: {e}")))?;
                self.exchange(tls, request).await
            }
        }
    }

    /// The request: a fixed, minimal set of headers.
    fn request(
        &self,
        method: Method,
        path: &str,
        media: &str,
        body: Option<Bytes>,
    ) -> Result<Request<Full<Bytes>>, Error> {
        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, self.endpoint.authority())
            .header(header::CONNECTION, "close");
        if let Some(origin) = &self.origin {
            builder = builder.header(header::ORIGIN, origin);
        }
        if let Some(cookie) = &self.cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        if self.background {
            builder = builder.header(zkv_api::admin::BACKGROUND_HEADER, "1");
        }
        let request = match body {
            None => builder
                .header(header::ACCEPT, media)
                .body(Full::new(Bytes::new())),
            Some(body) => builder
                .header(header::CONTENT_TYPE, media)
                .header(header::CONTENT_LENGTH, body.len())
                .body(Full::new(body)),
        };
        request.map_err(|e| Error::Http(e.to_string()))
    }

    /// One request and its answer on an open connection.
    async fn exchange<S>(&self, stream: S, request: Request<Full<Bytes>>) -> Result<Reply, Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let http_err = |e: hyper::Error| Error::Http(e.to_string());
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .map_err(http_err)?;
        // The connection future drives the socket; it ends with the exchange (Connection: close).
        tokio::spawn(async move {
            let _ = connection.await;
        });
        let response = sender.send_request(request).await.map_err(http_err)?;
        let status = response.status();
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let set_cookie = response
            .headers()
            .get(header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .map(|v| v.trim().to_owned());
        let body = Limited::new(response.into_body(), self.max_body)
            .collect()
            .await
            .map_err(|e| {
                if e.is::<http_body_util::LengthLimitError>() {
                    Error::BodyTooLarge(self.max_body)
                } else {
                    Error::Http(e.to_string())
                }
            })?
            .to_bytes();
        Ok(Reply {
            status,
            content_type,
            set_cookie,
            body,
        })
    }
}

/// Connects to the first address that accepts.
async fn connect_any(addrs: &[SocketAddr]) -> Result<TcpStream, Error> {
    let mut last = None;
    for addr in addrs {
        match TcpStream::connect(addr).await {
            Ok(tcp) => return Ok(tcp),
            Err(e) => last = Some(e),
        }
    }
    Err(last.map_or_else(|| Error::Url("no address".into()), Error::Io))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_parse() {
        let e = Endpoint::parse("http://127.0.0.1:8084").unwrap();
        assert_eq!(
            e,
            Endpoint {
                scheme: Scheme::Http,
                host: "127.0.0.1".into(),
                port: 8084
            }
        );
        assert_eq!(e.authority(), "127.0.0.1:8084");
        let e = Endpoint::parse("https://edevlet.example/").unwrap();
        assert_eq!((e.scheme, e.port), (Scheme::Https, 443));
        let e = Endpoint::parse("http://[::1]:8084").unwrap();
        assert_eq!((e.host.as_str(), e.port), ("::1", 8084));
        assert_eq!(e.authority(), "[::1]:8084");
        assert_eq!(Endpoint::parse("http://localhost").unwrap().port, 80);

        for bad in [
            "ftp://x",
            "127.0.0.1:8084",
            "http://",
            "http://x/path",
            "http://x?q",
            "http://user@x",
            "http://x:0",
            "http://x:99999",
            "http://[::1",
            "http://[::1]x",
        ] {
            assert!(Endpoint::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn tls_must_match_the_scheme() {
        let http = Endpoint::parse("http://127.0.0.1:1").unwrap();
        let https = Endpoint::parse("https://localhost:1").unwrap();
        let t = Duration::from_secs(1);
        assert!(Client::new(https, None, t, 1).is_err());
        assert!(Client::new(http, None, t, 1).is_ok());
        assert!(client_config(b"not pem").is_err());
    }
}
