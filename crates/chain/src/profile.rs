// SPDX-License-Identifier: MIT OR Apache-2.0

//! Settings from the configuration and the network each profile points at (task.md §3.8,
//! docs/decisions.md "Faz 7").
//!
//! | profile | chain id | RPC | signer | pricing rules |
//! |---|---|---|---|---|
//! | `anvil` | 31337 | `ANVIL_RPC_URL`, loopback only | Anvil's public test key | `ANVIL_HARDFORK` |
//! | `sepolia` | 11155111 | `SEPOLIA_RPC_URL`, else a public endpoint (S7.1) | the key in `SEPOLIA_PRIVATE_KEY_FILE` | Amsterdam |
//! | `mainnet` | 1 | `MAINNET_RPC_URL` | keystore or Ledger, never a raw key | Osaka |
//! | `anvil-fork` | the forked chain's | a local Anvil, see [`crate::preview`] | Anvil's test key | the forked chain's |
//!
//! The Sepolia key is a file of its own (mode 0600; docs/decisions.md "Faz 13"), read only when a Sepolia
//! target is built; the configuration holds its path. The old `SEPOLIA_PRIVATE_KEY=` line of `.env` is no longer
//! read: while it is set, a Sepolia target is refused with the command that moves it (`make wallets-migrate`).

use std::path::PathBuf;

use alloy::primitives::Address;
use alloy::transports::http::reqwest::Url;
use zkv_core::profile::EthProfile;

use crate::Error;
use crate::secret::Secret;
use crate::units;

/// Used when `SEPOLIA_RPC_URL` is empty (S7.1): a public endpoint that needs no API key. It is rate
/// limited; a provider URL in `.env` is better for long runs.
pub const PUBLIC_SEPOLIA_RPC: &str = "https://ethereum-sepolia-rpc.publicnode.com";

pub const ANVIL_CHAIN_ID: u64 = 31_337;
pub const SEPOLIA_CHAIN_ID: u64 = 11_155_111;
pub const MAINNET_CHAIN_ID: u64 = 1;

/// The pricing rules a chain runs under, as far as writing data is concerned (docs/METRICS.md, "Zincir").
///
/// - **Osaka** (mainnet since December 2025): EIP-7825 caps a transaction at 2^24 gas; deployed code
///   costs 200 gas per byte. Two full SSTORE2 chunks (~5.4 M gas each) fit in one transaction.
/// - **Amsterdam** (Glamsterdam; Sepolia since 2026-10-06): EIP-8037 prices new state separately
///   ("state gas", not counted against the 2^24 cap): 1,530 gas per byte of code and 183,600 per new
///   contract. A full chunk costs ~37.8 M gas, so one chunk per transaction stays well inside a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fork {
    Osaka,
    Amsterdam,
}

impl Fork {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "osaka" => Some(Self::Osaka),
            "amsterdam" => Some(Self::Amsterdam),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Osaka => "osaka",
            Self::Amsterdam => "amsterdam",
        }
    }

    /// The rules a known public chain runs under today.
    pub fn of_chain(chain_id: u64) -> Option<Self> {
        match chain_id {
            SEPOLIA_CHAIN_ID => Some(Self::Amsterdam),
            MAINNET_CHAIN_ID => Some(Self::Osaka),
            _ => None,
        }
    }

    /// How many full SSTORE2 chunks one transaction carries.
    pub const fn chunks_per_tx(self) -> usize {
        match self {
            Self::Osaka => 2,
            Self::Amsterdam => 1,
        }
    }

    /// The highest gas limit a transaction may have (EIP-7825), when it applies to the whole limit.
    pub const fn tx_gas_cap(self) -> Option<u64> {
        match self {
            Self::Osaka => Some(1 << 24),
            Self::Amsterdam => None,
        }
    }
}

/// How the nullifier list is recorded (S7.2; both are in `NullifierRegistry`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NullifierMode {
    /// One storage slot per N_e: a contract can ask whether one was used (`isRecorded`).
    Slots,
    /// Ascending batches as events, with a SHA-256 chain over the whole list in storage.
    Batch,
}

