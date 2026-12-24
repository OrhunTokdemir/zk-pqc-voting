// SPDX-License-Identifier: MIT OR Apache-2.0

//! Configuration loader for the Rust services, with the rules of `scripts/lib/envfile.mjs`
//! (both are tested against `scripts/test/fixtures/envfile/cases.json`):
//!
//! - `KEY=value`, `export KEY=value`, values in single or double quotes (no escapes, no expansion);
//!   a key given twice is an error.
//! - `.env.example` supplies the defaults and the schema: a comment block containing `[SIR]` marks
//!   the keys right after it as secret; `*_FILE` and `*_PATH` keys hold paths.
//! - Which file overlays the defaults (the *layer*):
//!   - `ZKV_CONFIG=e2e`: `.env.e2e`, the committed, public settings of the end-to-end test (`make e2e`),
//!     locally and in CI alike;
//!   - `ZKV_CONFIG=demo-sepolia`, `demo-turbo-dev`, `demo-sepolia-turbo-dev` or `demo-sepolia-arweave-mainnet`:
//!     `.env` with the networks the person chose on the page of `make demo` ([`DemoNetworks`]); the file's own
//!     network lines do not count, and no name leads to Ethereum's main network. Never in CI;
//!   - otherwise in CI (`CI=true` or `GITHUB_ACTIONS=true`): `.env.ci`;
//!   - otherwise `.env`, when it exists.
//!
//!   Any other `ZKV_CONFIG` value is an error. With `.env.ci` and `.env.e2e` the `.env` file is never
//!   opened and only the `anvil` and `arlocal` profiles are accepted.
//! - Error messages carry the file, line and key, never a value; `Debug` prints no value either.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use zeroize::Zeroizing;
use zkv_core::profile::{ArweaveProfile, EthProfile};

/// A configuration error. The message never contains a configuration value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ConfigError(String);

impl ConfigError {
    fn new(msg: impl Into<String>) -> Self {
        Self(msg.into())
    }

    pub fn message(&self) -> &str {
        &self.0
    }
}

type Result<T> = std::result::Result<T, ConfigError>;

/// True under CI (GitHub Actions sets both variables).
pub fn is_ci() -> bool {
    is_ci_with(|k| std::env::var(k).ok())
}

pub fn is_ci_with(get: impl Fn(&str) -> Option<String>) -> bool {
    get("CI").as_deref() == Some("true") || get("GITHUB_ACTIONS").as_deref() == Some("true")
}

/// Which file overlays the `.env.example` defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// `.env`, when it exists (a developer's own settings, secrets included).
    Local,
    /// `.env.ci`: CI's public settings.
    Ci,
    /// `.env.e2e`: the end-to-end test's public settings (`ZKV_CONFIG=e2e`).
    E2e,
    /// `.env` with the live networks chosen on the page of `make demo`.
    Demo(DemoNetworks),
}

/// The live networks of a mock election (`make demo`). The list is closed: Ethereum's main network cannot be
/// named, and Arweave's only by [`Self::Permanent`], whatever `.env` says. `scripts/lib/envfile.mjs` has the
/// same list (shared test cases).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemoNetworks {
    /// The result goes to Sepolia, the items to ArLocal.
    Sepolia,
    /// The result goes to Anvil, the items to turbo-dev.
    TurboDev,
    /// The result goes to Sepolia, the items to turbo-dev.
    Both,
    /// The result goes to Sepolia, the items to Arweave's main network, for good (the owner's decision of
    /// 2026-12-24). The page asks before anything is sent.
    Permanent,
}

impl DemoNetworks {
    /// The networks of a `ZKV_CONFIG` value.
    fn named(name: &str) -> Option<Self> {
        match name {
            "demo-sepolia" => Some(Self::Sepolia),
            "demo-turbo-dev" => Some(Self::TurboDev),
            "demo-sepolia-turbo-dev" => Some(Self::Both),
            "demo-sepolia-arweave-mainnet" => Some(Self::Permanent),
            _ => None,
        }
    }

