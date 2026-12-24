// SPDX-License-Identifier: MIT OR Apache-2.0

//! The key in memory, and the browser's session with this process.
//!
//! The terminal unlocks the key and prints a link that works once ([`Panel::unlock`], [`Panel::new_link`]).
//! Whoever opens it first gets a cookie of this process, and this process opens a session with the admin API
//! for it. That session's cookie stays here. There is one browser session at a time: a new link ends the
//! one before when it is used.
//!
//! Both sessions end together: at a logout, after the admin API's time limits, or when the admin API says
//! that its session is over. With them goes the content that waited for a confirmation. The key has its own
//! limit ([`KEY_IDLE_SECS`]); without it the panel still shows everything, but signs nothing.

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use zkv_api::admin::{BACKGROUND_HEADER, EmptyRequest, LOGIN_FRAGMENT, SessionRequest};
use zkv_api::{API_VERSION, Ack, ErrorCode};
use zkv_net::http::error::{AppError, AppResult};
use zkv_net::http::parse_body;
use zkv_pq_crypto::hash::sha256;
use zkv_pq_crypto::mldsa::SigningKey;

use super::signing::Preparation;
use super::{KEY_IDLE_SECS, LINK_SECS, Panel, random_token};
use crate::clients::{Failure, Session};

/// The cookie of the browser's session. `HttpOnly` and `SameSite=Strict`; not `Secure`, because this address
/// is plain HTTP on the computer itself. Cookies do not tell ports apart, so it is limited to `/v1`: another
/// local site's pages live elsewhere.
pub const COOKIE: &str = "zkv_panel";

/// The unlocked key.
struct HeldKey {
    key: Arc<SigningKey>,
    /// The last signature, or the unlocking.
    used_at: u64,
    /// The development key: it has no password to ask for again, so it is not dropped when it is idle.
    stays: bool,
}

/// A link that was printed and not used yet. Only the token's digest is kept.
#[derive(Clone)]
struct Link {
    token: [u8; 32],
    until: u64,
}

/// The browser's session.
pub(super) struct Open {
    /// SHA-256 of the cookie.
    cookie: [u8; 32],
    /// The session with the admin API.
    admin: Session,
    used_at: u64,
    /// The content that is being checked or waits for a confirmation; at most one at a time.
    pub(super) preparation: Option<Preparation>,
}

impl Open {
    fn is_over(&self, now: u64) -> bool {
        let limits = self.admin.info();
        now >= limits.expires_at || now >= self.used_at.saturating_add(limits.idle_seconds)
    }
}

/// What changes while the panel runs.
#[derive(Default)]
pub(super) struct Inner {
    key: Option<HeldKey>,
    link: Option<Link>,
    pub(super) open: Option<Open>,
}

impl Inner {
    /// The key for a signature at `now`, which then counts as its use. `None` once it was idle too long,
    /// also if [`Panel::tick`] did not notice yet.
    pub(super) fn key_for_signature(&mut self, now: u64) -> Option<Arc<SigningKey>> {
        self.drop_idle_key(now);
        let held = self.key.as_mut()?;
        held.used_at = now;
        Some(held.key.clone())
    }

    /// Forgets the key if its time is over; true if it did.
    fn drop_idle_key(&mut self, now: u64) -> bool {
        let idle = |k: &HeldKey| !k.stays && now >= k.used_at.saturating_add(KEY_IDLE_SECS);
        self.key.take_if(|k| idle(k)).is_some()
    }

    /// The session, if `cookie` is its digest.
    pub(super) fn opened_with(&mut self, cookie: &[u8; 32]) -> Option<&mut Open> {
        self.open.as_mut().filter(|o| &o.cookie == cookie)
    }
}

/// `GET /v1/local/session`, and the answer of the request that opens it.
#[derive(Serialize)]
struct Info {
    v: u16,
    /// SHA-256 of the administration's public key, lowercase hex.
    admin_key: String,
    /// When the session ends at the latest (Unix seconds).
    expires_at: u64,
    /// Seconds without use after which it ends earlier.
    idle_seconds: u64,
    /// When the key is dropped from memory unless something is signed; absent while it is locked. The development
    /// key stays as long as the session.
    key_until: Option<u64>,
    /// The panel signs with the development key: its elections are trials.
    trial: bool,
}

/// What a handler behind [`require`] may use.
#[derive(Clone)]
pub(super) struct Access {
    /// Which session the request belongs to: a later one must not get its outcome.
    pub(super) cookie: [u8; 32],
    pub(super) admin: Session,
    /// The page made the request by itself; it does not keep the sessions alive.
    pub(super) background: bool,
}