impl NullifierMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "slots" => Some(Self::Slots),
            "batch" => Some(Self::Batch),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Slots => "slots",
            Self::Batch => "batch",
        }
    }
}

/// Who signs the transactions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signer {
    /// A raw private key: Anvil's public test key, or the Sepolia transaction wallet.
    Key(Secret),
    /// An encrypted keystore file (mainnet); its password is asked for on the terminal.
    Keystore(PathBuf),
    /// A Ledger hardware wallet (mainnet).
    Ledger,
}

/// The Ethereum part of the configuration. Built from `.env` (or `.env.ci`) by
/// [`Settings::from_config`]; tests build it from a map with [`Settings::from_lookup`].
#[derive(Clone, Debug)]
pub struct Settings {
    pub profile: EthProfile,
    /// Under CI only `anvil` may be used, whatever a command line says.
    pub ci: bool,
    pub anvil_rpc_url: String,
    pub anvil_private_key: Secret,
    pub anvil_hardfork: Fork,
    pub sepolia_rpc_url: Option<Secret>,
    /// `SEPOLIA_PRIVATE_KEY_FILE`: the file holding the Sepolia transaction wallet's key (`0x` + 64 hex), or
    /// `None` (reading works, writing is refused). [`Settings::from_config`] makes a relative path absolute.
    pub sepolia_key_file: Option<PathBuf>,
    /// The legacy `SEPOLIA_PRIVATE_KEY` line is still set in `.env`: a Sepolia target is refused.
    pub legacy_sepolia_key: bool,
    pub sepolia_budget_wei: u128,
    pub sepolia_max_fee_wei: u128,
    pub mainnet_rpc_url: Option<Secret>,
    pub mainnet_signer: Signer,
    /// 0 = mainnet is off.
    pub mainnet_budget_wei: u128,
    /// 0 = mainnet is off.
    pub mainnet_max_fee_wei: u128,
    /// The network the anvil-fork preview copies (empty: `SEPOLIA_RPC_URL`, then the public endpoint).
    pub fork_url: Option<Secret>,
    pub etherscan_api_key: Option<Secret>,
    pub nullifier_mode: NullifierMode,
    /// `NULLIFIER_REGISTRY_ADDRESS`, `PROOF_REGISTRY_ADDRESS`, `SSTORE2_STORE_ADDRESS`: optional
    /// overrides of `contracts/deployments/<chain id>.json`.
    pub address_overrides: AddressOverrides,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AddressOverrides {
    pub nullifier_registry: Option<Address>,
    pub proof_registry: Option<Address>,
    pub sstore2_store: Option<Address>,
}

/// Where one run goes: the resolved RPC, the chain the node must report, the rules, the signer.
#[derive(Clone, Debug)]
pub struct Target {
    pub profile: EthProfile,
    pub rpc_url: Secret,
    pub chain_id: u64,
    pub fork: Fork,
    /// `None` when no key is configured: reading works, writing is refused.
    pub signer: Option<Signer>,
}

fn config(msg: impl Into<String>) -> Error {
    Error::Config(msg.into())
}

impl Settings {
    /// Reads the settings with `get` (an empty value counts as unset).
    pub fn from_lookup(ci: bool, get: impl Fn(&str) -> Option<String>) -> Result<Self, Error> {
        let opt = |k: &str| get(k).filter(|v| !v.is_empty());
        let req = |k: &str| opt(k).ok_or_else(|| config(format!("{k} is not set")));
        let secret = |k: &str| opt(k).map(Secret::new);
        let amount = |k: &str, decimals: u32| -> Result<u128, Error> {
            units::parse(&req(k)?, decimals)
                .ok_or_else(|| config(format!("{k}: expected a decimal number")))
        };
        let address = |k: &str| -> Result<Option<Address>, Error> {
            opt(k)
                .map(|v| {
                    v.parse::<Address>()
                        .map_err(|_| config(format!("{k}: not an address")))
                })
                .transpose()
        };

        let profile = req("ETH_PROFILE")?
            .parse::<EthProfile>()
            .map_err(|e| config(format!("ETH_PROFILE: {e}")))?;
        let anvil_hardfork = Fork::parse(&req("ANVIL_HARDFORK")?)
            .ok_or_else(|| config("ANVIL_HARDFORK: expected osaka or amsterdam"))?;
        let mainnet_signer = match opt("MAINNET_SIGNER").as_deref() {
            Some("ledger") => Signer::Ledger,
            Some("keystore") | None => Signer::Keystore(PathBuf::from(
                opt("MAINNET_KEYSTORE_PATH").unwrap_or_default(),
            )),
            Some(_) => return Err(config("MAINNET_SIGNER: expected keystore or ledger")),
        };
        let nullifier_mode = match opt("NULLIFIER_MODE") {
            None => NullifierMode::Batch,
            Some(v) => NullifierMode::parse(&v)
                .ok_or_else(|| config("NULLIFIER_MODE: expected slots or batch"))?,
        };
        Ok(Self {
            profile,
            ci,
            anvil_rpc_url: req("ANVIL_RPC_URL")?,
            anvil_private_key: Secret::new(req("ANVIL_PRIVATE_KEY")?),
            anvil_hardfork,
            sepolia_rpc_url: secret("SEPOLIA_RPC_URL"),
            sepolia_key_file: opt("SEPOLIA_PRIVATE_KEY_FILE").map(PathBuf::from),
            legacy_sepolia_key: opt("SEPOLIA_PRIVATE_KEY").is_some(),
            sepolia_budget_wei: amount("SEPOLIA_BUDGET_ETH", units::ETH)?,
            sepolia_max_fee_wei: amount("SEPOLIA_MAX_GAS_GWEI", units::GWEI)?,
            mainnet_rpc_url: secret("MAINNET_RPC_URL"),
            mainnet_signer,
            mainnet_budget_wei: amount("MAINNET_BUDGET_ETH", units::ETH)?,
            mainnet_max_fee_wei: amount("MAINNET_MAX_GAS_GWEI", units::GWEI)?,
            fork_url: secret("ETH_FORK_URL"),
            etherscan_api_key: secret("ETHERSCAN_API_KEY"),
            nullifier_mode,
            address_overrides: AddressOverrides {
                nullifier_registry: address("NULLIFIER_REGISTRY_ADDRESS")?,
                proof_registry: address("PROOF_REGISTRY_ADDRESS")?,
                sstore2_store: address("SSTORE2_STORE_ADDRESS")?,
            },
        })
    }

