// SPDX-License-Identifier: MIT OR Apache-2.0

//! Admin API: what the administration's panel and `admin-cli` ask the system.
//!
//! ```text
//! admin-api        serve (run from the repository root)
//! ```
//!
//! Configuration comes from `.env.example` defaults overlaid by `.env` (crates/config). Keys used:
//! `ADMIN_API_BIND`, `ADMIN_API_PORT`, `ADMIN_API_ALLOWED_ORIGINS`, `ADMIN_API_TLS_CERT_PATH` +
//! `ADMIN_API_TLS_KEY_FILE` (both or neither; required off loopback), `SESSION_TTL_SECONDS`,
//! `SESSION_IDLE_SECONDS`, the three public keys (`ADMIN_`, `EDEVLET_`, `SERVER_MLDSA_PUBLIC_KEY_FILE`),
//! `ETH_PROFILE` and that network's RPC and contract addresses, `ARWEAVE_PROFILE`, `SOLANA_RPC_URL`,
//! `ARWEAVE_GATEWAY_URL`, `WALLET_WARN_*`, `AGGREGATOR_GROUP_SIZE`, `AGGREGATOR_RESULTS_PATH`,
//! `OHTTP_KEYS_SIGNED_PATH` or `OHTTP_GATEWAY_URL` (+ `OHTTP_GATEWAY_CA_PATH` for https), and the database
//! keys. It looks up no private key. Only in development, the public keys of e-Devlet and the voting server
//! are derived from their development seeds when their `.pub` files do not exist.

use std::path::Path;
use std::time::Duration;

use zk_pqc_voting_admin_api::auth::SessionLimits;
use zk_pqc_voting_admin_api::drafts::Template;
use zk_pqc_voting_admin_api::keys::OhttpKeys;
use zk_pqc_voting_admin_api::prices::Prices;
use zk_pqc_voting_admin_api::wallets::{Nodes, Wallets, Warnings};
use zk_pqc_voting_admin_api::{AppState, StateConfig, router, system_clock};
use zkv_chain::profile::Settings;
use zkv_chain::secret::Secret;
use zkv_chain::units;
use zkv_config::Config;
use zkv_core::profile::ArweaveProfile;
use zkv_db::Database;
use zkv_net::Resumption;
use zkv_net::http::guard::AllowedOrigins;
use zkv_net::settings;

/// Time limit of one request to the OHTTP gateway, and the largest key configuration.
const GATEWAY_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_OHTTP_KEYS: usize = 64 * 1024;
/// Decimals of SOL (1 SOL = 10^9 lamports).
const SOL: u32 = 9;

fn fail(message: impl std::fmt::Display) -> ! {
    eprintln!("admin-api: {message}");
    std::process::exit(1);
}

/// A key's value if it is set and not empty.
fn optional(config: &Config, key: &str) -> Option<String> {
    config.get(key).filter(|v| !v.is_empty()).map(str::to_owned)
}

fn session_limits(config: &Config) -> Result<SessionLimits, String> {
    let limits = SessionLimits {
        ttl: settings::number(config, "SESSION_TTL_SECONDS")?,
        idle: settings::number(config, "SESSION_IDLE_SECONDS")?,
    };
    if limits.idle == 0 || limits.ttl < limits.idle || limits.ttl > 24 * 3600 {
        return Err(
            "SESSION_IDLE_SECONDS must be above 0 and at most SESSION_TTL_SECONDS (at most a day)"
                .into(),
        );
    }
    Ok(limits)
}

fn amount(config: &Config, key: &str, decimals: u32) -> Result<u128, String> {
    units::parse(config.require(key).map_err(settings::message)?, decimals)
        .ok_or_else(|| format!("{key}: expected a decimal number"))
}

