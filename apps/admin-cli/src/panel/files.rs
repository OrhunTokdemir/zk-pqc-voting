// SPDX-License-Identifier: MIT OR Apache-2.0

//! The panel's own files: the static build of `apps/admin-web` (`make admin-web`), read once at the start.
//! A request can only name a file that was there then, never a path of its own.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use zkv_net::http::error::AppError;

use super::Panel;

/// Where `make admin-web` puts the build, seen from the repository root.
pub const BUILD: &str = "apps/admin-web/out";
/// Written into the build by `apps/admin-web/scripts/headers.mjs`: the HTTP headers the files must be served
/// with. The Content-Security-Policy in it allows exactly this build's scripts, by their digests.
pub const HEADERS: &str = "headers.json";

/// The build in memory.
pub struct Files {
    /// By path (`/index.html`).
    files: HashMap<String, (&'static str, Bytes)>,
    headers: HeaderMap,
}

/// The content type of a file name.
fn media_type(name: &str) -> &'static str {
    match name.rsplit_once('.').map_or("", |(_, ext)| ext) {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

impl Files {
    /// Reads the build in `folder`. Without a page, or without a policy that forbids everything it does not
    /// name, there is no panel.
    pub fn load(folder: &Path) -> Result<Self, String> {
        let mut files = HashMap::new();
        let said = |p: &Path, e: std::io::Error| format!("{}: {}", p.display(), e.kind());
        let mut folders = vec![(folder.to_path_buf(), String::new())];
        while let Some((at, prefix)) = folders.pop() {
            for entry in std::fs::read_dir(&at)
                .map_err(|e| format!("{} (build the panel with `make admin-web`)", said(&at, e)))?
            {
                let entry = entry.map_err(|e| said(&at, e))?;
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                let (path, web) = (entry.path(), format!("{prefix}/{name}"));
                // Links are neither: the build has none.
                let kind = entry.file_type().map_err(|e| said(&path, e))?;
                if kind.is_dir() {
                    folders.push((path, web));
                } else if kind.is_file() {
                    let bytes = std::fs::read(&path).map_err(|e| said(&path, e))?;
                    files.insert(web, (media_type(&name), Bytes::from(bytes)));
                }
            }
        }
        let (_, named) = files
            .remove(&format!("/{HEADERS}"))
            .ok_or("the panel's build has no headers.json; run `make admin-web`")?;
        if !files.contains_key("/index.html") {
            return Err("the panel's build has no index.html; run `make admin-web`".into());
        }
        Ok(Self {
            files,
            headers: parse_headers(&named)?,
        })
    }
}

/// The headers of [`HEADERS`]: a JSON object of names and values.
fn parse_headers(json: &[u8]) -> Result<HeaderMap, String> {
    let bad = || format!("the panel's {HEADERS} is not usable; run `make admin-web`");
    let named: HashMap<String, String> = serde_json::from_slice(json).map_err(|_| bad())?;
    let mut headers = HeaderMap::new();
    for (name, value) in named {
        headers.insert(
            name.parse::<HeaderName>().map_err(|_| bad())?,
            value.parse::<HeaderValue>().map_err(|_| bad())?,
        );
    }
    let strict = headers
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("default-src 'none';"));
    if strict { Ok(headers) } else { Err(bad()) }
}

/// Every path that is no endpoint: a file of the build, or its 404 page.
pub(super) async fn serve(State(panel): State<Arc<Panel>>, request: Request) -> Response {
    if request.method() != Method::GET {
        return AppError::not_found().into_response();
    }
    let path = match request.uri().path() {
        "/" => "/index.html",
        path => path,
    };
    let files = &panel.files.files;
    let (status, found) = match files.get(path) {
        Some(file) => (StatusCode::OK, Some(file)),
        None => (StatusCode::NOT_FOUND, files.get("/404.html")),
    };
    let Some((media, bytes)) = found else {
        return AppError::not_found().into_response();
    };
    let mut response = (status, Body::from(bytes.clone())).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(media));
    // Asked again each time: after a new build the browser must not keep half of the old one.
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

/// Puts the build's headers on every answer, also on errors and JSON.
pub(super) async fn security_headers(
    State(panel): State<Arc<Panel>>,
    request: Request,
    next: Next,
) -> Response {
    let mut response = next.run(request).await;
    for (name, value) in &panel.files.headers {
        response.headers_mut().insert(name, value.clone());
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_without_a_strict_policy_is_refused() {
        let ok =
            br#"{"Content-Security-Policy":"default-src 'none'; script-src 'self'","X-A":"b"}"#;
        assert_eq!(parse_headers(ok).unwrap().len(), 2);
        for bad in [
            &b"{}"[..],
            b"[]",
            br#"{"X-A":"b"}"#,
            br#"{"Content-Security-Policy":"script-src 'self'"}"#,
            b"{\"Content-Security-Policy\":\"default-src 'none'; \\n\"}",
        ] {
            assert!(parse_headers(bad).is_err());
        }
    }
}