    /// From the repository configuration (`.env`, or `.env.ci` under CI).
    pub fn from_config(c: &zkv_config::Config) -> Result<Self, Error> {
        let mut s = Self::from_lookup(zkv_config::is_ci(), |k| c.get(k).map(str::to_owned))?;
        // Relative paths in the configuration are relative to the repository root (`Config::path`).
        s.sepolia_key_file = s.sepolia_key_file.map(|p| c.root().join(p));
        Ok(s)
    }

    /// The network of the configured profile for a program that only reads (the admin API): the same RPC and
    /// contract addresses, and no signing key. The keys are not even looked up.
    pub fn reading(
        ci: bool,
        get: impl Fn(&str) -> Option<String>,
    ) -> Result<(Target, AddressOverrides), Error> {
        let settings = Self::from_lookup(ci, |key| match key {
            // A required key; this is not one, and it is dropped below.
            "ANVIL_PRIVATE_KEY" => Some("not looked up".into()),
            "SEPOLIA_PRIVATE_KEY" | "SEPOLIA_PRIVATE_KEY_FILE" | "ETHERSCAN_API_KEY" => None,
            _ => get(key),
        })?;
        let target = settings.target(settings.profile)?;
        Ok((
            Target {
                signer: None,
                ..target
            },
            settings.address_overrides,
        ))
    }

