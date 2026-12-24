// SPDX-License-Identifier: MIT OR Apache-2.0

//! The connection to one chain, and the one way transactions are sent.
//!
//! [`Chain::connect`] refuses a node that reports another chain id than the profile names: a wrong URL in
//! `.env` must not send Sepolia's transactions to mainnet (or anywhere else). Every transaction goes
//! through [`Chain::send`], which checks the [`Policy`] right before it. [`Chain::send`] also feeds the
//! process's chain metrics (gas, fee and inclusion time by profile and transaction kind; docs/METRICS.md).

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use alloy::network::TransactionBuilder;
use alloy::primitives::{Address, B256, Bytes};
use alloy::providers::utils::{Eip1559Estimation, Eip1559Estimator, eip1559_default_estimator};
use alloy::providers::{DynProvider, Provider, ProviderBuilder};
use alloy::rpc::types::{TransactionReceipt, TransactionRequest};
use alloy::signers::local::PrivateKeySigner;
use alloy::transports::http::reqwest::Url;
use alloy::transports::{RpcError, TransportErrorKind, TransportResult};

use crate::Error;
use crate::cast::{CastSigner, Unsigned, Wallet};
use crate::contracts::decode_revert;
use crate::guard::{Policy, margin};
use crate::profile::{Fork, Signer, Target};
use crate::secret::{Redactor, Secret};
use zkv_core::profile::EthProfile;
use zkv_metrics::{Counter, GAS, Histogram, SECONDS};

static TX_GAS: LazyLock<Histogram> = LazyLock::new(|| {
    zkv_metrics::histogram(
        "chain_tx_gas_used",
        "Gas used by one mined transaction, by profile and transaction kind.",
        &["profile", "kind"],
        GAS,
    )
});

static TX_COST: LazyLock<Counter> = LazyLock::new(|| {
    zkv_metrics::counter(
        "chain_tx_cost_wei_total",
        "Fees paid for mined transactions (gas used times effective gas price), in wei, by profile and kind.",
        &["profile", "kind"],
    )
});

static TX_INCLUSION: LazyLock<Histogram> = LazyLock::new(|| {
    zkv_metrics::histogram(
        "chain_inclusion_seconds",
        "Time from sending a transaction to its receipt, by profile and kind, in seconds.",
        &["profile", "kind"],
        SECONDS,
    )
});

static TX_REVERTED: LazyLock<Counter> = LazyLock::new(|| {
    zkv_metrics::counter(
        "chain_tx_reverted_total",
        "Transactions mined but reverted, by profile and kind.",
        &["profile", "kind"],
    )
});

/// The metric label of a transaction, from the text [`Chain::send`] gets (`sstore2 write 0..2`,
/// `register`, `nullifiers append 0..512`, `nullifiers close`): a fixed word, never the numbers.
pub fn tx_kind(what: &str) -> &'static str {
    if what.starts_with("sstore2 write") {
        "sstore2_write"
    } else if what == "register" {
        "register"
    } else if what == "nullifiers close" {
        "nullifiers_close"
    } else if what.starts_with("nullifiers ") {
        "nullifiers_record"
    } else if what.starts_with("deploy") {
        "deploy"
    } else {
        "other"
    }
}

/// How long to wait for one receipt on a live network.
const RECEIPT_TIMEOUT: Duration = Duration::from_secs(600);

/// A connection, optionally with a signer: a local key inside the provider (Anvil, Sepolia), or `cast`
/// (mainnet; [`crate::cast`]).
#[derive(Clone)]
pub struct Chain {
    provider: DynProvider,
    sender: Option<Address>,
    cast: Option<std::sync::Arc<CastSigner>>,
    chain_id: u64,
    fork: Fork,
    redact: Redactor,
    /// The profile label of the chain metrics: the target's profile, or for a bare URL Anvil's chain id as
    /// `anvil` and anything else as `unknown` ([`Chain::with_profile`] sets it).
    profile: &'static str,
    /// Told after every mined transaction of [`Chain::send`] ([`Chain::on_mined`]).
    mined: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
}

impl core::fmt::Debug for Chain {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Chain")
            .field("chain_id", &self.chain_id)
            .field("fork", &self.fork)
            .field("sender", &self.sender)
            .finish_non_exhaustive()
    }
}

/// One transaction that was sent and mined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentTx {
    /// What it did (`sstore2 write 0..2`, `register`, `nullifier batch`, …).
    pub what: String,
    /// The same as a fixed name (`sstore2_write`, `register`, …): the `kind` label of the chain metrics.
    pub kind: &'static str,
    /// Where it was mined: `anvil`, `sepolia`, `mainnet` (or `anvil-fork`, the preview's local copy).
    pub profile: &'static str,
    pub hash: B256,
    pub gas_used: u64,
    /// The receipt's effective gas price.
    pub gas_price_wei: u128,
    /// `gas_used × effective gas price`.
    pub fee_wei: u128,
}