fn state_config(config: &Config, root: &Path) -> Result<StateConfig, String> {
    let (target, overrides) = Settings::reading(zkv_config::is_ci(), |key| optional(config, key))
        .map_err(|e| e.to_string())?;
    let arweave_profile: ArweaveProfile = config
        .require("ARWEAVE_PROFILE")
        .map_err(settings::message)?
        .parse()
        .map_err(|e| format!("ARWEAVE_PROFILE: {e}"))?;
    let template = Template {
        eth_profile: target.profile,
        chain_id: target.chain_id,
        deployments: root.join("contracts/deployments"),
        overrides,
        arweave_profile,
        group_size: settings::number(config, "AGGREGATOR_GROUP_SIZE")?,
        e_devlet: settings::edevlet_key(config)?,
        server: settings::server_key(config)?,
    };
    let nodes = Nodes {
        ethereum: target,
        solana: (arweave_profile == ArweaveProfile::TurboDev).then(|| {
            Secret::new(
                optional(config, "SOLANA_RPC_URL")
                    .unwrap_or_else(|| "https://api.devnet.solana.com".into()),
            )
        }),
        arweave: (arweave_profile == ArweaveProfile::ArweaveMainnet).then(|| {
            optional(config, "ARWEAVE_GATEWAY_URL").unwrap_or_else(|| "https://arweave.net".into())
        }),
    };
    let warnings = Warnings {
        sepolia_wei: amount(config, "WALLET_WARN_SEPOLIA_ETH", units::ETH)?,
        lamports: amount(config, "WALLET_WARN_SOL", SOL)?,
        winc: amount(config, "WALLET_WARN_TURBO_WINC", 0)?,
    };
    Ok(StateConfig {
        admin_key: settings::admin_key(config)?,
        origins: AllowedOrigins::parse(config.get("ADMIN_API_ALLOWED_ORIGINS").unwrap_or(""))?,
        session: session_limits(config)?,
        template,
        wallets: Wallets::new(nodes, warnings)?,
        sepolia_step_wei: amount(config, "SEPOLIA_BUDGET_ETH", units::ETH)?,
        // USD rates of the election report: live from public price services, or the local values only.
        prices: match config.get("PRICE_FEED").unwrap_or("live") {
            "live" | "" => Prices::live()?,
            "off" => Prices::off(),
            _ => return Err("PRICE_FEED: live or off".into()),
        },
        ohttp_keys: if optional(config, "OHTTP_KEYS_SIGNED_PATH").is_some() {
            OhttpKeys::File(
                config
                    .path("OHTTP_KEYS_SIGNED_PATH")
                    .map_err(settings::message)?,
            )
        } else {
            OhttpKeys::Gateway(settings::upstream(
                config,
                "OHTTP_GATEWAY_URL",
                "OHTTP_GATEWAY_CA_PATH",
                GATEWAY_TIMEOUT,
                MAX_OHTTP_KEYS,
            )?)
        },
        results_dir: config
            .path("AGGREGATOR_RESULTS_PATH")
            .map_err(settings::message)?,
        clock: system_clock(),
    })
}

async fn serve(config: Config, root: &Path) -> Result<(), String> {
    let addr = settings::listen_addr(&config, "ADMIN_API_BIND", "ADMIN_API_PORT")?;
    let options = settings::serve_options(
        &config,
        "ADMIN_API_TLS_CERT_PATH",
        "ADMIN_API_TLS_KEY_FILE",
        Resumption::Enabled,
        true,
    )?;
    let state_config = state_config(&config, root)?;
    let pool = zkv_db::connect(&config, Database::Voting, 8)
        .await
        .map_err(|e| e.to_string())?;
    zkv_db::migrate(&pool, Database::Voting)
        .await
        .map_err(|e| e.to_string())?;
    let state = AppState::new(pool, state_config)?;

    // Bound before anything is served, so a bad address fails at start.
    let listener = zkv_net::bind(addr, &options)
        .await
        .map_err(|e| e.to_string())?;
    let scheme = if options.tls.is_some() {
        "https"
    } else {
        "http"
    };
    eprintln!("admin-api: listening on {scheme}://{addr}");
    zkv_net::metrics::start_logged(&config, "ADMIN_API_METRICS_PORT", "admin-api").await?;
    zkv_net::serve(
        listener,
        zkv_net::metrics::instrument(router(state), "admin-api"),
        options,
        async {
            let _ = tokio::signal::ctrl_c().await;
        },
    )
    .await
    .map_err(|e| e.to_string())
}

#[tokio::main]
async fn main() {
    let root = std::env::current_dir().unwrap_or_else(|_| fail("no working directory"));
    let config = zkv_config::load(&root).unwrap_or_else(|e| fail(e.message()));
    if std::env::args().len() > 1 {
        fail("usage: admin-api");
    }
    if let Err(e) = serve(config, &root).await {
        fail(e);
    }
}