    /// The settings that replace those of `.env`. The database schema is the demo's own, so a run never
    /// resets the data of `make e2e-sepolia`; the empty gateway means the profile's default.
    /// `ARWEAVE_MAINNET_MAX_AR` is the switch of Arweave's main network, not an amount: the page's own question
    /// takes its place there, and every other choice keeps it off.
    const fn settings(self) -> [(&'static str, &'static str); 6] {
        let eth = match self {
            Self::Sepolia | Self::Both | Self::Permanent => "sepolia",
            Self::TurboDev => "anvil",
        };
        let arweave = match self {
            Self::TurboDev | Self::Both => "turbo-dev",
            Self::Sepolia => "arlocal",
            Self::Permanent => "arweave-mainnet",
        };
        let permanent = match self {
            Self::Permanent => "0.01",
            Self::Sepolia | Self::TurboDev | Self::Both => "0",
        };
        [
            ("ETH_PROFILE", eth),
            ("ARWEAVE_PROFILE", arweave),
            ("ARWEAVE_GATEWAY_URL", ""),
            ("VOTING_DB_SCHEMA", "demo"),
            ("EDEVLET_DB_SCHEMA", "demo"),
            ("ARWEAVE_MAINNET_MAX_AR", permanent),
        ]
    }
}

impl Layer {
    /// The overlay file.
    pub const fn source(self) -> Source {
        match self {
            Self::Local | Self::Demo(_) => Source::Env,
            Self::Ci => Source::EnvCi,
            Self::E2e => Source::EnvE2e,
        }
    }

    /// True for the committed, public layers: `.env` is never opened and only the local profiles
    /// (`anvil`, `arlocal`) are accepted.
    pub const fn locked(self) -> bool {
        matches!(self, Self::Ci | Self::E2e)
    }

    /// Prefix of this layer's error messages.
    const fn label(self) -> &'static str {
        match self {
            Self::Local => "",
            Self::Ci => "CI",
            Self::E2e => "e2e",
            Self::Demo(_) => "demo",
        }
    }
}

/// The layer the process environment selects (see the module documentation).
pub fn layer() -> Result<Layer> {
    layer_with(|k| std::env::var(k).ok())
}

/// [`layer`] with an explicit environment lookup (for tests).
pub fn layer_with(get: impl Fn(&str) -> Option<String>) -> Result<Layer> {
    match get("ZKV_CONFIG").as_deref() {
        Some("e2e") => Ok(Layer::E2e),
        Some(v) if !v.is_empty() => match DemoNetworks::named(v) {
            Some(_) if is_ci_with(&get) => Err(ConfigError::new(
                "ZKV_CONFIG: the demo's live networks are never used in CI",
            )),
            Some(networks) => Ok(Layer::Demo(networks)),
            // The value is not echoed: an error message never carries a value.
            None => Err(ConfigError::new(
                "ZKV_CONFIG: unknown layer ('e2e' or one of the demo's)",
            )),
        },
        _ if is_ci_with(&get) => Ok(Layer::Ci),
        _ => Ok(Layer::Local),
    }
}

/// One line of an env file.
#[derive(Clone, PartialEq, Eq)]
pub enum Token {
    Blank,
    Comment(String),
    Pair {
        key: String,
        value: Value,
        line: usize,
    },
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blank => f.write_str("Blank"),
            Self::Comment(c) => write!(f, "Comment({c:?})"),
            Self::Pair { key, line, .. } => write!(f, "Pair({key}, line {line})"),
        }
    }
}

/// A configuration value: zeroized on drop, never printed by `Debug`.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Value(Zeroizing<String>);

impl Value {
    fn new(s: &str) -> Self {
        Self(Zeroizing::new(s.to_owned()))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Value(..)")
    }
}

fn is_key(k: &str) -> bool {
    let mut b = k.bytes();
    b.next().is_some_and(|c| c.is_ascii_uppercase())
        && b.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
}