    /// The network `profile` points at. `anvil-fork` has no target of its own: it is a local Anvil that
    /// [`crate::preview`] starts.
    pub fn target(&self, profile: EthProfile) -> Result<Target, Error> {
        if self.ci && profile != EthProfile::Anvil {
            return Err(Error::Refused(format!(
                "CI: only anvil may be used, not {}",
                profile.as_str()
            )));
        }
        match profile {
            EthProfile::Anvil => {
                if !is_loopback_http(&self.anvil_rpc_url) {
                    return Err(config("ANVIL_RPC_URL must be a plain-HTTP loopback URL"));
                }
                Ok(Target {
                    profile,
                    rpc_url: Secret::new(self.anvil_rpc_url.clone()),
                    chain_id: ANVIL_CHAIN_ID,
                    fork: self.anvil_hardfork,
                    signer: Some(Signer::Key(self.anvil_private_key.clone())),
                })
            }
            EthProfile::Sepolia => Ok(Target {
                profile,
                rpc_url: self
                    .sepolia_rpc_url
                    .clone()
                    .unwrap_or_else(|| Secret::new(PUBLIC_SEPOLIA_RPC)),
                chain_id: SEPOLIA_CHAIN_ID,
                fork: Fork::Amsterdam,
                signer: self.sepolia_signer()?,
            }),
            EthProfile::Mainnet => Ok(Target {
                profile,
                rpc_url: self
                    .mainnet_rpc_url
                    .clone()
                    .ok_or_else(|| config("MAINNET_RPC_URL is not set"))?,
                chain_id: MAINNET_CHAIN_ID,
                fork: Fork::Osaka,
                signer: Some(self.mainnet_signer.clone()),
            }),
            EthProfile::AnvilFork => Err(config(
                "anvil-fork is a preview: use the preview command, which starts its own local Anvil",
            )),
        }
    }

    /// The Sepolia signer: the key read from [`Self::sepolia_key_file`], or `None` when no file is configured.
    /// Refused while the legacy `.env` line is set, so a key left in `.env` is noticed rather than ignored.
    fn sepolia_signer(&self) -> Result<Option<Signer>, Error> {
        const KEY: &str = "SEPOLIA_PRIVATE_KEY_FILE";
        if self.legacy_sepolia_key {
            return Err(config(
                "SEPOLIA_PRIVATE_KEY is set in .env, but .env no longer holds wallet keys: run make \
                 wallets-migrate (moves it to a 0600 file and sets SEPOLIA_PRIVATE_KEY_FILE)",
            ));
        }
        let Some(path) = &self.sepolia_key_file else {
            return Ok(None);
        };
        // The mode check (0600) and the value-free messages are the configuration loader's.
        let bytes = zkv_config::read_secret_file(path, KEY).map_err(|e| config(e.message()))?;
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| config(format!("{KEY}: the file is not text")))?
            .trim();
        let hex = text.strip_prefix("0x").unwrap_or("");
        if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(config(format!(
                "{KEY}: invalid format (expected 0x + 64 hex characters)"
            )));
        }
        Ok(Some(Signer::Key(Secret::new(text))))
    }

    /// The URL the anvil-fork preview copies: `ETH_FORK_URL`, else `SEPOLIA_RPC_URL`, else the public
    /// Sepolia endpoint.
    pub fn fork_source(&self) -> Secret {
        self.fork_url
            .clone()
            .or_else(|| self.sepolia_rpc_url.clone())
            .unwrap_or_else(|| Secret::new(PUBLIC_SEPOLIA_RPC))
    }
}