/// Everything one run sent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spent {
    pub txs: Vec<SentTx>,
}

impl Spent {
    pub fn gas(&self) -> u64 {
        self.txs.iter().map(|t| t.gas_used).sum()
    }

    pub fn wei(&self) -> u128 {
        self.txs.iter().map(|t| t.fee_wei).sum()
    }

    pub fn extend(&mut self, other: Spent) {
        self.txs.extend(other.txs);
    }
}

/// What a receipt says ([`Chain::mined`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mined {
    pub from: Address,
    pub block: Option<u64>,
    pub gas_used: u64,
    /// Not reverted.
    pub ok: bool,
}

/// Prices per gas, wei.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fees {
    /// What a transaction pays if it is mined in the next block: that block's base fee and the tip.
    pub price_wei: u128,
    /// The tip offered to the block's builder: the median of what the cheapest fifth of transactions paid in the
    /// last ten blocks (alloy's default). Where the base fee is almost nothing, as on Sepolia, it is nearly the
    /// whole price, and many times what `eth_gasPrice` says.
    pub tip_wei: u128,
    /// The most to offer: room for the base fee to double.
    pub max_fee_wei: u128,
}

/// The network's prices now, from `eth_feeHistory`.
pub(crate) async fn fees_of(provider: &impl Provider) -> TransportResult<Fees> {
    // The tip is alloy's choice; its "max fee" is replaced by base fee + tip, the price to expect.
    let expected = Eip1559Estimator::new(|base: u128, rewards: &[Vec<u128>]| {
        let tip = eip1559_default_estimator(base, rewards).max_priority_fee_per_gas;
        Eip1559Estimation {
            max_fee_per_gas: base.saturating_add(tip),
            max_priority_fee_per_gas: tip,
        }
    });
    let e = provider.estimate_eip1559_fees_with(expected).await?;
    let base = e.max_fee_per_gas - e.max_priority_fee_per_gas;
    Ok(Fees {
        price_wei: e.max_fee_per_gas,
        tip_wei: e.max_priority_fee_per_gas,
        max_fee_wei: e.max_fee_per_gas.saturating_add(base),
    })
}

impl Chain {
    /// Connects to the target's RPC with its signer (if any) and checks the chain id.
    pub async fn connect(target: &Target) -> Result<Self, Error> {
        let signer = match &target.signer {
            None => None,
            Some(Signer::Key(key)) => Some(parse_key(key)?),
            Some(Signer::Keystore(path)) => {
                let wallet = Wallet::Keystore(path.clone());
                return Self::connect_cast(
                    &target.rpc_url,
                    target.chain_id,
                    target.fork,
                    wallet,
                    None,
                )
                .await
                .map(|c| c.with_profile(target.profile));
            }
            Some(Signer::Ledger) => {
                return Self::connect_cast(
                    &target.rpc_url,
                    target.chain_id,
                    target.fork,
                    Wallet::Ledger,
                    None,
                )
                .await
                .map(|c| c.with_profile(target.profile));
            }
        };
        Ok(
            Self::connect_with(&target.rpc_url, target.chain_id, target.fork, signer)
                .await?
                .with_profile(target.profile),
        )
    }

    /// Labels this connection's metrics with `profile` (e.g. the anvil-fork preview's local copy).
    #[must_use]
    pub fn with_profile(mut self, profile: EthProfile) -> Self {
        self.profile = profile.as_str();
        self
    }

    /// Calls `told` after every transaction that [`Self::send`] had mined, so that whoever watches a long write sees
    /// it move on. It must not block.
    #[must_use]
    pub fn on_mined(mut self, told: impl Fn() + Send + Sync + 'static) -> Self {
        self.mined = Some(std::sync::Arc::new(told));
        self
    }

    /// Connects to `url` (which must report `chain_id`) and signs with `cast`. The chain id is checked
    /// before the wallet is opened, so a wrong node never sees a password prompt.
    pub async fn connect_cast(
        url: &Secret,
        chain_id: u64,
        fork: Fork,
        wallet: Wallet,
        password_file: Option<std::path::PathBuf>,
    ) -> Result<Self, Error> {
        let mut chain = Self::connect_with(url, chain_id, fork, None).await?;
        let signer = tokio::task::spawn_blocking(move || CastSigner::open(wallet, password_file))
            .await
            .map_err(|e| Error::Input(format!("cast: {e}")))??;
        chain.sender = Some(signer.address());
        chain.cast = Some(std::sync::Arc::new(signer));
        Ok(chain)
    }

