// SPDX-License-Identifier: MIT OR Apache-2.0

//! The services' `/metrics` listener and the HTTP request metrics (docs/METRICS.md, "Canlı metrikler").
//!
//! - [`start`] opens a separate plain-HTTP listener that answers `GET /metrics` with the process's
//!   [`zkv_metrics::global`] registry. It binds only to a **loopback** address (`METRICS_BIND`): the
//!   metrics never leave the machine; Prometheus runs on the same host (docs/decisions.md, "Faz 12").
//!   An empty port key turns the listener off.
//! - [`instrument`] counts the requests a service's router answers (`http_requests_total`) and their
//!   duration (`http_request_seconds`), labelled by the route *template*, never the path: a path can
//!   hold an election id, a template cannot. Requests refused before routing (the gate) or matching no
//!   route are not observed here; each service counts its refusals in its own counters.

use std::net::SocketAddr;
use std::sync::LazyLock;
use std::time::Instant;

use axum::Router;
use axum::extract::{MatchedPath, Request};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use zkv_config::Config;
use zkv_metrics::{Counter, Histogram, SECONDS, intern, status_label};

use crate::ServeOptions;

static HTTP_REQUESTS: LazyLock<Counter> = LazyLock::new(|| {
    zkv_metrics::counter(
        "http_requests_total",
        "HTTP requests answered, by service, route template and status code.",
        &["service", "route", "status"],
    )
});

static HTTP_SECONDS: LazyLock<Histogram> = LazyLock::new(|| {
    zkv_metrics::histogram(
        "http_request_seconds",
        "Time to answer an HTTP request, by service and route template, in seconds.",
        &["service", "route"],
        SECONDS,
    )
});

/// Adds the request metrics to every route of `router`. `service` names the listener
/// (`voting-server`, `edevlet-anon`, …).
pub fn instrument(router: Router, service: &'static str) -> Router {
    router.route_layer(axum::middleware::from_fn(
        move |req: Request, next: Next| observe(service, req, next),
    ))
}

async fn observe(service: &'static str, req: Request, next: Next) -> Response {
    // Set by the router for the route that matched: the template, e.g. `/v1/elections/{election_id}`.
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map_or("unmatched", |m| intern(m.as_str()));
    let started = Instant::now();
    let response = next.run(req).await;
    HTTP_REQUESTS.inc(&[service, route, status_label(response.status().as_u16())]);
    HTTP_SECONDS.observe(&[service, route], started.elapsed().as_secs_f64());
    response
}

/// The configuration key of the metrics listener's address. Shared by every service.
pub const BIND_KEY: &str = "METRICS_BIND";

/// Starts the metrics listener of a service whose port is in `port_key` (e.g. `VOTING_SERVER_METRICS_PORT`)
/// and registers the process metrics. Returns the address, or `None` when the port is empty (off).
/// Refuses any address that is not loopback.
pub async fn start(config: &Config, port_key: &str) -> Result<Option<SocketAddr>, String> {
    zkv_metrics::register_process_metrics();
    if config.get(port_key).is_none() {
        return Ok(None);
    }
    let addr = crate::settings::listen_addr(config, BIND_KEY, port_key)?;
    if !addr.ip().is_loopback() {
        return Err(format!(
            "{BIND_KEY}: the metrics listener binds only to a loopback address"
        ));
    }
    let options = ServeOptions {
        tls: None,
        keep_alive: true,
    };
    let listener = crate::bind(addr, &options)
        .await
        .map_err(|e| format!("{port_key}: {e}"))?;
    tokio::spawn(async move {
        // Runs as long as the process; a serving error ends only the metrics listener.
        let _ = crate::serve(listener, router(), options, std::future::pending()).await;
    });
    Ok(Some(addr))
}

/// [`start`], then one line on standard error with the address (or nothing when off).
pub async fn start_logged(config: &Config, port_key: &str, service: &str) -> Result<(), String> {
    if let Some(addr) = start(config, port_key).await? {
        eprintln!("{service}: metrics on http://{addr}/metrics");
    }
    Ok(())
}

/// `GET /metrics` and nothing else.
pub fn router() -> Router {
    Router::new()
        .route("/metrics", get(scrape))
        .fallback(|| async { StatusCode::NOT_FOUND })
}

async fn scrape() -> impl IntoResponse {
    (
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        zkv_metrics::global().render(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use http_body_util::BodyExt as _;
    use tower::ServiceExt as _;

    async fn get_text(router: Router, uri: &str) -> (StatusCode, String) {
        let response = router
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn requests_are_counted_by_route_template() {
        let app = instrument(
            Router::new().route("/v1/elections/{election_id}", get(|| async { "ok" })),
            "test-service",
        );
        let id = "ab".repeat(28); // an election id in the path
        let (status, _) = get_text(app.clone(), &format!("/v1/elections/{id}")).await;
        assert_eq!(status, StatusCode::OK);
        let (status, text) = get_text(router(), "/metrics").await;
        assert_eq!(status, StatusCode::OK);
        assert!(text.contains(
            "http_requests_total{service=\"test-service\",route=\"/v1/elections/{election_id}\",status=\"200\"}"
        ));
        assert!(
            !text.contains(&id),
            "the path's election id is never a label"
        );
        zkv_metrics::check_private(&text).unwrap();
    }

    #[tokio::test]
    async fn only_metrics_is_served() {
        let (status, _) = get_text(router(), "/").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
}
