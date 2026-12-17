// SPDX-License-Identifier: MIT OR Apache-2.0

//! `devtool voter-config` and `devtool verifier-config`: the settings built into a **development** build of
//! the voter application (`apps/voter-web`: the administration's and e-Devlet's public keys, the addresses of
//! this machine's services) and of the verifier page (`apps/verifier-web`: the administration's public key,
//! ArLocal and Anvil). Public values only; the files are still not committed, because every `make keys-dev`
//! makes other keys.
//!
//! Outside development the owner writes this file from the published keys and addresses; a key that comes
//! from a seed on the build machine would be the wrong trust anchor.

use std::path::Path;

use serde_json::{Value, json};
use zkv_config::Config;

use crate::admin::Keys;

/// `http://127.0.0.1:<port>` of a port setting.
fn origin(config: &Config, port_key: &str) -> Result<String, String> {
    let port = config.port(port_key).map_err(|e| e.message().to_owned())?;
    Ok(format!("http://127.0.0.1:{port}"))
}

/// The voter application's file. Field names: `apps/voter-web/src/core/config.mjs`, which checks them.
/// `verifier` is the verifier page's address, for the voter's link.
pub fn content(
    config: &Config,
    keys: &Keys,
    max_delay_ms: Option<u32>,
    verifier: Option<&str>,
) -> Result<Value, String> {
    let origin = |port_key: &str| origin(config, port_key);
    let mut content = json!({
        "v": 1,
        "environment": "dev",
        "adminKey": keys.admin.public_key().to_base64(),
        "edevletKey": keys.edevlet.to_base64(),
        "services": {
            "edevlet": origin("EDEVLET_MOCK_PORT")?,
            "edevletAnon": origin("EDEVLET_ANON_PORT")?,
            "voting": origin("VOTING_SERVER_PORT")?,
            "relay": origin("RELAY_PORT")?,
        },
    });
    if let Some(ms) = max_delay_ms {
        content["maxDelayMs"] = ms.into();
    }
    if let Some(verifier) = verifier {
        content["verifier"] = verifier.into();
    }
    Ok(content)
}

/// The verifier page's file. Field names: `apps/verifier-web/src/core/config.mjs`. Only for the local
/// profiles: a real gateway and node are the owner's choice, and a node's address may hold an access key.
pub fn verifier_content(config: &Config, keys: &Keys) -> Result<Value, String> {
    if config.get("ARWEAVE_PROFILE") != Some("arlocal")
        || config.get("ETH_PROFILE") != Some("anvil")
    {
        return Err("verifier-config: only with ArLocal and Anvil".into());
    }
    Ok(json!({
        "v": 1,
        "adminKey": keys.admin.public_key().to_base64(),
        "gateway": origin(config, "ARLOCAL_PORT")?,
        "node": origin(config, "ANVIL_PORT")?,
    }))
}

/// Writes the voter application's file for `config`, which must be a development configuration.
pub fn write(
    config: &Config,
    out: &Path,
    max_delay_ms: Option<u32>,
    verifier: Option<&str>,
) -> Result<(), String> {
    development(config, "voter-config")?;
    save(
        out,
        &content(config, &Keys::load(config)?, max_delay_ms, verifier)?,
    )
}

/// Writes the verifier page's file for `config`, which must be a development configuration.
pub fn write_verifier(config: &Config, out: &Path) -> Result<(), String> {
    development(config, "verifier-config")?;
    save(out, &verifier_content(config, &Keys::load(config)?)?)
}

fn development(config: &Config, command: &str) -> Result<(), String> {
    if config.get("APP_ENV") == Some("dev") {
        Ok(())
    } else {
        Err(format!("{command}: only in development (APP_ENV=dev)"))
    }
}

fn save(out: &Path, content: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&content).map_err(|e| e.to_string())? + "\n";
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(out, text).map_err(|e| format!("{}: {e}", out.display()))
}
