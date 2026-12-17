// SPDX-License-Identifier: MIT OR Apache-2.0

//! `admin-cli panel`: the administration's panel, served by the signing tool on the administration's own
//! computer (docs/decisions.md, "İmzalar panelden, anahtar `admin-cli`'da").
//!
//! ```text
//!  browser ──cookie of this process──▶ admin-cli panel ──admin-api's cookie──▶ admin-api
//!                                        │ key, password (terminal only)
//!                                        └──signed content──▶ e-Devlet, voting server
//! ```
//!
//! - **Local only.** The listener binds a loopback address; nothing else on the network reaches it.
//! - **What the browser never gets:** the key, the password and the admin API's cookie. The browser has a
//!   session of its own with this process ([`session`]). The password is asked for on the terminal, and only
//!   after the person there pressed Enter: no web page can make a password question appear.
//! - **What the browser never gives:** content to sign. It names an election and what to sign; this process
//!   fetches, checks and shows it, and a one-use confirmation signs exactly what was shown ([`signing`]).
//! - **Who may ask:** only pages of this process. Another website is stopped by the `Origin` and
//!   `Sec-Fetch-Site` checks and the cookie's `SameSite=Strict`, a name that was pointed at 127.0.0.1 (DNS
//!   rebinding) by the `Host` check (`own_host`).
//! - The panel's files come from this computer too ([`files`]), so a server that was taken over cannot change
//!   what the page shows or does. The other requests are passed on from a fixed list (`proxy.rs`).

pub mod browser;
pub mod files;
mod proxy;
mod run;
pub mod session;
pub mod signing;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard};

use axum::Router;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::header;
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use zkv_api::ErrorCode;
use zkv_net::client::{Endpoint, Scheme};
use zkv_net::http::error::{AppError, AppResult};
use zkv_net::http::guard::{self, AllowedOrigins, GateState, Listener};

use self::files::Files;
pub use self::run::run;
use self::session::Inner;
use crate::flow::Flow;
use crate::text::{Lang, clean, time};

/// The key is dropped from memory after this many seconds without a signature.
pub const KEY_IDLE_SECS: u64 = 15 * 60;
/// How long a link of the terminal opens the panel.
pub const LINK_SECS: u64 = 120;
/// How long shown content can be confirmed.
pub const CONFIRM_SECS: u64 = 5 * 60;

/// Largest body of every request but a draft.
const BODY_LIMIT: usize = 64 * 1024;
/// Largest draft, as the admin API takes it (the candidates' pictures in base64).
const DRAFT_BODY_LIMIT: usize = 3 * 1024 * 1024;

/// Where the panel is served: `ADMIN_PANEL_URL`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    /// As the browser names it, `http://127.0.0.1:3001`.
    origin: String,
    /// The only `Host` header that is answered, `127.0.0.1:3001`.
    host: String,
    /// What the listener binds.
    pub bind: SocketAddr,
}

impl Address {
    /// Refuses every address another computer could reach: the panel is plain HTTP and signs.
    pub fn parse(url: &str) -> Result<Self, String> {
        let e = Endpoint::parse(url).map_err(|e| format!("ADMIN_PANEL_URL: {e}"))?;
        let ip = match e.host.parse::<IpAddr>() {
            Ok(ip) => ip,
            Err(_) if e.host == "localhost" => IpAddr::V4(Ipv4Addr::LOCALHOST),
            Err(_) => return Err(not_local()),
        };
        if e.scheme != Scheme::Http || !ip.is_loopback() {
            return Err(not_local());
        }
        let host = e.authority();
        Ok(Self {
            origin: format!("http://{host}"),
            host,
            bind: SocketAddr::new(ip, e.port),
        })
    }

    /// `http://127.0.0.1:3001`.
    pub fn origin(&self) -> &str {
        &self.origin
    }
}

fn not_local() -> String {
    "ADMIN_PANEL_URL: the panel runs on this computer only; give http://127.0.0.1:PORT".into()
}

/// Prints one line on the terminal.
pub type Say = Arc<dyn Fn(&str) + Send + Sync>;

/// Everything the requests share.
pub struct Panel {
    flow: Flow,
    address: Address,
    files: Files,
    /// The language of the terminal's lines. The browser chooses its own.
    lang: Lang,
    say: Say,
    inner: Mutex<Inner>,
}