/// Splits env-file text into tokens (see the module documentation for the syntax).
pub fn tokenize(text: &str, file_name: &str) -> Result<Vec<Token>> {
    let mut out = Vec::new();
    for (i, raw) in text.split('\n').enumerate() {
        let n = i + 1;
        let line = raw.strip_suffix('\r').unwrap_or(raw).trim();
        if line.is_empty() {
            out.push(Token::Blank);
            continue;
        }
        if let Some(c) = line.strip_prefix('#') {
            out.push(Token::Comment(c.trim().to_owned()));
            continue;
        }
        let body = line.strip_prefix("export ").map_or(line, str::trim_start);
        let (key, rest) = match body.find('=') {
            Some(eq) if eq > 0 => (body[..eq].trim(), &body[eq + 1..]),
            _ => ("", ""),
        };
        if !is_key(key) {
            return Err(ConfigError::new(format!(
                "{file_name}:{n}: not a KEY=value line"
            )));
        }
        let mut value = rest.trim();
        let quote = value.chars().next().filter(|c| *c == '"' || *c == '\'');
        if let Some(q) = quote {
            if value.len() >= 2 && value.ends_with(q) {
                value = &value[1..value.len() - 1];
            } else {
                return Err(ConfigError::new(format!(
                    "{file_name}:{n}: {key}: unterminated quote"
                )));
            }
        }
        out.push(Token::Pair {
            key: key.to_owned(),
            value: Value::new(value),
            line: n,
        });
    }
    Ok(out)
}

/// KEY → value. A key given twice is an error.
pub fn parse_env(text: &str, file_name: &str) -> Result<BTreeMap<String, Value>> {
    let mut map = BTreeMap::new();
    for t in tokenize(text, file_name)? {
        if let Token::Pair { key, value, line } = t {
            if map.contains_key(&key) {
                return Err(ConfigError::new(format!(
                    "{file_name}:{line}: {key} is defined more than once"
                )));
            }
            map.insert(key, value);
        }
    }
    Ok(map)
}

/// What `.env.example` says about a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyInfo {
    /// Default value (empty for every real secret).
    pub example: Value,
    /// Follows a `[SIR]` comment block.
    pub marked: bool,
    /// Marked and empty in the example: a secret the user enters.
    pub secret: bool,
    /// The value is a path (`*_FILE`, `*_PATH`).
    pub file: bool,
    /// The file's content is secret (`*_FILE` not ending in `.pub`).
    pub secret_file: bool,
}

/// Reads the schema from `.env.example` text.
pub fn parse_schema(example: &str) -> Result<BTreeMap<String, KeyInfo>> {
    let mut schema = BTreeMap::new();
    let mut block_has_sir = false;
    let mut prev_comment = false;
    for t in tokenize(example, ".env.example")? {
        match t {
            Token::Blank => {
                block_has_sir = false;
                prev_comment = false;
            }
            Token::Comment(text) => {
                if !prev_comment {
                    block_has_sir = false;
                }
                if text.contains("[SIR]") {
                    block_has_sir = true;
                }
                prev_comment = true;
            }
            Token::Pair { key, value, .. } => {
                let file = key.ends_with("_FILE") || key.ends_with("_PATH");
                let info = KeyInfo {
                    marked: block_has_sir,
                    secret: block_has_sir && value.expose().is_empty(),
                    file,
                    secret_file: key.ends_with("_FILE") && !value.expose().ends_with(".pub"),
                    example: value,
                };
                schema.insert(key, info);
                prev_comment = false;
            }
        }
    }
    Ok(schema)
}

/// Which file supplied the values over the defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Example,
    Env,
    EnvCi,
    EnvE2e,
}

impl Source {
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Example => ".env.example",
            Self::Env => ".env",
            Self::EnvCi => ".env.ci",
            Self::EnvE2e => ".env.e2e",
        }
    }
}

/// Loaded configuration. `Debug` lists the keys only.
#[derive(Clone)]
pub struct Config {
    root: PathBuf,
    source: Source,
    values: BTreeMap<String, Value>,
    schema: BTreeMap<String, KeyInfo>,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("root", &self.root)
            .field("source", &self.source)
            .field("keys", &self.values.keys().collect::<Vec<_>>())
            .finish()
    }
}

fn read_text(path: &Path, name: &str) -> Result<String> {
    std::fs::read_to_string(path)
        .map_err(|e| ConfigError::new(format!("{name}: cannot be read ({})", e.kind())))
}

