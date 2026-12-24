// SPDX-License-Identifier: MIT OR Apache-2.0

//! `devtool voter-config` and `devtool verifier-config`: the settings built into a **development** build of
//! the voter application (`apps/voter-web`: the administration's and e-Devlet's public keys, the addresses of
//! this machine's services) and of the verifier page (`apps/verifier-web`: the administration's public key,
//! and where the records are read: ArLocal, turbo-dev's gateway or Arweave's, Anvil or a public Sepolia node). Public values only; the files are still not committed, because every `make keys-dev`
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

/// turbo-dev's read gateway (services/arweave-writer/src/config.mjs, `PROFILES`).
const TURBO_DEV_GATEWAY: &str = "https://ar-io.dev";
/// The gateway of Arweave's main network, the one `scripts/e2e` gives the verifier.
const ARWEAVE_GATEWAY: &str = "https://arweave.net";
/// A public Sepolia node without an access key, the one `scripts/e2e` gives the verifier. Never
/// `SEPOLIA_RPC_URL`: that address may hold the owner's key, and this file goes to every visitor.
const PUBLIC_SEPOLIA_NODE: &str = "https://ethereum-sepolia-rpc.publicnode.com";

/// The verifier page's file. Field names: `apps/verifier-web/src/core/config.mjs`. For the networks a mock
/// election can use, whose public addresses are fixed here; Ethereum's main network is the owner's choice.
pub fn verifier_content(config: &Config, keys: &Keys) -> Result<Value, String> {
    let gateway = match config.get("ARWEAVE_PROFILE") {
        Some("arlocal") => origin(config, "ARLOCAL_PORT")?,
        Some("turbo-dev") => TURBO_DEV_GATEWAY.into(),
        Some("arweave-mainnet") => ARWEAVE_GATEWAY.into(),
        _ => return Err("verifier-config: unknown ARWEAVE_PROFILE".into()),
    };
    let node = match config.get("ETH_PROFILE") {
        Some("anvil") => origin(config, "ANVIL_PORT")?,
        Some("sepolia") => PUBLIC_SEPOLIA_NODE.into(),
        _ => return Err("verifier-config: only with Anvil or Sepolia".into()),
    };
    Ok(json!({
        "v": 1,
        "adminKey": keys.admin.public_key().to_base64(),
        "gateway": gateway,
        "node": node,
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

#[cfg(test)]
mod tests {
    use zkv_config::{DemoNetworks, Layer, load_layer};
    use zkv_pq_crypto::mldsa::{Seed, SigningKey};

    use super::*;

    fn keys() -> Keys {
        let key = |n: u8| SigningKey::from_seed(&Seed::from_bytes([n; 32])).unwrap();
        Keys {
            admin: key(1),
            edevlet: key(2).public_key().clone(),
            server: key(3).public_key().clone(),
        }
    }

    /// The addresses in the verifier's file for `layer`, with a `.env` that holds a provider's address with a key.
    fn sources(name: &str, layer: Layer, env: &str) -> Result<(String, String), String> {
        let root = std::env::temp_dir().join(format!("zkv-verifier-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join(".env.example"),
            "ETH_PROFILE=anvil\nARWEAVE_PROFILE=arlocal\nANVIL_PORT=8545\nARLOCAL_PORT=1984\n",
        )
        .unwrap();
        std::fs::write(root.join(".env"), env).unwrap();
        let config = load_layer(&root, layer).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        let content = verifier_content(&config, &keys())?;
        assert!(!content.to_string().contains("ACCESS-KEY"));
        let text = |k: &str| content[k].as_str().unwrap().to_owned();
        Ok((text("gateway"), text("node")))
    }

    #[test]
    fn the_verifier_reads_public_addresses_only() {
        let env = "SEPOLIA_RPC_URL=https://node.example/ACCESS-KEY\n";
        let local = ("http://127.0.0.1:1984", "http://127.0.0.1:8545");
        let live = (TURBO_DEV_GATEWAY, PUBLIC_SEPOLIA_NODE);
        for (name, layer, want) in [
            ("local", Layer::Local, local),
            (
                "sepolia",
                Layer::Demo(DemoNetworks::Sepolia),
                (local.0, live.1),
            ),
            (
                "turbo",
                Layer::Demo(DemoNetworks::TurboDev),
                (live.0, local.1),
            ),
            ("both", Layer::Demo(DemoNetworks::Both), live),
            (
                "permanent",
                Layer::Demo(DemoNetworks::Permanent),
                (ARWEAVE_GATEWAY, live.1),
            ),
        ] {
            let got = sources(name, layer, env).unwrap();
            assert_eq!((got.0.as_str(), got.1.as_str()), want, "{name}");
        }
        for (name, other) in [
            ("eth-main", "ETH_PROFILE=mainnet\n"),
            ("ar-unknown", "ARWEAVE_PROFILE=arweave\n"),
        ] {
            assert!(sources(name, Layer::Local, other).is_err(), "{name}");
        }
    }
}