impl Panel {
    /// A panel without a key and without a session.
    pub fn new(flow: Flow, address: Address, files: Files, lang: Lang, say: Say) -> Arc<Self> {
        Arc::new(Self {
            flow,
            address,
            files,
            lang,
            say,
            inner: Mutex::default(),
        })
    }

    /// The key, the link and the session. Held only for moments, never while something is waited for.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// One line with the time on the terminal: the person there sees everything that is done with the key.
    fn say(&self, tr: &str, en: &str, detail: &str) {
        let what = self.lang.pick(tr, en);
        let sep = if detail.is_empty() { "" } else { ": " };
        (self.say)(&format!(
            "[{}] {what}{sep}{}",
            time(self.flow.now()),
            clean(detail)
        ));
    }
}

/// 32 random bytes from the operating system, lowercase hex.
fn random_token() -> AppResult<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| AppError::internal())?;
    Ok(hex::encode(bytes))
}

/// The panel's routes. Without a session there are the page's files and the request that opens one.
pub fn router(panel: Arc<Panel>) -> Result<Router, String> {
    let gate = GateState {
        listener: Listener::Identified,
        origins: AllowedOrigins::parse(&panel.address.origin)?,
        on_refused: Arc::new(|| {}),
    };
    let with_session = Router::new()
        .route("/v1/local/logout", post(session::logout))
        .route(
            "/v1/local/sign/{kind}/{election_id}/prepare",
            post(signing::prepare),
        )
        .route("/v1/local/sign/confirm", post(signing::confirm))
        .route("/v1/local/sign/{number}", get(signing::review))
        .merge(proxy::routes())
        .route(
            "/v1/admin/drafts",
            get(proxy::drafts)
                .post(proxy::create_draft)
                .layer(DefaultBodyLimit::max(DRAFT_BODY_LIMIT)),
        )
        .route_layer(from_fn_with_state(panel.clone(), session::require));
    Ok(Router::new()
        .route("/v1/local/session", post(session::open).get(session::info))
        .merge(with_session)
        .route_layer(from_fn(same_origin))
        .route("/v1/{*rest}", axum::routing::any(guard::not_found))
        .fallback(files::serve)
        .with_state(panel.clone())
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(from_fn_with_state(gate, guard::gate))
        .layer(from_fn_with_state(panel.clone(), own_host))
        .layer(from_fn(guard::json_errors))
        .layer(from_fn_with_state(panel, files::security_headers)))
}

fn forbidden(message: &str) -> Response {
    AppError::new(ErrorCode::Forbidden, message).into_response()
}

/// Answers only requests for this panel's own address. A website whose name suddenly points at 127.0.0.1
/// (DNS rebinding) counts as the same site for the browser, but the browser still sends its name here.
async fn own_host(State(panel): State<Arc<Panel>>, request: Request, next: Next) -> Response {
    let mut hosts = request.headers().get_all(header::HOST).iter();
    let own = hosts
        .next()
        .is_some_and(|h| h.as_bytes() == panel.address.host.as_bytes());
    // A request line with a whole address would carry a second name.
    if !own || hosts.next().is_some() || request.uri().authority().is_some() {
        return forbidden("another host");
    }
    next.run(request).await
}

/// Refuses requests a browser marks as coming from another page. Another port of this computer is another
/// origin too, although cookies do not tell ports apart.
async fn same_origin(request: Request, next: Next) -> Response {
    let site = request.headers().get("sec-fetch-site");
    if site.is_some_and(|s| s != "same-origin" && s != "none") {
        return forbidden("another site");
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_listens_on_this_computer_only() {
        let a = Address::parse("http://127.0.0.1:3001/").unwrap();
        assert_eq!(a.origin(), "http://127.0.0.1:3001");
        assert_eq!(a.host, "127.0.0.1:3001");
        let a = Address::parse("http://localhost:3001").unwrap();
        assert_eq!(a.host, "localhost:3001");
        assert_eq!(a.bind, "127.0.0.1:3001".parse().unwrap());
        assert!(Address::parse("http://[::1]:3001").is_ok());
        for bad in [
            "http://0.0.0.0:3001",
            "http://192.168.1.10:3001",
            "http://panel.example:3001",
            "https://127.0.0.1:3001",
            "127.0.0.1:3001",
            "http://127.0.0.1:3001/panel",
        ] {
            assert!(Address::parse(bad).is_err(), "{bad}");
        }
    }
}