/// `http://` to 127.0.0.1, localhost or ::1 (Anvil has no TLS; nothing else may be called `anvil`).
pub fn is_loopback_http(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| {
        u.scheme() == "http"
            && matches!(
                u.host_str(),
                Some("127.0.0.1") | Some("localhost") | Some("[::1]")
            )
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Anvil's public test key #0 (not a secret; see .env.example).
    pub const ANVIL_KEY: &str =
        "0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80";

    /// The .env.example defaults, with overrides.
    pub fn settings(over: &[(&str, &str)], ci: bool) -> Result<Settings, Error> {
        let mut m: BTreeMap<String, String> = [
            ("ETH_PROFILE", "anvil"),
            ("ANVIL_RPC_URL", "http://127.0.0.1:8545"),
            ("ANVIL_PRIVATE_KEY", ANVIL_KEY),
            ("ANVIL_HARDFORK", "osaka"),
            ("SEPOLIA_BUDGET_ETH", "0.1"),
            ("SEPOLIA_MAX_GAS_GWEI", "10"),
            ("MAINNET_SIGNER", "keystore"),
            ("MAINNET_BUDGET_ETH", "0"),
            ("MAINNET_MAX_GAS_GWEI", "0"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        for (k, v) in over {
            m.insert((*k).to_owned(), (*v).to_owned());
        }
        Settings::from_lookup(ci, |k| m.get(k).cloned())
    }

    #[test]
    fn anvil_needs_a_loopback_url() {
        let s = settings(&[], false).unwrap();
        let t = s.target(EthProfile::Anvil).unwrap();
        assert_eq!(t.chain_id, ANVIL_CHAIN_ID);
        assert_eq!(t.fork, Fork::Osaka);
        for bad in [
            "http://10.0.0.5:8545",
            "https://127.0.0.1:8545",
            "http://anvil.example:8545",
        ] {
            let s = settings(&[("ANVIL_RPC_URL", bad)], false).unwrap();
            assert!(s.target(EthProfile::Anvil).is_err(), "{bad}");
        }
    }

    #[test]
    fn sepolia_falls_back_to_the_public_endpoint_and_amsterdam_rules() {
        let s = settings(&[], false).unwrap();
        let t = s.target(EthProfile::Sepolia).unwrap();
        assert_eq!(t.rpc_url.expose(), PUBLIC_SEPOLIA_RPC);
        assert_eq!(t.fork, Fork::Amsterdam);
        assert!(t.signer.is_none()); // read-only without a key
        assert_eq!(s.sepolia_budget_wei, 100_000_000_000_000_000);
        assert_eq!(s.sepolia_max_fee_wei, 10_000_000_000);
    }

    #[test]
    fn mainnet_never_takes_a_raw_key() {
        let s = settings(&[("MAINNET_RPC_URL", "https://rpc.example.invalid")], false).unwrap();
        let t = s.target(EthProfile::Mainnet).unwrap();
        assert!(matches!(t.signer, Some(Signer::Keystore(_))));
        let s = settings(&[("MAINNET_SIGNER", "private-key")], false);
        assert!(s.is_err());
        let s = settings(&[], false).unwrap();
        assert!(s.target(EthProfile::Mainnet).is_err()); // no RPC configured
    }

    #[test]
    fn a_reader_gets_no_signing_key() {
        let get = |profile: &'static str| {
            move |key: &str| match key {
                "ETH_PROFILE" => Some(profile.to_owned()),
                "ANVIL_PRIVATE_KEY"
                | "SEPOLIA_PRIVATE_KEY"
                | "SEPOLIA_PRIVATE_KEY_FILE"
                | "ETHERSCAN_API_KEY" => {
                    panic!("{key} was looked up")
                }
                "ANVIL_RPC_URL" => Some("http://127.0.0.1:8545".into()),
                "ANVIL_HARDFORK" => Some("osaka".into()),
                "SEPOLIA_BUDGET_ETH" | "SEPOLIA_MAX_GAS_GWEI" => Some("1".into()),
                "MAINNET_BUDGET_ETH" | "MAINNET_MAX_GAS_GWEI" => Some("0".into()),
                _ => None,
            }
        };
        for (profile, chain_id) in [("anvil", ANVIL_CHAIN_ID), ("sepolia", SEPOLIA_CHAIN_ID)] {
            let (target, _) = Settings::reading(false, get(profile)).unwrap();
            assert_eq!(target.chain_id, chain_id);
            assert!(target.signer.is_none());
            assert!(target.key_address().unwrap().is_none());
        }
    }

    #[test]
    fn ci_cannot_leave_anvil() {
        let s = settings(&[], true).unwrap();
        assert!(s.target(EthProfile::Anvil).is_ok());
        for p in [
            EthProfile::Sepolia,
            EthProfile::Mainnet,
            EthProfile::AnvilFork,
        ] {
            assert!(matches!(s.target(p), Err(Error::Refused(_))), "{p:?}");
        }
    }

    #[test]
    fn bad_values_are_refused() {
        assert!(settings(&[("ANVIL_HARDFORK", "prague")], false).is_err());
        assert!(settings(&[("SEPOLIA_BUDGET_ETH", "lots")], false).is_err());
        assert!(settings(&[("NULLIFIER_MODE", "both")], false).is_err());
        assert!(settings(&[("PROOF_REGISTRY_ADDRESS", "0x12")], false).is_err());
        let s = settings(&[("NULLIFIER_MODE", "slots")], false).unwrap();
        assert_eq!(s.nullifier_mode, NullifierMode::Slots);
    }

    /// A temporary directory removed on drop.
    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("zkv-chain-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        /// Writes `text` to `name` with `mode`; returns the path as text.
        fn file(&self, name: &str, text: &str, mode: u32) -> String {
            use std::os::unix::fs::PermissionsExt as _;
            let p = self.0.join(name);
            std::fs::write(&p, text).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
            p.to_str().unwrap().to_owned()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    // The Sepolia key comes from its own 0600 file (docs/decisions.md "Faz 13"); Anvil's PUBLIC key #0 stands in
    // for a real one. No message may carry the file's content.
    #[cfg(unix)]
    #[test]
    fn the_sepolia_key_is_read_from_its_file() {
        let dir = TempDir::new("sepolia-key");
        let good = dir.file("good", &format!("{ANVIL_KEY}\n"), 0o600);
        let s = settings(&[("SEPOLIA_PRIVATE_KEY_FILE", &good)], false).unwrap();
        let t = s.target(EthProfile::Sepolia).unwrap();
        match t.signer {
            Some(Signer::Key(k)) => assert_eq!(k.expose(), ANVIL_KEY), // the newline is trimmed
            other => panic!("expected a key signer, got {other:?}"),
        }
        let msg = |path: &str| {
            let s = settings(&[("SEPOLIA_PRIVATE_KEY_FILE", path)], false).unwrap();
            let e = s.target(EthProfile::Sepolia).unwrap_err().to_string();
            assert!(
                !e.contains(&ANVIL_KEY[2..20]),
                "a message carries the key: {e}"
            );
            e
        };
        assert!(msg(&dir.file("open", ANVIL_KEY, 0o644)).contains("chmod 600"));
        assert!(msg(&dir.file("short", &ANVIL_KEY[..40], 0o600)).contains("invalid format"));
        assert!(msg(&dir.file("nohex", &ANVIL_KEY[2..], 0o600)).contains("invalid format"));
        assert!(msg(dir.0.join("missing").to_str().unwrap()).contains("cannot be read"));
        // Anvil runs never read the file, so a broken one does not stop them.
        let s = settings(&[("SEPOLIA_PRIVATE_KEY_FILE", "/nonexistent")], false).unwrap();
        assert!(s.target(EthProfile::Anvil).is_ok());
    }

    #[test]
    fn a_legacy_env_line_is_refused_for_sepolia_only() {
        let s = settings(&[("SEPOLIA_PRIVATE_KEY", ANVIL_KEY)], false).unwrap();
        let e = s.target(EthProfile::Sepolia).unwrap_err().to_string();
        assert!(e.contains("make wallets-migrate"), "{e}");
        assert!(!e.contains(&ANVIL_KEY[2..20]));
        assert!(s.target(EthProfile::Anvil).is_ok());
    }
}
