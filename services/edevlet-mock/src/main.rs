// SPDX-License-Identifier: MIT OR Apache-2.0

//! Mock e-Devlet: registration, eligibility tree and permission signatures.
//!
//! ```text
//! edevlet-mock                                 serve both listeners (run from the repository root)
//! edevlet-mock create-test-accounts <file>     add TEST- accounts from a JSON list (APP_ENV=dev only)
//! ```
//!
//! Configuration comes from `.env.example` defaults overlaid by `.env` (crates/config). Keys used:
//! `EDEVLET_BIND`, `EDEVLET_MOCK_PORT` (identified listener), `EDEVLET_ANON_PORT` (anonymous listener),
//! `EDEVLET_ALLOWED_ORIGINS`, `EDEVLET_TLS_CERT_PATH` + `EDEVLET_TLS_KEY_FILE` (both or neither; required
//! off loopback), `EDEVLET_MLDSA_SEED_FILE`, `ADMIN_MLDSA_PUBLIC_KEY_FILE`, `ARGON2_*`,
//! `EDEVLET_GATEWAY_ADDRS`, `EDEVLET_GATEWAY_RATE_BURST`, `EDEVLET_GATEWAY_RATE_PER_MINUTE`,
//! `EDEVLET_RATE_BURST`, `EDEVLET_RATE_PER_MINUTE`, `EDEVLET_RATE_EXEMPT_ADDRS` (development only),
//! `APP_ENV`, and the database keys. Secret files are
//! read with the 0600 check and never printed.

use std::net::{IpAddr, SocketAddr};
use std::path::Path;

use zk_pqc_voting_edevlet_mock::accounts::{Argon2Cost, TestAccount, create_test_account};
use zk_pqc_voting_edevlet_mock::guard::AllowedOrigins;
use zk_pqc_voting_edevlet_mock::limiter::exempt_addresses;
use zk_pqc_voting_edevlet_mock::{
    AppState, StateConfig, anonymous_router, elections, identified_router, system_clock,
};
use zkv_config::Config;
use zkv_db::Database;
use zkv_net::http::peers::VoterAccess;
use zkv_net::{Resumption, ServeOptions};
use zkv_pq_crypto::mldsa::{PublicKey, Seed, SigningKey};

const USAGE: &str = "usage: edevlet-mock [create-test-accounts <accounts.json>]";

fn fail(message: impl std::fmt::Display) -> ! {
    eprintln!("edevlet-mock: {message}");
    std::process::exit(1);
}

fn argon2_cost(config: &Config) -> Result<Argon2Cost, String> {
    let number = |key: &str| -> Result<u32, String> {
        config
            .require(key)
            .map_err(|e| e.message().to_owned())?
            .parse()
            .map_err(|_| format!("{key}: not a number"))
    };
    Argon2Cost::new(
        number("ARGON2_MEMORY_KIB")?,
        number("ARGON2_ITERATIONS")?,
        number("ARGON2_PARALLELISM")?,
    )
}

/// e-Devlet's ML-DSA-65 signing key from its 32-byte seed file.
fn signing_key(config: &Config) -> Result<SigningKey, String> {
    let seed = config
        .read_secret_file("EDEVLET_MLDSA_SEED_FILE")
        .map_err(|e| e.message().to_owned())?;
    let seed =
        Seed::from_slice(&seed).map_err(|_| "EDEVLET_MLDSA_SEED_FILE: not a 32-byte seed")?;
    SigningKey::from_seed(&seed).map_err(|_| "EDEVLET_MLDSA_SEED_FILE: unusable seed".into())
}

/// The administration's public key: raw 1952 bytes or base64 text. In development, if the file does
/// not exist yet, it is derived from the development admin seed (`make keys-dev`).
fn admin_key(config: &Config) -> Result<PublicKey, String> {
    let path = config
        .path("ADMIN_MLDSA_PUBLIC_KEY_FILE")
        .map_err(|e| e.message().to_owned())?;
    match std::fs::read(&path) {
        Ok(bytes) => PublicKey::from_slice(&bytes)
            .or_else(|_| PublicKey::from_base64(String::from_utf8_lossy(&bytes).trim()))
            .map_err(|_| "ADMIN_MLDSA_PUBLIC_KEY_FILE: not an ML-DSA-65 public key".into()),
        Err(_) if config.get("APP_ENV") == Some("dev") => {
            let seed = config
                .read_secret_file("DEV_ADMIN_MLDSA_SEED_FILE")
                .map_err(|e| e.message().to_owned())?;
            let seed = Seed::from_slice(&seed)
                .map_err(|_| "DEV_ADMIN_MLDSA_SEED_FILE: not a 32-byte seed")?;
            let key = SigningKey::from_seed(&seed)
                .map_err(|_| "DEV_ADMIN_MLDSA_SEED_FILE: unusable seed".to_owned())?;
            eprintln!(
                "edevlet-mock: development: admin public key derived from the dev admin seed"
            );
            Ok(key.public_key().clone())
        }
        Err(_) => Err("ADMIN_MLDSA_PUBLIC_KEY_FILE: cannot be read".into()),
    }
}

