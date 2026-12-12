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
//! `SERVER_MLDSA_SEED_FILE` (only the public key is derived here; the worker signs the receipts),
//! `ADMIN_MLDSA_PUBLIC_KEY_FILE`, and the database keys. Secret files are read with the 0600 check and
//! never printed.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use zk_pqc_voting_voting_server::guard::AllowedOrigins;
use zk_pqc_voting_voting_server::{
    AppState, MAX_ELIGIBILITY_TREE_BYTES, StateConfig, router, scheduler, stderr_log, system_clock,
};
use zkv_config::Config;
use zkv_db::Database;
use zkv_net::client::{Client, Endpoint, Scheme, client_config};
use zkv_net::http::peers::VoterAccess;
use zkv_net::{Resumption, ServeOptions};
use zkv_pq_crypto::mldsa::{PublicKey, Seed, SigningKey};

/// Time limit of one request to e-Devlet.
const EDEVLET_TIMEOUT: Duration = Duration::from_secs(10);

fn fail(message: impl std::fmt::Display) -> ! {
    eprintln!("voting-server: {message}");
    std::process::exit(1);
}

fn message(e: zkv_config::ConfigError) -> String {
    e.message().to_owned()
}

/// The public half of the server's receipt key, from its 32-byte seed file.
fn server_key(config: &Config) -> Result<PublicKey, String> {
    let seed = config
        .read_secret_file("SERVER_MLDSA_SEED_FILE")
        .map_err(message)?;
    let seed = Seed::from_slice(&seed).map_err(|_| "SERVER_MLDSA_SEED_FILE: not a 32-byte seed")?;
    let key = SigningKey::from_seed(&seed)
        .map_err(|_| "SERVER_MLDSA_SEED_FILE: unusable seed".to_owned())?;
    Ok(key.public_key().clone())
}

/// The administration's public key: raw 1952 bytes or base64 text. In development, if the file does
/// not exist yet, it is derived from the development admin seed (`make keys-dev`). Same rule as
/// e-Devlet's.
fn admin_key(config: &Config) -> Result<PublicKey, String> {
    let path = config
        .path("ADMIN_MLDSA_PUBLIC_KEY_FILE")
        .map_err(message)?;
    match std::fs::read(&path) {
        Ok(bytes) => PublicKey::from_slice(&bytes)
            .or_else(|_| PublicKey::from_base64(String::from_utf8_lossy(&bytes).trim()))
            .map_err(|_| "ADMIN_MLDSA_PUBLIC_KEY_FILE: not an ML-DSA-65 public key".into()),
        Err(_) if config.get("APP_ENV") == Some("dev") => {
            let seed = config
                .read_secret_file("DEV_ADMIN_MLDSA_SEED_FILE")
                .map_err(message)?;
            let seed = Seed::from_slice(&seed)
                .map_err(|_| "DEV_ADMIN_MLDSA_SEED_FILE: not a 32-byte seed")?;
            let key = SigningKey::from_seed(&seed)
                .map_err(|_| "DEV_ADMIN_MLDSA_SEED_FILE: unusable seed".to_owned())?;
            eprintln!(
                "voting-server: development: admin public key derived from the dev admin seed"
            );
            Ok(key.public_key().clone())
        }
        Err(_) => Err("ADMIN_MLDSA_PUBLIC_KEY_FILE: cannot be read".into()),
    }
}

/// How the listener serves: TLS if a certificate is configured, never resuming sessions (a ticket
/// would link two connections), one request per connection.
fn serve_options(config: &Config) -> Result<ServeOptions, String> {
    let cert = config.get("VOTING_SERVER_TLS_CERT_PATH");
    let key = config.get("VOTING_SERVER_TLS_KEY_FILE");
    let tls = match (cert, key) {
        (None, None) => None,
        (Some(_), Some(_)) => {
            let cert = std::fs::read(
                config
                    .path("VOTING_SERVER_TLS_CERT_PATH")
                    .map_err(message)?,
            )
            .map_err(|_| "VOTING_SERVER_TLS_CERT_PATH: cannot be read")?;
            let key = config
                .read_secret_file("VOTING_SERVER_TLS_KEY_FILE")
                .map_err(message)?;
            Some(
                zkv_net::server_config(&cert, &key, Resumption::Disabled)
                    .map_err(|e| e.to_string())?,
            )
        }
        _ => {
            return Err(
                "set both VOTING_SERVER_TLS_CERT_PATH and VOTING_SERVER_TLS_KEY_FILE, or neither"
                    .into(),
            );
        }
    };
    Ok(ServeOptions {
        tls,
        keep_alive: false,
    })
}

/// The client for e-Devlet's anonymous listener: plain HTTP to loopback only, otherwise TLS trusting
/// the configured certificate authority.
fn edevlet_client(config: &Config) -> Result<Client, String> {
    let endpoint = Endpoint::parse(config.require("EDEVLET_ANON_URL").map_err(message)?)
        .map_err(|e| format!("EDEVLET_ANON_URL: {e}"))?;
    let tls = match endpoint.scheme {
        Scheme::Http => None,
        Scheme::Https => {
            let pem = std::fs::read(config.path("EDEVLET_ANON_CA_PATH").map_err(message)?)
                .map_err(|_| "EDEVLET_ANON_CA_PATH: cannot be read")?;
            Some(client_config(&pem).map_err(|e| format!("EDEVLET_ANON_CA_PATH: {e}"))?)
        }
    };
    Client::new(endpoint, tls, EDEVLET_TIMEOUT, MAX_ELIGIBILITY_TREE_BYTES)
        .map_err(|e| format!("EDEVLET_ANON_URL: {e}"))
}

/// Who may send voter requests (outside development: the OHTTP gateway only) and the two rate limits.
fn voter_access(config: &Config) -> Result<VoterAccess, String> {
    let dev = config.get("APP_ENV") == Some("dev");
    VoterAccess::from_settings(|key| config.get(key).map(str::to_owned), "VOTING", dev)
}

async fn serve(config: Config) -> Result<(), String> {
    let bind: IpAddr = config
        .require("VOTING_SERVER_BIND")
        .map_err(message)?
        .parse()
        .map_err(|_| "VOTING_SERVER_BIND: not an IP address")?;
    let addr = SocketAddr::new(bind, config.port("VOTING_SERVER_PORT").map_err(message)?);
    let origins = AllowedOrigins::parse(config.get("VOTING_ALLOWED_ORIGINS").unwrap_or(""))?;
    let options = serve_options(&config)?;
    let state_config = StateConfig {
        server_key: server_key(&config)?,
        admin_key: admin_key(&config)?,
        origins,
        access: voter_access(&config)?,
        edevlet: edevlet_client(&config)?,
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

    tokio::spawn(scheduler::run(state.clone()));
    zkv_net::serve(listener, router(state), options, async {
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
