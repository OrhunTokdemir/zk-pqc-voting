// SPDX-License-Identifier: MIT OR Apache-2.0

//! The accounts that pay for publishing, read by their public addresses (docs/decisions.md, "Faz 10").
//!
//! - The services that use an account report its address to the `wallets` table; this service looks up no
//!   private key and holds none.
//! - Balances, the nonce, the gas price and the latest transactions come from the configured nodes, at
//!   most every [`CACHE`]. A node's address can hold an API key: it is never in an answer, and neither is a
//!   node's error text. A value that cannot be read is simply absent.

use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use alloy::primitives::{Address, B256};
use alloy::providers::Provider as _;
use alloy::transports::http::reqwest;
use axum::Json;
use axum::extract::State;
use zkv_api::API_VERSION;
use zkv_api::admin::{Wallet, WalletTransaction, WalletsResponse};
use zkv_chain::client::Chain;
use zkv_chain::profile::Target;
use zkv_chain::secret::Secret;
use zkv_chain::{Contracts, reader};
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_db::wallets::{ARWEAVE_WRITER, CHAIN_WRITER, Row};
use zkv_metrics::Gauge;
use zkv_net::http::error::{AppError, AppResult};

use crate::AppState;
use crate::drafts::{Template, named};

/// How old an answer may be.
pub const CACHE: Duration = Duration::from_secs(30);
/// Time limit of all reads of one answer from one node.
const NODE_TIMEOUT: Duration = Duration::from_secs(10);
/// Transactions shown.
const TRANSACTIONS: usize = 20;

/// The levels under which a balance is shown as low (`WALLET_WARN_*`), in the smallest units.
#[derive(Clone, Copy, Debug)]
pub struct Warnings {
    /// Wei; Sepolia only (the other networks are free, or paid by hand).
    pub sepolia_wei: u128,
    pub lamports: u128,
    /// Turbo credit.
    pub winc: u128,
}

/// Where the balances are read.
pub struct Nodes {
    /// The Ethereum network without a signing key ([`zkv_chain::profile::Settings::reading`]).
    pub ethereum: Target,
    /// The Solana RPC; only on `turbo-dev`, where the publisher's account holds devnet SOL.
    pub solana: Option<Secret>,
    /// An Arweave gateway (`https://host`), for AR balances.
    pub arweave: Option<String>,
}

/// `wallet_balance` (docs/METRICS.md): the last balance the panel read, in ETH, SOL or AR, by chain, profile
/// and role. Public information; the address is never a label. Set when the wallets are read (at most every
/// 30 s while the panel shows them), not in the background: no node is asked for the metric alone.
static WALLET_BALANCE: LazyLock<Gauge> = LazyLock::new(|| {
    zkv_metrics::gauge(
        "wallet_balance",
        "Balance of a publishing account when the panel last read it, in ETH, SOL or AR, by chain, profile and role.",
        &["chain", "profile", "role"],
    )
});

/// Publishes `smallest` (wei, lamports, winston) of `row` as [`WALLET_BALANCE`]. Labels come from fixed lists
/// only: a row with any other value is left out.
fn record_balance(row: &Row, smallest: u128) {
    let (chain, scale) = match row.chain.as_str() {
        "ethereum" => ("ethereum", 1e18),
        "solana" => ("solana", 1e9),
        "arweave" => ("arweave", 1e12),
        _ => return,
    };
    let profile = match row.profile.as_str() {
        "anvil" => "anvil",
        "sepolia" => "sepolia",
        "mainnet" => "mainnet",
        "arlocal" => "arlocal",
        "turbo-dev" => "turbo-dev",
        "arweave-mainnet" => "arweave-mainnet",
        _ => return,
    };
    let role = match row.role.as_str() {
        CHAIN_WRITER => "chain_writer",
        ARWEAVE_WRITER => "arweave_writer",
        _ => return,
    };
    WALLET_BALANCE.set(&[chain, profile, role], smallest as f64 / scale);
}

pub struct Wallets {
    nodes: Nodes,
    warnings: Warnings,
    http: reqwest::Client,
    /// The last answer. The lock is held while a new one is read, so many requests ask the nodes once.
    last: tokio::sync::Mutex<Option<(Instant, WalletsResponse)>>,
}

/// What the Ethereum node tells about one account.
struct EthAccount {
    address: Address,
    balance: u128,
    nonce: u64,
}

/// What one look at the Ethereum node gives.
#[derive(Default)]
struct EthState {
    accounts: Vec<EthAccount>,
    gas_price: Option<u128>,
    transactions: Vec<reader::WriterTx>,
}

impl Wallets {
    pub fn new(nodes: Nodes, warnings: Warnings) -> Result<Self, String> {
        Ok(Self {
            nodes,
            warnings,
            http: reqwest::Client::builder()
                .timeout(NODE_TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|_| "the HTTP client cannot be built")?,
            last: tokio::sync::Mutex::default(),
        })
    }

