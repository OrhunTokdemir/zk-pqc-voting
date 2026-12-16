// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reading a service's network settings and ML-DSA keys from the configuration (crates/config:
//! `.env.example` defaults overlaid by `.env`). Errors name the key, never a value; secret files are read
//! with the 0600 check and never printed.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use zkv_config::{Config, ConfigError};
use zkv_pq_crypto::mldsa::{PublicKey, Seed, SigningKey};

use crate::client::{Client, Endpoint, Scheme, client_config};
use crate::{Resumption, ServeOptions};

/// A configuration error's text.
pub fn message(e: ConfigError) -> String {
    e.message().to_owned()
}

/// `APP_ENV=dev`: the only profile with development shortcuts (direct access, derived admin key, …).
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

/// A number from the configuration.
pub fn number<T: std::str::FromStr>(config: &Config, key: &str) -> Result<T, String> {
    config
        .require(key)
        .map_err(message)?
        .parse()
        .map_err(|_| format!("{key}: not a number"))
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

/// How a listener serves: TLS if a certificate is configured (required off loopback, [`crate::bind`]).
pub fn serve_options(
    config: &Config,
    cert_key: &str,
    key_key: &str,
    resumption: Resumption,
    keep_alive: bool,
) -> Result<ServeOptions, String> {
    let tls = match (config.get(cert_key), config.get(key_key)) {
        (None, None) => None,
        (Some(_), Some(_)) => {
            let cert = std::fs::read(config.path(cert_key).map_err(message)?)
                .map_err(|_| format!("{cert_key}: cannot be read"))?;
            let key = config.read_secret_file(key_key).map_err(message)?;
            Some(crate::server_config(&cert, &key, resumption).map_err(|e| e.to_string())?)
        }
        _ => return Err(format!("set both {cert_key} and {key_key}, or neither")),
    };
    Ok(ServeOptions { tls, keep_alive })
}

/// A client for the service at `url_key`: plain HTTP to loopback only, otherwise TLS trusting the
/// certificate authority at `ca_key`.
pub fn upstream(
    config: &Config,
    url_key: &str,
    ca_key: &str,
    timeout: Duration,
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
    Client::new(endpoint, tls, timeout, max_body).map_err(|e| format!("{url_key}: {e}"))
}

/// The ML-DSA-65 key whose 32-byte seed (FIPS 204 ξ) is in the file named by `seed_key`.
pub fn signing_key(config: &Config, seed_key: &str) -> Result<SigningKey, String> {
    let bytes = config.read_secret_file(seed_key).map_err(message)?;
    let seed = Seed::from_slice(&bytes).map_err(|_| format!("{seed_key}: not a 32-byte seed"))?;
    SigningKey::from_seed(&seed).map_err(|_| format!("{seed_key}: unusable seed"))
}

/// The ML-DSA-65 public key in the file named by `file_key`: raw 1952 bytes or base64 text. In development,
/// if the file does not exist, it is derived from the development seed at `dev_seed_key` (`make keys-dev`).
pub fn public_key(
    config: &Config,
    file_key: &str,
    dev_seed_key: &str,
) -> Result<PublicKey, String> {
    match std::fs::read(config.path(file_key).map_err(message)?) {
        Ok(bytes) => PublicKey::from_slice(&bytes)
            .or_else(|_| PublicKey::from_base64(String::from_utf8_lossy(&bytes).trim()))
            .map_err(|_| format!("{file_key}: not an ML-DSA-65 public key")),
        Err(_) if is_dev(config) => Ok(signing_key(config, dev_seed_key)?.public_key().clone()),
        Err(_) => Err(format!("{file_key}: cannot be read")),
    }
}

/// The administration's public key, which every service trusts on its own (never one from a request).
pub fn admin_key(config: &Config) -> Result<PublicKey, String> {
    public_key(
        config,
        "ADMIN_MLDSA_PUBLIC_KEY_FILE",
        "DEV_ADMIN_MLDSA_SEED_FILE",
    )
}

/// The voting server's public key (it signs the receipts).
pub fn server_key(config: &Config) -> Result<PublicKey, String> {
    public_key(
        config,
        "SERVER_MLDSA_PUBLIC_KEY_FILE",
        "SERVER_MLDSA_SEED_FILE",
    )
}

/// e-Devlet's public key (it signs registrations, permits and the eligibility root).
pub fn edevlet_key(config: &Config) -> Result<PublicKey, String> {
    public_key(
        config,
        "EDEVLET_MLDSA_PUBLIC_KEY_FILE",
        "EDEVLET_MLDSA_SEED_FILE",
    )
}
