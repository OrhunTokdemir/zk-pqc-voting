// SPDX-License-Identifier: MIT OR Apache-2.0

//! The OHTTP gateway (docs/decisions.md, "Faz 6"; [`zk_pqc_voting_relay_mock::gateway`]).
//!
//! ```text
//! ohttp-gateway                     serve (run from the repository root)
//! ohttp-gateway print-key-config    print the key configuration to sign, and its SHA-256 fingerprint
//! ```
//!
//! Keys used: `OHTTP_GATEWAY_BIND`, `OHTTP_GATEWAY_PORT`, `OHTTP_GATEWAY_TLS_CERT_PATH` +
//! `OHTTP_GATEWAY_TLS_KEY_FILE` (both or neither; required off loopback), `OHTTP_GATEWAY_KEY_FILE` (the
//! 32-byte seed of the gateway's key), `OHTTP_GATEWAY_KEM` (`xwing` or `mlkem768`), `OHTTP_RELAY_ADDRS`,
//! `OHTTP_KEYS_SIGNED_PATH`, `ADMIN_MLDSA_PUBLIC_KEY_FILE`, `VOTING_SERVER_URL` (+ `VOTING_SERVER_CA_PATH`),
//! `EDEVLET_ANON_URL` (+ `EDEVLET_ANON_CA_PATH`), `APP_ENV`; in development also
//! `DEV_ADMIN_MLDSA_SEED_FILE`.
//!
//! **The signed configuration.** Devices accept the gateway's key only under the administration's
//! signature. `print-key-config` prints the bytes to sign (hex) with their fingerprint; the
//! administration signs them (the admin tool of phase 10) and the result goes to
//! `OHTTP_KEYS_SIGNED_PATH`. In development, when that path is empty, the gateway signs its
//! configuration at start with the development admin seed, valid for [`DEV_VALIDITY_SECS`].

use zk_pqc_voting_relay_mock::gateway::{GatewayConfig, GatewayState, router};
use zk_pqc_voting_relay_mock::settings::{
    admin_key, config_message, is_dev, listen_addr, now, serve_options, signing_key, upstream,
};
use zkv_api::API_VERSION;
use zkv_api::ohttp::OhttpKeysResponse;
use zkv_config::Config;
use zkv_core::statement::{KeyConfigBytes, OhttpKeys, Signed};
use zkv_net::http::peers::PeerAllowList;
use zkv_ohttp::padding::{MAX_RESPONSE_BUCKETS, RESPONSE_BUCKET};
use zkv_ohttp::{GatewayKey, Kem, encode_list};

const USAGE: &str = "usage: ohttp-gateway [print-key-config]";

/// How long a configuration signed at start in development stays valid.
const DEV_VALIDITY_SECS: u64 = 30 * 86_400;

fn fail(message: impl std::fmt::Display) -> ! {
    eprintln!("ohttp-gateway: {message}");
    std::process::exit(1);
}

/// The gateway's key: `DeriveKeyPair` of the seed file for the configured KEM.
fn gateway_key(config: &Config) -> Result<GatewayKey, String> {
    let name = config
        .require("OHTTP_GATEWAY_KEM")
        .map_err(config_message)?;
    let kem = Kem::from_name(name)
        .ok_or_else(|| format!("OHTTP_GATEWAY_KEM: {name:?} is not one of xwing, mlkem768"))?;
    let seed = config
        .read_secret_file("OHTTP_GATEWAY_KEY_FILE")
        .map_err(config_message)?;
    GatewayKey::derive(kem, &seed)
        .map_err(|_| "OHTTP_GATEWAY_KEY_FILE: not a usable seed (at least 32 bytes)".to_owned())
}

