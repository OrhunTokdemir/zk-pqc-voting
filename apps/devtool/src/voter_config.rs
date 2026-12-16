// SPDX-License-Identifier: MIT OR Apache-2.0

//! `devtool voter-config`: the settings built into a **development** build of the voter application
//! (`apps/voter-web`): the administration's and e-Devlet's public keys and the addresses of this
//! machine's services. Public values only; the file is still not committed, because every `make keys-dev`
//! makes other keys.
//!
//! Outside development the owner writes this file from the published keys and addresses; a key that comes
//! from a seed on the build machine would be the wrong trust anchor.

use std::path::Path;

use serde_json::{Value, json};
use zkv_config::Config;

use crate::admin::Keys;

/// The file's content. Field names: `apps/voter-web/src/core/config.mjs`, which checks them.
pub fn content(config: &Config, keys: &Keys, max_delay_ms: Option<u32>) -> Result<Value, String> {
    let origin = |port_key: &str| -> Result<String, String> {
        let port = config.port(port_key).map_err(|e| e.message().to_owned())?;
        Ok(format!("http://127.0.0.1:{port}"))
    };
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
    Ok(content)
}

/// Writes the file for `config`, which must be a development configuration.
pub fn write(config: &Config, out: &Path, max_delay_ms: Option<u32>) -> Result<(), String> {
    if config.get("APP_ENV") != Some("dev") {
        return Err("voter-config: only in development (APP_ENV=dev)".into());
    }
    let content = content(config, &Keys::load(config)?, max_delay_ms)?;
    let text = serde_json::to_string_pretty(&content).map_err(|e| e.to_string())? + "\n";
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(out, text).map_err(|e| format!("{}: {e}", out.display()))
}