    /// Connects to `url`, which must report `chain_id`.
    pub async fn connect_with(
        url: &Secret,
        chain_id: u64,
        fork: Fork,
        signer: Option<PrivateKeySigner>,
    ) -> Result<Self, Error> {
        let redact = Redactor::for_url(url.expose());
        let parsed: Url = url
            .expose()
            .parse()
            .map_err(|_| Error::Config("the RPC URL is not a valid URL".into()))?;
        let sender = signer.as_ref().map(PrivateKeySigner::address);
        let provider = match signer {
            Some(s) => ProviderBuilder::new()
                .wallet(s)
                .connect_http(parsed)
                .erased(),
            None => ProviderBuilder::new().connect_http(parsed).erased(),
        };
        let reported = provider
            .get_chain_id()
            .await
            .map_err(|e| Error::Rpc(redact.clean(&e.to_string())))?;
        if reported != chain_id {
            return Err(Error::Refused(format!(
                "the RPC reports chain {reported}, expected {chain_id}"
            )));
        }
        Ok(Self {
            provider,
            sender,
            cast: None,
            chain_id,
            fork,
            redact,
            profile: if chain_id == 31_337 {
                "anvil"
            } else {
                "unknown"
            },
            mined: None,
        })
    }

    pub fn provider(&self) -> &DynProvider {
        &self.provider
    }

    pub fn chain_id(&self) -> u64 {
        self.chain_id
    }

    pub fn fork(&self) -> Fork {
        self.fork
    }