    /// Balance, nonce, gas price and latest transactions of `accounts`. Stops at the first error: what
    /// was read until then is kept.
    async fn ethereum(&self, accounts: &[Address], contracts: Option<&Contracts>) -> EthState {
        let mut state = EthState::default();
        let read = async {
            let chain = Chain::connect(&self.nodes.ethereum).await.ok()?;
            state.gas_price = Some(chain.gas_price().await.ok()?);
            for &address in accounts {
                state.accounts.push(EthAccount {
                    address,
                    balance: chain.provider().get_balance(address).await.ok()?.to(),
                    nonce: chain.provider().get_transaction_count(address).await.ok()?,
                });
                if let Some(contracts) = contracts {
                    state.transactions.extend(
                        reader::recent_transactions(&chain, contracts, address, TRANSACTIONS)
                            .await
                            .ok()?,
                    );
                }
            }
            Some(())
        };
        let _ = tokio::time::timeout(NODE_TIMEOUT, read).await;
        state
            .transactions
            .sort_by_key(|t| std::cmp::Reverse(t.block));
        state.transactions.truncate(TRANSACTIONS);
        state
    }

    /// The balance of a Solana account in lamports.
    async fn solana(&self, address: &str) -> Option<u128> {
        let rpc = self.nodes.solana.as_ref()?;
        let question = serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "getBalance", "params": [address],
        });
        let answer = self
            .http
            .post(rpc.expose())
            .header("content-type", "application/json")
            .body(question.to_string())
            .send()
            .await
            .ok()?
            .text()
            .await
            .ok()?;
        let answer: serde_json::Value = serde_json::from_str(&answer).ok()?;
        answer.pointer("/result/value")?.as_u64().map(u128::from)
    }

    /// The balance of an Arweave account in winston.
    async fn arweave(&self, address: &str) -> Option<u128> {
        let gateway = self.nodes.arweave.as_ref()?.trim_end_matches('/');
        // The address becomes part of a path: base64url only.
        address
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            .then_some(())?;
        self.http
            .get(format!("{gateway}/wallet/{address}/balance"))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .text()
            .await
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    async fn read(&self, rows: Vec<Row>, template: &Template, now: u64) -> WalletsResponse {
        let contracts = template.contracts();
        let accounts: Vec<Address> = rows
            .iter()
            .filter(|r| r.chain == "ethereum")
            .filter_map(|r| r.address.parse().ok())
            .collect();
        let eth = self.ethereum(&accounts, contracts.as_ref()).await;
        let mut wallets = Vec::with_capacity(rows.len());
        for row in rows {
            let account = row
                .address
                .parse::<Address>()
                .ok()
                .and_then(|a| eth.accounts.iter().find(|e| e.address == a));
            let balance = match row.chain.as_str() {
                "ethereum" => account.map(|a| a.balance),
                "solana" => self.solana(&row.address).await,
                "arweave" => self.arweave(&row.address).await,
                _ => None,
            };
            if let Some(b) = balance {
                record_balance(&row, b);
            }
            wallets.push(Wallet {
                low: self.is_low(&row, balance, template),
                nonce: account.map(|a| a.nonce),
                role: row.role,
                chain: row.chain,
                profile: row.profile,
                address: row.address,
                balance: balance.map(|b| b.to_string()),
                credit: row.credit,
                reported_at: u64::try_from(row.updated_at).unwrap_or(0),
            });
        }
        WalletsResponse {
            v: API_VERSION,
            eth_profile: template.eth_profile,
            arweave_profile: template.arweave_profile,
            wallets,
            contracts: contracts.as_ref().map(named).unwrap_or_default(),
            gas_price: eth.gas_price.map(|p| p.to_string()),
            transactions: eth
                .transactions
                .into_iter()
                .map(|t| WalletTransaction {
                    hash: hash_text(t.hash),
                    block: t.block,
                    election_id: t.election,
                    fee: t.fee_wei.map(|f| f.to_string()),
                })
                .collect(),
            read_at: now,
        }
    }

    /// Below the warning level, where running out would stop publishing.
    fn is_low(&self, row: &Row, balance: Option<u128>, template: &Template) -> bool {
        let below = |value: Option<u128>, level: u128| value.is_some_and(|v| v < level);
        match row.chain.as_str() {
            "ethereum" => {
                template.eth_profile == EthProfile::Sepolia
                    && below(balance, self.warnings.sepolia_wei)
            }
            "solana" => {
                template.arweave_profile != ArweaveProfile::Arlocal
                    && (below(balance, self.warnings.lamports)
                        || below(
                            row.credit.as_deref().and_then(|c| c.parse().ok()),
                            self.warnings.winc,
                        ))
            }
            _ => false,
        }
    }
}

fn hash_text(hash: B256) -> String {
    format!("{hash:#x}")
}

/// `GET /v1/admin/wallets`.
pub async fn read(State(state): State<Arc<AppState>>) -> AppResult<Json<WalletsResponse>> {
    let mut last = state.wallets.last.lock().await;
    if let Some((at, answer)) = &*last
        && at.elapsed() < CACHE
    {
        return Ok(Json(answer.clone()));
    }
    let profiles = [
        state.template.eth_profile.as_str(),
        state.template.arweave_profile.as_str(),
    ];
    let rows = zkv_db::wallets::reported(&state.pool, &profiles)
        .await
        .map_err(|_| AppError::internal())?;
    let answer = state.wallets.read(rows, &state.template, state.now()).await;
    *last = Some((Instant::now(), answer.clone()));
    Ok(Json(answer))
}