/// Loads the configuration from `root`, the layer chosen by the environment ([`layer`]).
pub fn load(root: impl AsRef<Path>) -> Result<Config> {
    load_layer(root, layer()?)
}

/// Loads the configuration from `root`; `ci` selects `.env.ci` and the profile lock.
pub fn load_with(root: impl AsRef<Path>, ci: bool) -> Result<Config> {
    load_layer(root, if ci { Layer::Ci } else { Layer::Local })
}

/// Loads the configuration from `root` with the given overlay layer.
pub fn load_layer(root: impl AsRef<Path>, layer: Layer) -> Result<Config> {
    let root = root.as_ref().to_path_buf();
    let schema = parse_schema(&read_text(&root.join(".env.example"), ".env.example")?)?;
    let mut values: BTreeMap<String, Value> = schema
        .iter()
        .map(|(k, s)| (k.clone(), s.example.clone()))
        .collect();
    let mut source = Source::Example;
    let overlay = layer.source();
    let overlay_path = root.join(overlay.file_name());
    if overlay_path.exists() {
        let text = Zeroizing::new(read_text(&overlay_path, overlay.file_name())?);
        values.extend(parse_env(&text, overlay.file_name())?);
        source = overlay;
    } else if layer.locked() {
        return Err(ConfigError::new(format!(
            "{}: {} is missing",
            layer.label(),
            overlay.file_name()
        )));
    }
    if layer.locked() {
        for (key, allowed) in [("ETH_PROFILE", "anvil"), ("ARWEAVE_PROFILE", "arlocal")] {
            if values.get(key).map(Value::expose) != Some(allowed) {
                return Err(ConfigError::new(format!(
                    "{}: {key} may only be '{allowed}'",
                    layer.label()
                )));
            }
        }
    }
    // After the file: what the person chose on the page wins.
    if let Layer::Demo(networks) = layer {
        for (key, value) in networks.settings() {
            values.insert(key.to_owned(), Value::new(value));
        }
    }
    Ok(Config {
        root,
        source,
        values,
        schema,
    })
}