/// The signed configuration: from `OHTTP_KEYS_SIGNED_PATH`, or in development signed now.
fn signed_keys(config: &Config, key: &GatewayKey) -> Result<OhttpKeysResponse, String> {
    if config.get("OHTTP_KEYS_SIGNED_PATH").is_some() {
        let path = config
            .path("OHTTP_KEYS_SIGNED_PATH")
            .map_err(config_message)?;
        let bytes = std::fs::read(&path)
            .map_err(|_| "OHTTP_KEYS_SIGNED_PATH: cannot be read".to_owned())?;
        return serde_json::from_slice(&bytes)
            .map_err(|_| "OHTTP_KEYS_SIGNED_PATH: not a signed OHTTP key configuration".into());
    }
    if !is_dev(config) {
        return Err("OHTTP_KEYS_SIGNED_PATH: required outside development (APP_ENV=dev)".into());
    }
    let statement = OhttpKeys {
        key_configs: KeyConfigBytes(encode_list(std::slice::from_ref(key.config()))),
        not_after: now() + DEV_VALIDITY_SECS,
    };
    let signed = Signed::sign(
        statement,
        &signing_key(config, "DEV_ADMIN_MLDSA_SEED_FILE")?,
    )
    .map_err(|_| "signing the key configuration failed".to_owned())?;
    eprintln!("ohttp-gateway: development: key configuration signed with the dev admin seed");
    Ok(OhttpKeysResponse {
        v: API_VERSION,
        signed,
    })
}

/// `print-key-config`: what the administration signs, and a fingerprint to compare on screen.
fn print_key_config(config: &Config) -> Result<(), String> {
    let key = gateway_key(config)?;
    let list = encode_list(std::slice::from_ref(key.config()));
    println!("kem: {}", key.config().kem.name());
    println!("key_id: {}", key.config().key_id);
    println!("key_configs: {}", hex::encode(&list));
    println!(
        "sha256: {}",
        hex::encode(zkv_pq_crypto::hash::sha256(&list))
    );
    Ok(())
}

async fn serve(config: Config) -> Result<(), String> {
    let addr = listen_addr(&config, "OHTTP_GATEWAY_BIND", "OHTTP_GATEWAY_PORT")?;
    let options = serve_options(
        &config,
        "OHTTP_GATEWAY_TLS_CERT_PATH",
        "OHTTP_GATEWAY_TLS_KEY_FILE",
    )?;
    let key = gateway_key(&config)?;
    let keys = signed_keys(&config, &key)?;
    let relays = PeerAllowList::parse(config.get("OHTTP_RELAY_ADDRS").unwrap_or(""))
        .map_err(|e| format!("OHTTP_RELAY_ADDRS: {e}"))?;
    let max_answer = MAX_RESPONSE_BUCKETS * RESPONSE_BUCKET;
    let kem = key.config().kem.name();
    let state = GatewayState::new(
        GatewayConfig {
            key,
            keys,
            relays,
            allow_any_relay: is_dev(&config),
            voting: upstream(
                &config,
                "VOTING_SERVER_URL",
                "VOTING_SERVER_CA_PATH",
                max_answer,
            )?,
            edevlet: upstream(
                &config,
                "EDEVLET_ANON_URL",
                "EDEVLET_ANON_CA_PATH",
                max_answer,
            )?,
        },
        &admin_key(&config)?,
        now(),
    )?;

    let listener = zkv_net::bind(addr, &options)
        .await
        .map_err(|e| e.to_string())?;
    let scheme = if options.tls.is_some() {
        "https"
    } else {
        "http"
    };
    eprintln!("ohttp-gateway: listening on {scheme}://{addr} (KEM {kem})");
    zkv_net::metrics::start_logged(&config, "OHTTP_GATEWAY_METRICS_PORT", "ohttp-gateway").await?;
    zk_pqc_voting_relay_mock::gateway::register_metrics(state.counters.clone());
    zkv_net::serve(
        listener,
        zkv_net::metrics::instrument(router(std::sync::Arc::new(state)), "ohttp-gateway"),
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
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] => serve(config).await,
        ["print-key-config"] => print_key_config(&config),
        _ => Err(USAGE.to_owned()),
    };
    if let Err(e) = result {
        fail(e);
    }
}