/// Every refusal looks the same.
fn not_logged_in() -> AppError {
    AppError::new(ErrorCode::Unauthorized, "not logged in")
}

/// The digest of the request's session cookie; `None` without one, or with more than one of the name.
fn cookie_digest(headers: &HeaderMap) -> Option<[u8; 32]> {
    let mut found = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .filter(|(name, _)| *name == COOKIE)
        .map(|(_, value)| sha256(value.as_bytes()));
    let digest = found.next()?;
    found.next().is_none().then_some(digest)
}

/// Sets the cookie; an empty `token` deletes it. Without a lifetime: it goes when the browser is closed.
fn with_cookie(mut response: Response, token: &str) -> AppResult<Response> {
    let end = if token.is_empty() { "; Max-Age=0" } else { "" };
    let cookie = format!("{COOKIE}={token}; Path=/v1; HttpOnly; SameSite=Strict{end}");
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie).map_err(|_| AppError::internal())?,
    );
    Ok(response)
}

impl Panel {
    /// Takes the unlocked key. [`crate::commands::KeySource::unlock`] checked that it is the
    /// administration's. `stays`: the development key, which is not dropped after [`KEY_IDLE_SECS`].
    pub fn unlock(&self, key: Arc<SigningKey>, stays: bool) {
        let used_at = self.flow.now();
        self.lock().key = Some(HeldKey {
            key,
            used_at,
            stays,
        });
    }

    /// Whether a signature needs no password now.
    pub fn is_unlocked(&self) -> bool {
        let now = self.flow.now();
        let mut inner = self.lock();
        inner.drop_idle_key(now);
        inner.key.is_some()
    }

    /// A link that opens the panel once within [`LINK_SECS`]. It replaces an earlier unused one. The part
    /// after `#` stays in the browser: it is in no request line.
    pub fn new_link(&self) -> Result<String, String> {
        let token = random_token().map_err(|e| e.body.message)?;
        let until = self.flow.now() + LINK_SECS;
        self.lock().link = Some(Link {
            token: sha256(token.as_bytes()),
            until,
        });
        Ok(format!("{}/{LOGIN_FRAGMENT}{token}", self.address.origin()))
    }

    /// Lets go of what ran out. Called every few seconds; nothing relies on it being in time, because every
    /// use checks the time itself.
    pub async fn tick(&self) {
        let now = self.flow.now();
        let (locked, over) = {
            let mut inner = self.lock();
            let locked = inner.drop_idle_key(now);
            inner.link.take_if(|l| now >= l.until);
            (locked, inner.open.take_if(|o| o.is_over(now)))
        };
        if locked {
            self.say(
                "Anahtar bellekten silindi; açmak için Enter'a basın",
                "The key was dropped from memory; press Enter to unlock it",
                "",
            );
        }
        if let Some(open) = over {
            self.say(
                "Panel oturumu süresi doldu",
                "The panel's session ran out",
                "",
            );
            end(open).await;
        }
    }

    /// Ends the session and forgets the key: the program stops.
    pub async fn close(&self) {
        let open = {
            let mut inner = self.lock();
            inner.key = None;
            inner.link = None;
            inner.open.take()
        };
        if let Some(open) = open {
            end(open).await;
        }
    }

    /// Ends the session `cookie` opened, if it still runs: the admin API said that its side is over.
    pub(super) fn session_is_over(&self, cookie: &[u8; 32]) -> AppError {
        self.lock().open.take_if(|o| &o.cookie == cookie);
        not_logged_in()
    }

    fn info(&self, open: &Open, key: Option<&HeldKey>) -> Info {
        let limits = open.admin.info();
        Info {
            v: API_VERSION,
            admin_key: limits.admin_key.clone(),
            expires_at: limits.expires_at,
            idle_seconds: limits.idle_seconds,
            key_until: key.map(|k| match k.stays {
                true => limits.expires_at,
                false => k.used_at + KEY_IDLE_SECS,
            }),
            trial: key.is_some_and(|k| k.stays),
        }
    }
}

/// Stops what the session was preparing and ends its side at the admin API.
async fn end(open: Open) {
    // Dropping the preparation stops its work.
    drop(open.preparation);
    open.admin.close().await;
}

