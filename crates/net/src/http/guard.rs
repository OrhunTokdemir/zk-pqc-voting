// SPDX-License-Identifier: MIT OR Apache-2.0

//! Request gates of the services' listeners (docs/decisions.md, "Faz 4"; shared since phase 5). They run
//! before any handler.
//!
//! **Identified listener** (e-Devlet: registration, status, the administration's eligibility request):
//! - CSRF layer: a `POST` must carry an `Origin` from the allow list (no `Origin`, or another one: 403)
//!   and `Content-Type: application/json` (a cross-site HTML form cannot send that).
//! - CORS for the allowed origins without credentials: there are no cookies to send.
//!
//! **Anonymous listener** (e-Devlet: eligibility tree, permits; the whole voting server):
//! - Any request with a `Cookie` or `Authorization` header is refused (400). A browser that attached
//!   e-Devlet's (or the real e-Devlet's) cookies to a permit request would let the server link an
//!   identity to a commitment C_e; the client must send these requests with `credentials: 'omit'`.
//! - `POST` needs `Content-Type: application/json`; `Origin` is not required (the OHTTP gateway of phase
//!   6 sends none), but a present one must be on the allow list.
//!
//! **Oblivious listener** (phase 6: the OHTTP relay and gateway):
//! - The anonymous listener's rules, except that a `POST` must be `Content-Type: message/ohttp-req`
//!   (RFC 9458 §9.2): the body is an encrypted request, never JSON. The type is not one a cross-site HTML
//!   form can send, so the CSRF argument of the JSON rule holds for it too.
//!
//! Every answer carries `Cache-Control: no-store` unless the handler set its own, and
//! `X-Content-Type-Options: nosniff`.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use zkv_api::ErrorCode;

use super::error::AppError;

/// Origins allowed to call the service from a browser, e.g. `http://127.0.0.1:3000`.
#[derive(Clone, Debug, Default)]
pub struct AllowedOrigins(Arc<Vec<String>>);

impl AllowedOrigins {
    /// From a comma-separated list. Each entry must look like `scheme://host[:port]` (no path).
    pub fn parse(list: &str) -> Result<Self, String> {
        let mut origins = Vec::new();
        for entry in list.split(',').map(str::trim).filter(|e| !e.is_empty()) {
            let rest = entry
                .strip_prefix("https://")
                .or_else(|| entry.strip_prefix("http://"))
                .ok_or_else(|| {
                    format!("allowed origin {entry:?}: must start with http:// or https://")
                })?;
            if rest.is_empty() || rest.contains('/') {
                return Err(format!(
                    "allowed origin {entry:?}: scheme://host[:port] only"
                ));
            }
            origins.push(entry.to_owned());
        }
        Ok(Self(Arc::new(origins)))
    }

    pub fn contains(&self, origin: &str) -> bool {
        self.0.iter().any(|o| o == origin)
    }
}

/// The listener kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listener {
    Identified,
    Anonymous,
    Oblivious,
}

/// Called once for every request the gate refuses, so that the service can count them (its own
/// aggregate counter; nothing about the request is passed on).
pub type OnRefused = Arc<dyn Fn() + Send + Sync>;

/// State of the gate middleware.
#[derive(Clone)]
pub struct GateState {
    pub listener: Listener,
    pub origins: AllowedOrigins,
    pub on_refused: OnRefused,
}

fn refuse(on_refused: &OnRefused, code: ErrorCode, message: &str) -> Response {
    on_refused();
    AppError::new(code, message).into_response()
}

/// Whether the content type is `media`, optionally with parameters (`; charset=utf-8`).
fn has_media_type(headers: &HeaderMap, media: &str) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|m| m.trim().eq_ignore_ascii_case(media))
}

/// `application/json`, optionally with parameters (`; charset=utf-8`).
fn is_json(headers: &HeaderMap) -> bool {
    has_media_type(headers, "application/json")
}

/// The media type of an encapsulated OHTTP request (RFC 9458 §9.2).
pub const OHTTP_REQUEST: &str = "message/ohttp-req";

/// CORS headers for an allowed origin. No `Access-Control-Allow-Credentials`: credentials are never
/// part of these requests.
fn add_cors(response: &mut Response, origin: &str) {
    let h = response.headers_mut();
    if let Ok(v) = HeaderValue::from_str(origin) {
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, v);
    }
    h.insert(header::VARY, HeaderValue::from_static("Origin"));
}

fn add_common(response: &mut Response) {
    let h = response.headers_mut();
    h.entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
}

