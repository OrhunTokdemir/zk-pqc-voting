// SPDX-License-Identifier: MIT OR Apache-2.0

//! Voting server: commitments, ballots, the voting tree and the election schedule.
//!
//! ```text
//! voting-server        serve (run from the repository root)
//! ```
//!
//! Configuration comes from `.env.example` defaults overlaid by `.env` (crates/config). Keys used:
//! `VOTING_SERVER_BIND`, `VOTING_SERVER_PORT`, `VOTING_ALLOWED_ORIGINS`, `VOTING_SERVER_TLS_CERT_PATH` +
//! `VOTING_SERVER_TLS_KEY_FILE` (both or neither; required off loopback), `VOTING_GATEWAY_ADDRS`,
//! `VOTING_GATEWAY_RATE_BURST`, `VOTING_GATEWAY_RATE_PER_MINUTE`, `VOTING_RATE_BURST`,
//! `VOTING_RATE_PER_MINUTE`, `APP_ENV`, `EDEVLET_ANON_URL` (+ `EDEVLET_ANON_CA_PATH` for https),
//! `SERVER_MLDSA_PUBLIC_KEY_FILE` (the worker signs the receipts; this service never needs the private seed),
//! `ADMIN_MLDSA_PUBLIC_KEY_FILE`, and the database keys. Secret files are read with the 0600 check and
//! never printed.

use std::time::Duration;

use zk_pqc_voting_voting_server::guard::AllowedOrigins;
use zk_pqc_voting_voting_server::{
    AppState, MAX_ELIGIBILITY_TREE_BYTES, StateConfig, router, scheduler, stderr_log, system_clock,
};
use zkv_config::Config;
use zkv_db::Database;
use zkv_net::Resumption;
use zkv_net::http::peers::VoterAccess;
use zkv_net::settings;

/// Time limit of one request to e-Devlet.
const EDEVLET_TIMEOUT: Duration = Duration::from_secs(10);

fn fail(message: impl std::fmt::Display) -> ! {
    eprintln!("voting-server: {message}");
    std::process::exit(1);
}

/// Who may send voter requests (outside development: the OHTTP gateway only) and the two rate limits.
fn voter_access(config: &Config) -> Result<VoterAccess, String> {
    VoterAccess::from_settings(
        |key| config.get(key).map(str::to_owned),
        "VOTING",
        settings::is_dev(config),
    )
}

async fn serve(config: Config) -> Result<(), String> {
    let addr = settings::listen_addr(&config, "VOTING_SERVER_BIND", "VOTING_SERVER_PORT")?;
    let origins = AllowedOrigins::parse(config.get("VOTING_ALLOWED_ORIGINS").unwrap_or(""))?;
    // TLS sessions are never resumed (a ticket would link two connections), one request per connection.
    let options = settings::serve_options(
        &config,
        "VOTING_SERVER_TLS_CERT_PATH",
        "VOTING_SERVER_TLS_KEY_FILE",
        Resumption::Disabled,
        false,
    )?;
    let state_config = StateConfig {
        // Only the public half: the worker signs the receipts. (In development, where `make keys-dev` makes
        // seeds only, it is derived from the seed.)
        server_key: settings::server_key(&config)?,
        admin_key: settings::admin_key(&config)?,
        origins,
        access: voter_access(&config)?,
        edevlet: settings::upstream(
            &config,
            "EDEVLET_ANON_URL",
            "EDEVLET_ANON_CA_PATH",
            EDEVLET_TIMEOUT,
            MAX_ELIGIBILITY_TREE_BYTES,
        )?,
        clock: system_clock(),
        log: stderr_log("voting-server"),
    };

    let pool = zkv_db::connect(&config, Database::Voting, 16)
        .await
        .map_err(|e| e.to_string())?;
    zkv_db::migrate(&pool, Database::Voting)
        .await
        .map_err(|e| e.to_string())?;
    let state = AppState::new(pool, state_config).await?;

    // Bound before anything is served, so a bad address fails at start.
    let listener = zkv_net::bind(addr, &options)
        .await
        .map_err(|e| e.to_string())?;
    let scheme = if options.tls.is_some() {
        "https"
    } else {
        "http"
    };
    eprintln!("voting-server: listening on {scheme}://{addr}");

    zkv_net::metrics::start_logged(&config, "VOTING_SERVER_METRICS_PORT", "voting-server").await?;
    zk_pqc_voting_voting_server::register_metrics(&state);
    tokio::spawn(scheduler::run(state.clone()));
    let app = zkv_net::metrics::instrument(router(state), "voting-server");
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
        fail("usage: voting-server");
    }
    if let Err(e) = serve(config).await {
        fail(e);
    }
}