/// `POST /v1/local/session`: the token of a printed link becomes the browser's session. The token is used up
/// with it, unless the admin API could not be reached.
pub(super) async fn open(State(panel): State<Arc<Panel>>, body: Bytes) -> AppResult<Response> {
    let request: SessionRequest = parse_body(&body, |r: &SessionRequest| r.v)?;
    let token = sha256(request.token.as_bytes());
    let (link, key) = {
        let now = panel.flow.now();
        let mut inner = panel.lock();
        inner.drop_idle_key(now);
        let key = inner.key.as_ref().map(|k| k.key.clone());
        // Taken out at once: of two requests with the same token, the second finds none.
        let link = inner.link.take_if(|l| l.token == token && now < l.until);
        link.zip(key).ok_or_else(not_logged_in)?
    };
    let admin = match Session::open(&panel.flow.clients.admin_api, &key).await {
        Ok(admin) => admin,
        Err(e) => {
            // Only if the terminal did not print a newer one meanwhile.
            panel.lock().link.get_or_insert(link);
            let text = match e {
                Failure::Refused(t) | Failure::Unreachable(t) => t,
            };
            return Err(AppError::new(ErrorCode::Unavailable, &text));
        }
    };
    let cookie = random_token()?;
    let open = Open {
        cookie: sha256(cookie.as_bytes()),
        admin,
        used_at: panel.flow.now(),
        preparation: None,
    };
    let (body, before) = {
        let mut inner = panel.lock();
        let body = panel.info(&open, inner.key.as_ref());
        (body, inner.open.replace(open))
    };
    if let Some(before) = before {
        end(before).await;
    }
    panel.say("Panel açıldı", "The panel was opened", "");
    with_cookie(Json(body).into_response(), &cookie)
}

/// `GET /v1/local/session`: whether the cookie is the running session, and whether the key is unlocked. Never
/// counts as use.
pub(super) async fn info(
    State(panel): State<Arc<Panel>>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let cookie = cookie_digest(&headers).ok_or_else(not_logged_in)?;
    let now = panel.flow.now();
    let mut inner = panel.lock();
    inner.drop_idle_key(now);
    let open = inner
        .open
        .as_ref()
        .filter(|o| o.cookie == cookie && !o.is_over(now))
        .ok_or_else(not_logged_in)?;
    Ok(Json(panel.info(open, inner.key.as_ref())).into_response())
}

/// Lets a request through only with the running session's cookie. Handlers find [`Access`] in the request.
pub(super) async fn require(
    State(panel): State<Arc<Panel>>,
    mut request: Request,
    next: Next,
) -> Response {
    let background = request.headers().contains_key(BACKGROUND_HEADER);
    let access = cookie_digest(request.headers()).and_then(|cookie| {
        let now = panel.flow.now();
        let mut inner = panel.lock();
        let open = inner.opened_with(&cookie).filter(|o| !o.is_over(now))?;
        if !background {
            open.used_at = now;
        }
        Some(Access {
            cookie,
            admin: open.admin.clone(),
            background,
        })
    });
    match access {
        Some(access) => {
            request.extensions_mut().insert(access);
            next.run(request).await
        }
        None => not_logged_in().into_response(),
    }
}

/// `POST /v1/local/logout`: ends both sessions. The key stays until its own time is over: the next link needs
/// no password before that.
pub(super) async fn logout(
    State(panel): State<Arc<Panel>>,
    axum::Extension(access): axum::Extension<Access>,
    body: Bytes,
) -> AppResult<Response> {
    parse_body(&body, |r: &EmptyRequest| r.v)?;
    let open = panel.lock().open.take_if(|o| o.cookie == access.cookie);
    if let Some(open) = open {
        end(open).await;
    }
    panel.say("Panelden çıkıldı", "Logged out of the panel", "");
    with_cookie(Json(Ack::default()).into_response(), "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cookie_is_read_strictly() {
        let digest = |values: &[&str]| {
            let mut h = HeaderMap::new();
            for v in values {
                h.append(header::COOKIE, v.parse().unwrap());
            }
            cookie_digest(&h)
        };
        assert_eq!(digest(&["a=b; zkv_panel=x"]), Some(sha256(b"x")));
        assert_eq!(digest(&[]), None);
        assert_eq!(digest(&["xzkv_panel=x"]), None);
        // Two of the name: another local site put one there.
        assert_eq!(digest(&["zkv_panel=x; zkv_panel=y"]), None);
        assert_eq!(digest(&["zkv_panel=x", "zkv_panel=y"]), None);
    }
}