    /// The profile this connection is labelled with (`anvil`, `sepolia`, …; `unknown` for a bare URL).
    pub fn profile_name(&self) -> &'static str {
        self.profile
    }

    /// What the next transaction would pay per gas, and what it may offer ([`Fees`]).
    pub async fn fees(&self) -> Result<Fees, Error> {
        fees_of(&self.provider).await.map_err(|e| self.rpc(e))
    }

    /// The node's current gas price (wei), for display. It holds the node's own suggested tip, which can be far
    /// below the one that is really sent: costs are checked with [`Self::fees`].
    pub async fn gas_price(&self) -> Result<u128, Error> {
        self.provider.get_gas_price().await.map_err(|e| self.rpc(e))
    }

    /// The mined transaction `hash`, from its receipt; `None` when the node does not know one.
    pub async fn mined(&self, hash: B256) -> Result<Option<Mined>, Error> {
        let receipt = self.provider.get_transaction_receipt(hash).await;
        Ok(receipt.map_err(|e| self.rpc(e))?.map(|r| Mined {
            from: r.from,
            block: r.block_number,
            gas_used: r.gas_used,
            ok: r.status(),
        }))
    }

    /// How many of the sender's transactions wait to be mined. A write must not start then: the waiting one may
    /// be part of an earlier attempt, and would be sent, and paid for, a second time.
    pub async fn waiting_transactions(&self) -> Result<u64, Error> {
        let from = self.sender()?;
        let mined = self.provider.get_transaction_count(from).await;
        let all = self.provider.get_transaction_count(from).pending().await;
        let (mined, all) = (
            mined.map_err(|e| self.rpc(e))?,
            all.map_err(|e| self.rpc(e))?,
        );
        Ok(all.saturating_sub(mined))
    }

    /// The writer's address; an error when connected without a signer.
    pub fn sender(&self) -> Result<Address, Error> {
        self.sender
            .ok_or_else(|| Error::Config("no signing key for this profile: reading only".into()))
    }

    /// An RPC failure as an [`Error`], with the URL and its key cut out. Reverts are named when the revert
    /// data is one of our contracts' errors.
    pub fn rpc(&self, e: impl core::fmt::Display) -> Error {
        Error::Rpc(self.redact.clean(&e.to_string()))
    }

    fn rpc_or_revert(&self, e: &RpcError<TransportErrorKind>) -> Error {
        if let Some(payload) = e.as_error_resp()
            && let Some(data) = payload.as_revert_data()
        {
            let name = decode_revert(&data).unwrap_or_else(|| format!("revert data {data}"));
            return Error::Reverted(name);
        }
        self.rpc(e)
    }

    /// `eth_estimateGas` for a call from the writer; reverts come back as [`Error::Reverted`].
    pub async fn estimate(&self, to: Address, data: Bytes) -> Result<u64, Error> {
        let tx = TransactionRequest::default()
            .with_from(self.sender()?)
            .with_to(to)
            .with_input(data);
        self.provider
            .estimate_gas(tx)
            .await
            .map_err(|e| self.rpc_or_revert(&e))
    }

    /// Sends one call after the policy's checks, waits for it to be mined and records its cost.
    ///
    /// The gas limit is the estimate plus 20 %, kept under the fork's per-transaction cap (an estimate
    /// above the cap is refused). The fee is [`Self::fees`]', never above the policy's cap and never more than
    /// its budget can pay for ([`Policy::max_fee`]).
    pub async fn send(
        &self,
        what: impl Into<String>,
        to: Address,
        data: Bytes,
        estimate: u64,
        policy: &Policy,
        spent: &mut Spent,
    ) -> Result<TransactionReceipt, Error> {
        let what = what.into();
        let mut gas_limit = u64::try_from(margin(u128::from(estimate))).unwrap_or(u64::MAX);
        if let Some(cap) = self.fork.tx_gas_cap() {
            if estimate > cap {
                return Err(Error::Refused(format!(
                    "{what}: {estimate} gas is above the {} transaction cap of {cap}",
                    self.fork.as_str()
                )));
            }
            gas_limit = gas_limit.min(cap);
        }
        let fees = self.fees().await?;
        policy.check_price(fees.price_wei)?;
        policy.check_cost(estimate, fees.price_wei, spent.wei())?;
        let max_fee = policy.max_fee(fees.max_fee_wei, gas_limit, spent.wei());
        let tip = fees.tip_wei.min(max_fee);

        let from = self.sender()?;
        let kind = tx_kind(&what);
        let sent_at = Instant::now();
        let pending = match &self.cast {
            None => {
                let tx = TransactionRequest::default()
                    .with_from(from)
                    .with_to(to)
                    .with_input(data)
                    .with_gas_limit(gas_limit)
                    .with_max_fee_per_gas(max_fee)
                    .with_max_priority_fee_per_gas(tip);
                self.provider
                    .send_transaction(tx)
                    .await
                    .map_err(|e| self.rpc_or_revert(&e))?
            }
            Some(cast) => {
                let nonce = self
                    .provider
                    .get_transaction_count(from)
                    .pending()
                    .await
                    .map_err(|e| self.rpc(e))?;
                let unsigned = Unsigned {
                    to,
                    data,
                    nonce,
                    gas_limit,
                    max_fee_per_gas: max_fee,
                    max_priority_fee_per_gas: tip,
                    chain_id: self.chain_id,
                };
                let cast = cast.clone();
                let raw = tokio::task::spawn_blocking(move || cast.sign(&unsigned))
                    .await
                    .map_err(|e| Error::Input(format!("cast: {e}")))??;
                self.provider
                    .send_raw_transaction(&raw)
                    .await
                    .map_err(|e| self.rpc_or_revert(&e))?
            }
        };
        let receipt = pending
            .with_timeout(Some(RECEIPT_TIMEOUT))
            .get_receipt()
            .await
            .map_err(|e| self.rpc(e))?;
        TX_INCLUSION.observe(&[self.profile, kind], sent_at.elapsed().as_secs_f64());
        let fee_wei = u128::from(receipt.gas_used).saturating_mul(receipt.effective_gas_price);
        TX_GAS.observe(&[self.profile, kind], receipt.gas_used as f64);
        // A reverted transaction is paid for too.
        TX_COST.add(&[self.profile, kind], fee_wei as f64);
        if !receipt.status() {
            TX_REVERTED.inc(&[self.profile, kind]);
            return Err(Error::Reverted(format!(
                "{what} (transaction {})",
                receipt.transaction_hash
            )));
        }
        spent.txs.push(SentTx {
            what,
            kind,
            profile: self.profile,
            hash: receipt.transaction_hash,
            gas_used: receipt.gas_used,
            gas_price_wei: receipt.effective_gas_price,
            fee_wei,
        });
        if let Some(told) = &self.mined {
            told();
        }
        Ok(receipt)
    }
}

impl Target {
    /// The address of the key this process signs with; `None` without one, or when the key is in a keystore
    /// or on a Ledger (mainnet), which is opened only for a write.
    pub fn key_address(&self) -> Result<Option<Address>, Error> {
        match &self.signer {
            Some(Signer::Key(key)) => Ok(Some(parse_key(key)?.address())),
            _ => Ok(None),
        }
    }
}

/// A `0x`-prefixed 64-hex private key. The error never repeats the input.
pub fn parse_key(key: &Secret) -> Result<PrivateKeySigner, Error> {
    key.expose()
        .parse::<PrivateKeySigner>()
        .map_err(|_| Error::Config("the private key is not 64 hex characters".into()))
}