/// The gate; installed with `axum::middleware::from_fn_with_state`.
pub async fn gate(State(gate): State<GateState>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let origin = headers
        .get(header::ORIGIN)
        .map(|v| v.to_str().map(str::to_owned));
    // An Origin header that is not valid text is treated like a foreign origin.
    let origin = match origin {
        None => None,
        Some(Ok(o)) => Some(o),
        Some(Err(_)) => {
            return refuse(&gate.on_refused, ErrorCode::Forbidden, "origin not allowed");
        }
    };
    let allowed = origin.as_deref().is_some_and(|o| gate.origins.contains(o));
    if origin.is_some() && !allowed {
        return refuse(&gate.on_refused, ErrorCode::Forbidden, "origin not allowed");
    }

    if gate.listener != Listener::Identified
        && (headers.contains_key(header::COOKIE) || headers.contains_key(header::AUTHORIZATION))
    {
        return refuse(
            &gate.on_refused,
            ErrorCode::BadRequest,
            "anonymous endpoints take no cookies or credentials",
        );
    }

    let method = request.method().clone();
    if method == Method::OPTIONS {
        // CORS preflight: only for an allowed origin (checked above; a missing one gets no CORS).
        let mut response = StatusCode::NO_CONTENT.into_response();
        if let Some(o) = origin.as_deref().filter(|_| allowed) {
            add_cors(&mut response, o);
            let h = response.headers_mut();
            h.insert(
                header::ACCESS_CONTROL_ALLOW_METHODS,
                HeaderValue::from_static("GET, POST"),
            );
            h.insert(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                HeaderValue::from_static("content-type"),
            );
            h.insert(
                header::ACCESS_CONTROL_MAX_AGE,
                HeaderValue::from_static("600"),
            );
        }
        add_common(&mut response);
        return response;
    }

    if method == Method::POST {
        if gate.listener == Listener::Identified && !allowed {
            return refuse(&gate.on_refused, ErrorCode::Forbidden, "origin not allowed");
        }
        if gate.listener == Listener::Oblivious {
            if !has_media_type(headers, OHTTP_REQUEST) {
                return refuse(
                    &gate.on_refused,
                    ErrorCode::BadRequest,
                    "content type must be message/ohttp-req",
                );
            }
        } else if !is_json(headers) {
            return refuse(
                &gate.on_refused,
                ErrorCode::BadRequest,
                "content type must be application/json",
            );
        }
    } else if method != Method::GET {
        return refuse(
            &gate.on_refused,
            ErrorCode::BadRequest,
            "method not allowed",
        );
    }

    let mut response = next.run(request).await;
    if let Some(o) = origin.as_deref().filter(|_| allowed) {
        add_cors(&mut response, o);
    }
    add_common(&mut response);
    response
}

/// Answer for unknown paths (instead of axum's empty 404).
pub async fn not_found() -> Response {
    AppError::not_found().into_response()
}

/// Turns axum's body-limit answer (plain text 413) into the shared JSON error body.
pub async fn json_errors(request: Request<Body>, next: Next) -> Response {
    let response = next.run(request).await;
    if response.status() == StatusCode::PAYLOAD_TOO_LARGE
        && response
            .headers()
            .get(header::CONTENT_TYPE)
            .is_none_or(|v| v != "application/json")
    {
        return AppError::new(ErrorCode::PayloadTooLarge, "request body is too large")
            .into_response();
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_parse() {
        let o = AllowedOrigins::parse("http://127.0.0.1:3000, https://voter.example").unwrap();
        assert!(o.contains("http://127.0.0.1:3000"));
        assert!(o.contains("https://voter.example"));
        assert!(!o.contains("http://127.0.0.1:3001"));
        assert!(AllowedOrigins::parse("ftp://x").is_err());
        assert!(AllowedOrigins::parse("http://x/path").is_err());
        assert!(AllowedOrigins::parse("").unwrap().0.is_empty());
    }

    #[test]
    fn json_content_type() {
        let mut h = HeaderMap::new();
        assert!(!is_json(&h));
        h.insert(
            header::CONTENT_TYPE,
            "application/json; charset=utf-8".parse().unwrap(),
        );
        assert!(is_json(&h));
        h.insert(header::CONTENT_TYPE, "text/plain".parse().unwrap());
        assert!(!is_json(&h));
        h.insert(
            header::CONTENT_TYPE,
            "application/x-www-form-urlencoded".parse().unwrap(),
        );
        assert!(!is_json(&h));
        h.insert(header::CONTENT_TYPE, "message/ohttp-req".parse().unwrap());
        assert!(has_media_type(&h, OHTTP_REQUEST));
        assert!(!is_json(&h));
    }
}
