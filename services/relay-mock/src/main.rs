// SPDX-License-Identifier: MIT OR Apache-2.0

//! The OHTTP relay (docs/decisions.md, "Faz 6"; [`zk_pqc_voting_relay_mock::relay`]).
//!
//! ```text
//! relay-mock        serve (run from the repository root)
//! ```
//!
//! Keys used: `RELAY_BIND`, `RELAY_PORT`, `RELAY_ALLOWED_ORIGINS`, `RELAY_TLS_CERT_PATH` +
//! `RELAY_TLS_KEY_FILE` (both or neither; required off loopback), `RELAY_RATE_BURST`,
//! `RELAY_RATE_PER_MINUTE`, `RELAY_RATE_EXEMPT_ADDRS` (development only), `OHTTP_GATEWAY_URL`
//! (+ `OHTTP_GATEWAY_CA_PATH` for https), `APP_ENV`. The relay holds no key and logs nothing but its own
//! start.

use zk_pqc_voting_relay_mock::relay::{RelayConfig, RelayState, gateway_body_limit, router};
use zk_pqc_voting_relay_mock::settings::{is_dev, listen_addr, number, serve_options, upstream};
use zkv_config::Config;
use zkv_net::http::guard::AllowedOrigins;
use zkv_net::http::limiter::RateLimit;
use zkv_net::http::peers::PeerAllowList;

fn fail(message: impl std::fmt::Display) -> ! {
    eprintln!("relay-mock: {message}");
    std::process::exit(1);
}

/// The development-only rate-limit exemption: refused outside development, where it would let one
/// address flood the gateway.
fn exempt(config: &Config) -> Result<PeerAllowList, String> {
    let list = PeerAllowList::parse(config.get("RELAY_RATE_EXEMPT_ADDRS").unwrap_or(""))
        .map_err(|e| format!("RELAY_RATE_EXEMPT_ADDRS: {e}"))?;
    if !list.is_empty() && !is_dev(config) {
        return Err(
            "RELAY_RATE_EXEMPT_ADDRS is for development only (APP_ENV=dev); leave it empty".into(),
        );
    }
    Ok(list)
}

async fn serve(config: Config) -> Result<(), String> {
    let addr = listen_addr(&config, "RELAY_BIND", "RELAY_PORT")?;
    let options = serve_options(&config, "RELAY_TLS_CERT_PATH", "RELAY_TLS_KEY_FILE")?;
    let exempt = exempt(&config)?;
    if !exempt.is_empty() {
        eprintln!("relay-mock: development: some addresses are exempt from the rate limit");
    }
    let state = RelayState::new(RelayConfig {
        gateway: upstream(
            &config,
            "OHTTP_GATEWAY_URL",
            "OHTTP_GATEWAY_CA_PATH",
            gateway_body_limit(),
        )?,
        origins: AllowedOrigins::parse(config.get("RELAY_ALLOWED_ORIGINS").unwrap_or(""))?,
        limit: RateLimit::new(
            number(&config, "RELAY_RATE_BURST")?,
            number(&config, "RELAY_RATE_PER_MINUTE")?,
        )?,
        exempt,
    });

    let listener = zkv_net::bind(addr, &options)
        .await
        .map_err(|e| e.to_string())?;
    let scheme = if options.tls.is_some() {
        "https"
    } else {
        "http"
    };
    eprintln!("relay-mock: listening on {scheme}://{addr}");
    zkv_net::metrics::start_logged(&config, "RELAY_METRICS_PORT", "relay-mock").await?;
    zk_pqc_voting_relay_mock::relay::register_metrics(state.counters.clone());
    let app = zkv_net::metrics::instrument(router(state), "relay");
    zkv_net::serve(listener, app, options, async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
    .map_err(|e| e.to_string())
}

#[tokio::main]
async fn main() {
    let root = std::env::current_dir().unwrap_or_else(|_| fail("no working directory"));
    let config = zkv_config::load(&root).unwrap_or_else(|e| fail(e.message()));
    if std::env::args().len() > 1 {
        fail("usage: relay-mock");
    }
    if let Err(e) = serve(config).await {
        fail(e);
    }
}