impl Config {
    pub fn source(&self) -> Source {
        self.source
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn schema(&self) -> &BTreeMap<String, KeyInfo> {
        &self.schema
    }

    /// The value of `key`, if set (an empty value counts as unset).
    pub fn get(&self, key: &str) -> Option<&str> {
        self.values
            .get(key)
            .map(Value::expose)
            .filter(|v| !v.is_empty())
    }

    pub fn require(&self, key: &str) -> Result<&str> {
        self.get(key)
            .ok_or_else(|| ConfigError::new(format!("{key} is not set")))
    }

    pub fn eth_profile(&self) -> Result<EthProfile> {
        self.require("ETH_PROFILE")?
            .parse()
            .map_err(|e| ConfigError::new(format!("ETH_PROFILE: {e}")))
    }

    pub fn arweave_profile(&self) -> Result<ArweaveProfile> {
        self.require("ARWEAVE_PROFILE")?
            .parse()
            .map_err(|e| ConfigError::new(format!("ARWEAVE_PROFILE: {e}")))
    }

    pub fn port(&self, key: &str) -> Result<u16> {
        match self.require(key)?.parse::<u16>() {
            Ok(p) if p > 0 => Ok(p),
            _ => Err(ConfigError::new(format!(
                "{key}: not a port number (1-65535)"
            ))),
        }
    }

    /// Path in a `*_FILE` / `*_PATH` key, relative paths taken from the repository root.
    pub fn path(&self, key: &str) -> Result<PathBuf> {
        if !(key.ends_with("_FILE") || key.ends_with("_PATH")) {
            return Err(ConfigError::new(format!("{key}: not a path key")));
        }
        Ok(self.root.join(self.require(key)?))
    }

    /// Content of the secret file named by `key`. On Unix the file must not be accessible to group
    /// or others (`chmod 600`).
    pub fn read_secret_file(&self, key: &str) -> Result<Zeroizing<Vec<u8>>> {
        read_secret_file(&self.path(key)?, key)
    }
}

/// Reads a secret file; `label` names it in errors (the content never appears in one).
pub fn read_secret_file(path: &Path, label: &str) -> Result<Zeroizing<Vec<u8>>> {
    let meta = std::fs::metadata(path)
        .map_err(|e| ConfigError::new(format!("{label}: cannot be read ({})", e.kind())))?;
    if !meta.is_file() {
        return Err(ConfigError::new(format!("{label}: not a regular file")));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(ConfigError::new(format!(
                "{label}: readable by group or others; run chmod 600 on it"
            )));
        }
    }
    std::fs::read(path)
        .map(Zeroizing::new)
        .map_err(|e| ConfigError::new(format!("{label}: cannot be read ({})", e.kind())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cases() -> serde_json::Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/test/fixtures/envfile/cases.json");
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("zkv-config-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write_private(path: &Path, text: &str) {
        std::fs::write(path, text).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
    }

    fn expect_error<T: fmt::Debug>(r: Result<T>, message: &str, sentinel: &str) {
        let e = r.unwrap_err();
        assert_eq!(e.message(), message);
        assert!(!e.message().contains(sentinel));
        assert!(!format!("{e:?}").contains(sentinel));
    }

    #[test]
    fn shared_cases_parse() {
        let c = cases();
        let sentinel = c["sentinel"].as_str().unwrap();
        for case in c["parse"].as_array().unwrap() {
            let text = case["text"].as_str().unwrap();
            if let Some(err) = case["error"].as_str() {
                expect_error(parse_env(text, ".env"), err, sentinel);
                continue;
            }
            let got: BTreeMap<String, String> = parse_env(text, ".env")
                .unwrap()
                .into_iter()
                .map(|(k, v)| (k, v.expose().to_owned()))
                .collect();
            let want: BTreeMap<String, String> =
                serde_json::from_value(case["values"].clone()).unwrap();
            assert_eq!(got, want, "{}", case["name"]);
        }
    }

    #[test]
    fn shared_cases_schema() {
        let c = cases();
        let s = parse_schema(c["schema"]["text"].as_str().unwrap()).unwrap();
        for (key, want) in c["schema"]["keys"].as_object().unwrap() {
            let k = &s[key];
            let got = serde_json::json!({
                "marked": k.marked, "secret": k.secret, "file": k.file, "secretFile": k.secret_file
            });
            assert_eq!(&got, want, "{key}");
        }
    }

    #[test]
    fn shared_cases_load() {
        let c = cases();
        let sentinel = c["sentinel"].as_str().unwrap();
        for (i, case) in c["load"].as_array().unwrap().iter().enumerate() {
            let dir = TempDir::new(&format!("load{i}"));
            for (name, text) in case["files"].as_object().unwrap() {
                write_private(&dir.0.join(name), text.as_str().unwrap());
            }
            let ci = case["ci"].as_bool().unwrap();
            let zkv_config = case["zkvConfig"].as_str().map(str::to_owned);
            // The same environment the Node test builds: CI markers plus ZKV_CONFIG.
            let get = |k: &str| match k {
                "CI" | "GITHUB_ACTIONS" if ci => Some("true".to_owned()),
                "ZKV_CONFIG" => zkv_config.clone(),
                _ => None,
            };
            let loaded = layer_with(get).and_then(|layer| load_layer(&dir.0, layer));
            if let Some(err) = case["error"].as_str() {
                expect_error(loaded, err, sentinel);
                continue;
            }
            let cfg = loaded.unwrap();
            assert_eq!(
                cfg.source().file_name(),
                case["source"].as_str().unwrap(),
                "{}",
                case["name"]
            );
            for (k, v) in case["values"].as_object().unwrap() {
                assert_eq!(
                    cfg.values.get(k).map(Value::expose),
                    v.as_str(),
                    "{}: {k}",
                    case["name"]
                );
            }
            assert!(!format!("{cfg:?}").contains(sentinel));
        }
    }

    #[test]
    fn ci_detection() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| (*v).to_owned())
            }
        };
        assert!(is_ci_with(env(&[("CI", "true")])));
        assert!(is_ci_with(env(&[("GITHUB_ACTIONS", "true")])));
        assert!(!is_ci_with(env(&[("CI", "1")])));
        assert!(!is_ci_with(env(&[])));
        assert_eq!(layer_with(env(&[])).unwrap(), Layer::Local);
        assert_eq!(layer_with(env(&[("CI", "true")])).unwrap(), Layer::Ci);
        assert_eq!(
            layer_with(env(&[("CI", "true"), ("ZKV_CONFIG", "e2e")])).unwrap(),
            Layer::E2e
        );
        assert_eq!(
            layer_with(env(&[("ZKV_CONFIG", "")])).unwrap(),
            Layer::Local
        );
        assert!(layer_with(env(&[("ZKV_CONFIG", "mainnet")])).is_err());
    }

    #[test]
    fn typed_access_and_secret_files() {
        let dir = TempDir::new("typed");
        write_private(
            &dir.0.join(".env.example"),
            "ETH_PROFILE=anvil\nARWEAVE_PROFILE=arlocal\nANVIL_PORT=8545\nBAD_PORT=0\n# [SIR] x\nSEED_FILE=s.seed\nOPEN_FILE=o.seed\nEMPTY=\n",
        );
        write_private(&dir.0.join("s.seed"), "SENTINEL-must-not-leak");
        std::fs::write(dir.0.join("o.seed"), "x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(dir.0.join("o.seed"), std::fs::Permissions::from_mode(0o644))
                .unwrap();
        }
        let cfg = load_with(&dir.0, false).unwrap();
        assert_eq!(cfg.eth_profile().unwrap(), EthProfile::Anvil);
        assert_eq!(cfg.arweave_profile().unwrap(), ArweaveProfile::Arlocal);
        assert_eq!(cfg.port("ANVIL_PORT").unwrap(), 8545);
        assert_eq!(
            cfg.port("BAD_PORT").unwrap_err().message(),
            "BAD_PORT: not a port number (1-65535)"
        );
        assert_eq!(
            cfg.require("EMPTY").unwrap_err().message(),
            "EMPTY is not set"
        );
        assert!(cfg.path("ANVIL_PORT").is_err());
        assert_eq!(
            &**cfg.read_secret_file("SEED_FILE").unwrap(),
            b"SENTINEL-must-not-leak"
        );
        #[cfg(unix)]
        assert_eq!(
            cfg.read_secret_file("OPEN_FILE").unwrap_err().message(),
            "OPEN_FILE: readable by group or others; run chmod 600 on it"
        );
        assert!(cfg.schema()["SEED_FILE"].secret_file);
        let printed = format!("{cfg:?} {:?}", cfg.schema());
        assert!(!printed.contains("SENTINEL"));
    }

    // The repository's own .env.example and .env.ci, in CI mode (which never opens .env).
    #[test]
    fn repository_files_load_in_ci_mode() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let cfg = load_with(&root, true).unwrap();
        assert_eq!(cfg.source(), Source::EnvCi);
        assert_eq!(cfg.eth_profile().unwrap(), EthProfile::Anvil);
        assert_eq!(cfg.arweave_profile().unwrap(), ArweaveProfile::Arlocal);
        assert!(cfg.port("VOTING_SERVER_PORT").is_ok());
        assert!(cfg.schema()["SEPOLIA_PRIVATE_KEY_FILE"].secret);
        assert!(cfg.schema()["SEPOLIA_PRIVATE_KEY_FILE"].secret_file);
        assert!(cfg.schema()["EDEVLET_MLDSA_SEED_FILE"].secret_file);
        assert!(!cfg.schema()["ADMIN_MLDSA_PUBLIC_KEY_FILE"].secret_file);
    }

    // The repository's .env.e2e: the end-to-end test's layer, never opening .env.
    #[test]
    fn repository_files_load_in_e2e_layer() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let cfg = load_layer(&root, Layer::E2e).unwrap();
        assert_eq!(cfg.source(), Source::EnvE2e);
        assert_eq!(cfg.get("APP_ENV"), Some("dev"));
        assert_eq!(cfg.eth_profile().unwrap(), EthProfile::Anvil);
        assert_eq!(cfg.arweave_profile().unwrap(), ArweaveProfile::Arlocal);
        assert_eq!(cfg.get("VOTING_DB_SCHEMA"), Some("e2e"));
    }
}
