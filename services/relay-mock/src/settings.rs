// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reading the two binaries' settings (crates/config: `.env.example` defaults overlaid by `.env`). Secret
//! files are read with the 0600 check and never printed.

use std::net::{IpAddr, SocketAddr};

use zkv_config::{Config, ConfigError};
use zkv_net::client::{Client, Endpoint, Scheme, client_config};
use zkv_net::{Resumption, ServeOptions};
use zkv_pq_crypto::mldsa::{PublicKey, Seed, SigningKey};

use crate::UPSTREAM_TIMEOUT;

fn message(e: ConfigError) -> String {
    e.message().to_owned()
}

/// `APP_ENV=dev`: the only profile with direct access, any relay address and rate-limit exemptions.
pub fn is_dev(config: &Config) -> bool {
    config.get("APP_ENV") == Some("dev")
}

/// Unix time in seconds.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The listening address from an IP key and a port key.
pub fn listen_addr(config: &Config, bind_key: &str, port_key: &str) -> Result<SocketAddr, String> {
    let ip: IpAddr = config
        .require(bind_key)
        .map_err(message)?
        .parse()
        .map_err(|_| format!("{bind_key}: not an IP address"))?;
    Ok(SocketAddr::new(ip, config.port(port_key).map_err(message)?))
}

/// TLS if a certificate is configured (required off loopback, [`zkv_net::bind`]), never resuming
/// sessions (a ticket would link two requests of one device) and one request per connection.
pub fn serve_options(
    config: &Config,
    cert_key: &str,
    key_key: &str,
) -> Result<ServeOptions, String> {
    let tls = match (config.get(cert_key), config.get(key_key)) {
        (None, None) => None,
        (Some(_), Some(_)) => {
            let cert = std::fs::read(config.path(cert_key).map_err(message)?)
                .map_err(|_| format!("{cert_key}: cannot be read"))?;
            let key = config.read_secret_file(key_key).map_err(message)?;
            Some(
                zkv_net::server_config(&cert, &key, Resumption::Disabled)
                    .map_err(|e| e.to_string())?,
            )
        }
        _ => return Err(format!("set both {cert_key} and {key_key}, or neither")),
    };
    Ok(ServeOptions {
        tls,
        keep_alive: false,
    })
}

/// A client for the upstream at `url_key`: plain HTTP to loopback only, otherwise TLS trusting the
/// certificate authority at `ca_key`.
pub fn upstream(
    config: &Config,
    url_key: &str,
    ca_key: &str,
    max_body: usize,
) -> Result<Client, String> {
    let endpoint = Endpoint::parse(config.require(url_key).map_err(message)?)
        .map_err(|e| format!("{url_key}: {e}"))?;
    let tls = match endpoint.scheme {
        Scheme::Http => None,
        Scheme::Https => {
            let pem = std::fs::read(config.path(ca_key).map_err(message)?)
                .map_err(|_| format!("{ca_key}: cannot be read"))?;
            Some(client_config(&pem).map_err(|e| format!("{ca_key}: {e}"))?)
        }
    };
    Client::new(endpoint, tls, UPSTREAM_TIMEOUT, max_body).map_err(|e| format!("{url_key}: {e}"))
}

/// The development admin signing key (`DEV_ADMIN_MLDSA_SEED_FILE`, made by `make keys-dev`).
pub fn dev_admin_signer(config: &Config) -> Result<SigningKey, String> {
    let seed = config
        .read_secret_file("DEV_ADMIN_MLDSA_SEED_FILE")
        .map_err(message)?;
    let seed =
        Seed::from_slice(&seed).map_err(|_| "DEV_ADMIN_MLDSA_SEED_FILE: not a 32-byte seed")?;
    SigningKey::from_seed(&seed).map_err(|_| "DEV_ADMIN_MLDSA_SEED_FILE: unusable seed".to_owned())
}

/// The administration's public key: raw 1952 bytes or base64 text. In development, if the file does
/// not exist yet, it is derived from the development admin seed. Same rule as e-Devlet's and the
/// voting server's.
pub fn admin_key(config: &Config) -> Result<PublicKey, String> {
    let path = config
        .path("ADMIN_MLDSA_PUBLIC_KEY_FILE")
        .map_err(message)?;
    match std::fs::read(&path) {
        Ok(bytes) => PublicKey::from_slice(&bytes)
            .or_else(|_| PublicKey::from_base64(String::from_utf8_lossy(&bytes).trim()))
            .map_err(|_| "ADMIN_MLDSA_PUBLIC_KEY_FILE: not an ML-DSA-65 public key".into()),
        Err(_) if is_dev(config) => Ok(dev_admin_signer(config)?.public_key().clone()),
        Err(_) => Err("ADMIN_MLDSA_PUBLIC_KEY_FILE: cannot be read".into()),
    }
}

/// A number from the configuration.
pub fn number(config: &Config, key: &str) -> Result<u32, String> {
    config
        .require(key)
        .map_err(message)?
        .parse()
        .map_err(|_| format!("{key}: not a number"))
}

/// The configuration's error text.
pub fn config_message(e: ConfigError) -> String {
    message(e)
}
