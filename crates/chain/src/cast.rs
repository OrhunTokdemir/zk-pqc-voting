// SPDX-License-Identifier: MIT OR Apache-2.0

//! Mainnet signing with Foundry's `cast` (docs/decisions.md, "Faz 7", "Ana ağ imzası").
//!
//! Mainnet never takes a raw private key: only an encrypted keystore or a Ledger. Opening either needs
//! code this project does not carry (scrypt and AES for keystores, USB for the Ledger), so each
//! transaction is prepared here, signed by `cast mktx` (the pinned Foundry release, which the deployment
//! uses too) and sent here as a raw transaction.
//!
//! - The keystore path reaches `cast` as `ETH_KEYSTORE`; its password comes from `ETH_PASSWORD` (a path to
//!   a password file, Foundry's own variable) when the operator set one, otherwise `cast` asks on the
//!   terminal. No secret is ever an argument.
//! - Arguments are public: the destination, the calldata (hex), nonce, gas and fees, chain id.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use alloy::primitives::{Address, Bytes};

use crate::Error;

/// Linux limits one command-line argument to 128 KiB; the calldata travels as one (two full SSTORE2 chunks
/// are ~99,000 hex characters).
pub const MAX_CALLDATA_HEX: usize = 120_000;

/// The wallet `cast` signs with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wallet {
    /// An encrypted keystore file.
    Keystore(PathBuf),
    /// A Ledger hardware wallet: each transaction is confirmed on the device.
    Ledger,
}

/// The fields of one EIP-1559 transaction to sign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsigned {
    pub to: Address,
    pub data: Bytes,
    pub nonce: u64,
    pub gas_limit: u64,
    pub max_fee_per_gas: u128,
    pub max_priority_fee_per_gas: u128,
    pub chain_id: u64,
}

/// Signs through `cast`.
#[derive(Clone, Debug)]
pub struct CastSigner {
    wallet: Wallet,
    /// Only for tests: a password file given to this signer's `cast` runs. Operators set Foundry's own
    /// `ETH_PASSWORD` instead (or type the password when asked).
    password_file: Option<PathBuf>,
    address: Address,
}

impl CastSigner {
    /// Asks `cast` for the wallet's address (which may ask for the password, or for the Ledger).
    pub fn open(wallet: Wallet, password_file: Option<PathBuf>) -> Result<Self, Error> {
        if let Wallet::Keystore(p) = &wallet
            && p.as_os_str().is_empty()
        {
            return Err(Error::Config("MAINNET_KEYSTORE_PATH is not set".into()));
        }
        let out = run(&wallet, password_file.as_ref(), &["wallet", "address"])?;
        let address = out
            .trim()
            .parse()
            .map_err(|_| Error::Input("cast wallet address: unexpected output".into()))?;
        Ok(Self {
            wallet,
            password_file,
            address,
        })
    }

    pub fn address(&self) -> Address {
        self.address
    }

    /// The signed raw transaction.
    pub fn sign(&self, tx: &Unsigned) -> Result<Bytes, Error> {
        let data = tx.data.to_string();
        if data.len() > MAX_CALLDATA_HEX {
            return Err(Error::Input(format!(
                "calldata of {} bytes is too long for cast",
                tx.data.len()
            )));
        }
        let args = [
            "mktx".to_owned(),
            tx.to.to_string(),
            data,
            "--nonce".into(),
            tx.nonce.to_string(),
            "--gas-limit".into(),
            tx.gas_limit.to_string(),
            "--gas-price".into(),
            tx.max_fee_per_gas.to_string(),
            "--priority-gas-price".into(),
            tx.max_priority_fee_per_gas.to_string(),
            "--chain".into(),
            tx.chain_id.to_string(),
        ];
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = run(&self.wallet, self.password_file.as_ref(), &args)?;
        out.trim()
            .parse::<Bytes>()
            .ok()
            .filter(|b| !b.is_empty())
            .ok_or_else(|| Error::Input("cast mktx: unexpected output".into()))
    }
}

/// Runs `cast <args>` with the wallet; stdin and stderr stay on the terminal (password prompt, Ledger
/// messages), stdout is the result.
fn run(wallet: &Wallet, password_file: Option<&PathBuf>, args: &[&str]) -> Result<String, Error> {
    let mut cmd = Command::new("cast");
    cmd.args(args)
        .stdin(Stdio::inherit())
        .stderr(Stdio::inherit())
        .stdout(Stdio::piped());
    match wallet {
        Wallet::Keystore(path) => {
            cmd.env("ETH_KEYSTORE", path);
        }
        Wallet::Ledger => {
            cmd.arg("--ledger");
        }
    }
    if let Some(p) = password_file {
        cmd.env("ETH_PASSWORD", p);
    }
    let out = cmd.output().map_err(|_| {
        Error::Input("cast could not be started (scripts/install-tools foundry)".into())
    })?;
    if !out.status.success() {
        return Err(Error::Input(format!("cast {} failed", args[0])));
    }
    String::from_utf8(out.stdout).map_err(|_| Error::Input("cast: output is not text".into()))
}