/// How each listener serves: TLS (if a certificate is configured) and keep-alive.
fn listener_options(config: &Config) -> Result<(ServeOptions, ServeOptions), String> {
    let cert = config.get("EDEVLET_TLS_CERT_PATH");
    let key = config.get("EDEVLET_TLS_KEY_FILE");
    let (identified, anonymous) = match (cert, key) {
        (None, None) => (None, None),
        (Some(_), Some(_)) => {
            let cert = std::fs::read(
                config
                    .path("EDEVLET_TLS_CERT_PATH")
                    .map_err(|e| e.message().to_owned())?,
            )
            .map_err(|_| "EDEVLET_TLS_CERT_PATH: cannot be read")?;
            let key = config
                .read_secret_file("EDEVLET_TLS_KEY_FILE")
                .map_err(|e| e.message().to_owned())?;
            let identified = zkv_net::server_config(&cert, &key, Resumption::Enabled)
                .map_err(|e| e.to_string())?;
            // The anonymous listener never resumes a session: a ticket would link two connections.
            let anonymous = zkv_net::server_config(&cert, &key, Resumption::Disabled)
                .map_err(|e| e.to_string())?;
            (Some(identified), Some(anonymous))
        }
        _ => {
            return Err(
                "set both EDEVLET_TLS_CERT_PATH and EDEVLET_TLS_KEY_FILE, or neither".into(),
            );
        }
    };
    Ok((
        ServeOptions {
            tls: identified,
            keep_alive: true,
        },
        // One request per connection on the anonymous listener.
        ServeOptions {
            tls: anonymous,
            keep_alive: false,
        },
    ))
}

/// Who may ask for permits (outside development: the OHTTP gateway only) and the two rate limits.
fn voter_access(config: &Config) -> Result<VoterAccess, String> {
    let dev = config.get("APP_ENV") == Some("dev");
    VoterAccess::from_settings(|key| config.get(key).map(str::to_owned), "EDEVLET", dev)
}

async fn serve(config: Config) -> Result<(), String> {
    let bind: IpAddr = config
        .require("EDEVLET_BIND")
        .map_err(|e| e.message().to_owned())?
        .parse()
        .map_err(|_| "EDEVLET_BIND: not an IP address")?;
    let port = |key: &str| config.port(key).map_err(|e| e.message().to_owned());
    let identified_addr = SocketAddr::new(bind, port("EDEVLET_MOCK_PORT")?);
    let anonymous_addr = SocketAddr::new(bind, port("EDEVLET_ANON_PORT")?);
    let origins = AllowedOrigins::parse(config.get("EDEVLET_ALLOWED_ORIGINS").unwrap_or(""))?;
    let (identified_options, anonymous_options) = listener_options(&config)?;
    // Refused (the service does not start) when set outside development.
    let rate_exempt = exempt_addresses(
        config.get("EDEVLET_RATE_EXEMPT_ADDRS"),
        config.get("APP_ENV") == Some("dev"),
    )?;
    if !rate_exempt.is_empty() {
        eprintln!(
            "edevlet-mock: development: some addresses are exempt from the registration limit"
        );
    }

    let pool = zkv_db::connect(&config, Database::Edevlet, 8)
        .await
        .map_err(|e| e.to_string())?;
    zkv_db::migrate(&pool, Database::Edevlet)
        .await
        .map_err(|e| e.to_string())?;
    let state = AppState::new(
        pool,
        StateConfig {
            signer: signing_key(&config)?,
            admin_key: admin_key(&config)?,
            argon2_cost: argon2_cost(&config)?,
            origins,
            access: voter_access(&config)?,
            clock: system_clock(),
            rate_exempt,
        },
    )
    .await?;

    // Both listeners are bound before anything is served, so a bad address fails at start.
    let identified = zkv_net::bind(identified_addr, &identified_options)
        .await
        .map_err(|e| e.to_string())?;
    let anonymous = zkv_net::bind(anonymous_addr, &anonymous_options)
        .await
        .map_err(|e| e.to_string())?;
    let scheme = |o: &ServeOptions| if o.tls.is_some() { "https" } else { "http" };
    eprintln!(
        "edevlet-mock: identified {}://{identified_addr}, anonymous {}://{anonymous_addr}",
        scheme(&identified_options),
        scheme(&anonymous_options),
    );

    tokio::spawn(elections::run_cutoff_task(state.clone()));
    let shutdown = || async {
        let _ = tokio::signal::ctrl_c().await;
    };
    let identified = zkv_net::serve(
        identified,
        identified_router(state.clone()),
        identified_options,
        shutdown(),
    );
    let anonymous = zkv_net::serve(
        anonymous,
        anonymous_router(state),
        anonymous_options,
        shutdown(),
    );
    let (a, b) = tokio::join!(identified, anonymous);
    a.and(b).map_err(|e| e.to_string())
}

/// `create-test-accounts <file>`: a JSON list of `{identity, password, birth_date, province}`.
async fn create_test_accounts(config: Config, file: &Path) -> Result<(), String> {
    if config.get("APP_ENV") != Some("dev") {
        return Err("create-test-accounts runs only with APP_ENV=dev".into());
    }
    let text = std::fs::read(file).map_err(|_| format!("{}: cannot be read", file.display()))?;
    let accounts: Vec<TestAccount> = serde_json::from_slice(&text)
        .map_err(|_| format!("{}: not a JSON list of accounts", file.display()))?;
    let pool = zkv_db::connect(&config, Database::Edevlet, 4)
        .await
        .map_err(|e| e.to_string())?;
    zkv_db::migrate(&pool, Database::Edevlet)
        .await
        .map_err(|e| e.to_string())?;
    let cost = argon2_cost(&config)?;
    for account in &accounts {
        create_test_account(&pool, account, cost).await?;
    }
    eprintln!("edevlet-mock: {} test accounts created", accounts.len());
    Ok(())
}

#[tokio::main]
async fn main() {
    let root = std::env::current_dir().unwrap_or_else(|_| fail("no working directory"));
    let config = zkv_config::load(&root).unwrap_or_else(|e| fail(e.message()));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.as_slice() {
        [] => serve(config).await,
        [cmd, file] if cmd == "create-test-accounts" => {
            create_test_accounts(config, Path::new(file)).await
        }
        _ => Err(USAGE.to_owned()),
    };
    if let Err(e) = result {
        fail(e);
    }
}
