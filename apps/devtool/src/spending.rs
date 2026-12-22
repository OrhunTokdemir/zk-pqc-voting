// SPDX-License-Identifier: MIT OR Apache-2.0

//! `spending.json`: what the run's election spent, as the voting database recorded it (docs/decisions.md,
//! "Harcamaların kaydı": every Ethereum transaction's gas and fee, every Arweave upload's bytes and Turbo
//! credits), with the USD rates used, so the report turns it into ETH, credits and USD and the same file
//! always gives the same tables. The rows have the shapes of the panel's election report (`zkv_api::admin`).
//!
//! The rates come from admin-api's price feed: live (Coinbase, Turbo) with `PRICE_FEED=live`, the project's
//! local values with `PRICE_FEED=off` (CI and `make e2e`: no request leaves the machine).
//!
//! On Anvil the gas price is artificial and ArLocal charges nothing: the amounts are the shape of a run's
//! spending, not what it would cost on a real network. On Sepolia the gas and the inclusion times are a real
//! network's; its ETH is test money.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use zk_pqc_voting_admin_api::prices::MainnetPrices;
use zkv_api::admin::{RateSource, ReportTotals, ReportTransaction, ReportUploads, UsdRates};
use zkv_db::spending::Spending;

/// The format name written into `spending.json`.
pub const SPENDING_FORMAT: &str = "zkv-devtool-spending/v1";

/// wei in one ETH; winc in one Turbo credit.
const WEI_PER_ETH: f64 = 1e18;
const WINC_PER_CREDIT: f64 = 1e12;

/// `spending.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpendingFile {
    /// [`SPENDING_FORMAT`].
    pub format: String,
    /// Every recorded Ethereum transaction of the election, in the order they were mined.
    pub transactions: Vec<ReportTransaction>,
    /// Arweave uploads by item kind.
    pub uploads: Vec<ReportUploads>,
    pub totals: ReportTotals,
    pub rates: UsdRates,
    /// SOL's rate, winc per SOL and Ethereum mainnet's gas price, read with the rates (docs/decisions.md,
    /// "Rapor ekleri"): what a test-network run would cost on the main networks. `None` in runs from before
    /// phase 13.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mainnet: Option<MainnetPrices>,
    /// How long the transactions took from sending to their receipts, by kind. Empty in runs from before phase
    /// 14, and when the aggregator's metrics are off.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inclusion: BTreeMap<String, Inclusion>,
}

/// Transactions of one kind and their time from sending to the receipt, in total.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Inclusion {
    pub transactions: u64,
    pub seconds: f64,
}

/// One item of an election's Ethereum spending ([`SpendingFile::parts`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EthPart {
    pub name: &'static str,
    pub transactions: usize,
    pub gas: u64,
    pub fee_wei: u128,
    /// Mean seconds from sending a transaction to its receipt.
    pub inclusion_s: Option<f64>,
}

/// The items and the transaction kinds each one holds.
const PARTS: [(&str, &[&str]); 3] = [
    ("Sonuç paketi (SSTORE2)", &["sstore2_write"]),
    ("Kayıt (ProofRegistry)", &["register"]),
    (
        "N_e listesi (NullifierRegistry)",
        &["nullifiers_record", "nullifiers_close"],
    ),
];

impl SpendingFile {
    /// The database's record with the rates read for it.
    pub fn new(s: Spending, rates: UsdRates, mainnet: Option<MainnetPrices>) -> Self {
        let n = |n: i64| u64::try_from(n).unwrap_or(0);
        Self {
            format: SPENDING_FORMAT.into(),
            totals: ReportTotals {
                transactions: s.transactions.len() as u64,
                gas: s.gas().to_string(),
                fee_wei: s.fee_wei().to_string(),
                upload_bytes: s.upload_bytes().to_string(),
                winc: s.winc().to_string(),
            },
            transactions: s
                .transactions
                .into_iter()
                .map(|t| ReportTransaction {
                    profile: t.profile,
                    kind: t.kind,
                    hash: format!("0x{}", hex::encode(t.tx_hash)),
                    gas_used: t.gas_used,
                    gas_price_wei: t.gas_price_wei.to_string(),
                    fee_wei: t.fee_wei.to_string(),
                })
                .collect(),
            uploads: s
                .uploads
                .into_iter()
                .map(|(kind, u)| ReportUploads {
                    kind,
                    items: n(u.items),
                    uploaded: n(u.uploaded),
                    unrecorded: n(u.unrecorded),
                    bytes: u.bytes.to_string(),
                    winc: u.winc.to_string(),
                })
                .collect(),
            rates,
            mainnet,
            inclusion: BTreeMap::new(),
        }
    }

    /// The Ethereum spending by item: the result packet, its registration, the nullifiers, and whatever else was
    /// recorded; items without a transaction are left out.
    pub fn parts(&self) -> Vec<EthPart> {
        let known = |kind: &str| PARTS.iter().any(|(_, kinds)| kinds.contains(&kind));
        let part = |name: &'static str, holds: &dyn Fn(&str) -> bool| {
            let txs = || self.transactions.iter().filter(|t| holds(&t.kind));
            let times = || self.inclusion.iter().filter(|(k, _)| holds(k));
            let count: u64 = times().map(|(_, i)| i.transactions).sum();
            let seconds: f64 = times().map(|(_, i)| i.seconds).sum();
            EthPart {
                name,
                transactions: txs().count(),
                gas: txs().map(|t| t.gas_used).sum(),
                fee_wei: txs().map(|t| t.fee_wei.parse().unwrap_or(0)).sum(),
                inclusion_s: (count > 0).then(|| seconds / count as f64),
            }
        };
        let mut parts: Vec<EthPart> = PARTS
            .iter()
            .map(|(name, kinds)| part(name, &|k| kinds.contains(&k)))
            .collect();
        parts.push(part("Diğer", &|k| !known(k)));
        parts.retain(|p| p.transactions > 0);
        parts
    }

    /// The Turbo credits spent, in SOL at Turbo's SOL price (what the credits cost in SOL); `None` without
    /// [`MainnetPrices`].
    pub fn sol(&self) -> Option<f64> {
        let per_sol = amount(&self.mainnet.as_ref()?.winc_per_sol);
        (per_sol > 0.0).then(|| amount(&self.totals.winc) / per_sol)
    }

    /// The run's gas at Ethereum mainnet's gas price: (ETH, USD at the ETH rate). An estimate: the gas is
    /// what the contracts used, the price is mainnet's on the run's day.
    pub fn mainnet_gas_estimate(&self) -> Option<(f64, f64)> {
        let price = amount(&self.mainnet.as_ref()?.gas_price_wei);
        let eth = amount(&self.totals.gas) * price / WEI_PER_ETH;
        Some((eth, eth * self.rates.eth_usd))
    }

    /// The totals in ETH, credits and USD, and per counted ballot (`None` when nothing was counted).
    pub fn costs(&self, counted: usize) -> Costs {
        let eth = amount(&self.totals.fee_wei) / WEI_PER_ETH;
        let credits = amount(&self.totals.winc) / WINC_PER_CREDIT;
        let total = Cost {
            eth,
            credits,
            usd_eth: eth * self.rates.eth_usd,
            usd_credits: credits * self.rates.credit_usd,
        };
        let per_ballot = (counted > 0).then(|| {
            let n = counted as f64;
            Cost {
                eth: total.eth / n,
                credits: total.credits / n,
                usd_eth: total.usd_eth / n,
                usd_credits: total.usd_credits / n,
            }
        });
        Costs { total, per_ballot }
    }
}

/// A decimal amount of the file (wei, winc, bytes) as a float for display; 0 if it is not a number.
pub fn amount(text: &str) -> f64 {
    text.parse::<u128>().map_or(0.0, |x| x as f64)
}

/// wei → ETH.
pub fn eth(wei: &str) -> f64 {
    amount(wei) / WEI_PER_ETH
}

/// winc → Turbo credits.
pub fn credits(winc: &str) -> f64 {
    amount(winc) / WINC_PER_CREDIT
}

/// The spending in ETH and credits, and their USD values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cost {
    pub eth: f64,
    pub credits: f64,
    pub usd_eth: f64,
    pub usd_credits: f64,
}

impl Cost {
    pub fn usd(&self) -> f64 {
        self.usd_eth + self.usd_credits
    }
}

/// [`SpendingFile::costs`]'s answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Costs {
    pub total: Cost,
    pub per_ballot: Option<Cost>,
}

/// A USD rate's source in Turkish: "canlı" or "tahmin (yerel kur, <day>)".
pub fn source_tr(source: RateSource, local_date: &str) -> String {
    match source {
        RateSource::Live => "canlı".into(),
        RateSource::Local => format!("tahmin (yerel kur, {local_date})"),
    }
}

/// Another value's source (a gas price, winc per SOL): "canlı" or "tahmin (yerel değer, <day>)".
pub fn value_source_tr(source: RateSource, local_date: &str) -> String {
    match source {
        RateSource::Live => "canlı".into(),
        RateSource::Local => format!("tahmin (yerel değer, {local_date})"),
    }
}

/// The unit of the Ethereum amounts in the reports: Sepolia's ETH is named apart, it is no real money.
pub fn eth_unit(profile: &str) -> &'static str {
    if profile == "sepolia" {
        "SepoliaETH"
    } else {
        "ETH"
    }
}

/// Test networks: Sepolia and Anvil for Ethereum, turbo-dev and ArLocal for Arweave. Their spending is no
/// real money; its USD value is at the main network's rate, an estimate.
pub fn eth_is_test(profile: &str) -> bool {
    profile != "mainnet"
}

pub fn arweave_is_test(profile: &str) -> bool {
    profile != "arweave-mainnet"
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use zkv_db::spending::{ChainTx, Uploads};

    /// Two transactions and one kind of upload, with 2026-12-20's local rates.
    pub(crate) fn sample() -> SpendingFile {
        let tx = |kind: &str, gas: u64, price: u128, b: u8| ChainTx {
            profile: "anvil".into(),
            kind: kind.into(),
            tx_hash: [b; 32],
            gas_used: gas,
            gas_price_wei: price,
            fee_wei: u128::from(gas) * price,
        };
        let mut uploads = BTreeMap::new();
        uploads.insert(
            "ballot-proof".to_owned(),
            Uploads {
                items: 4,
                uploaded: 4,
                unrecorded: 0,
                bytes: 1_600_000,
                winc: 2_000_000_000_000,
            },
        );
        SpendingFile::new(
            Spending {
                transactions: vec![
                    tx("register", 100_000, 1_000_000_000, 1),
                    tx("sstore2_write", 900_000, 1_000_000_000, 2),
                ],
                uploads,
            },
            UsdRates {
                eth_usd: 1_560.0,
                eth_source: RateSource::Local,
                credit_usd: 3.31,
                credit_source: RateSource::Local,
                read_at: None,
                local_date: "2026-12-20".into(),
            },
            Some(zk_pqc_voting_admin_api::prices::mainnet_prices(
                None, None, None, 0,
            )),
        )
    }

    #[test]
    fn ethereum_spending_is_split_into_items() {
        let mut s = sample();
        let parts = s.parts();
        assert_eq!(parts.len(), 2, "no nullifier transaction, no such row");
        assert_eq!(
            (parts[0].name, parts[0].transactions, parts[0].gas),
            ("Sonuç paketi (SSTORE2)", 1, 900_000)
        );
        assert_eq!(parts[1].fee_wei, 100_000 * 1_000_000_000);
        assert_eq!(parts[0].inclusion_s, None);
        // Two kinds in one item: their mean over all transactions. Another kind goes under "Diğer".
        for (kind, gas) in [
            ("nullifiers_record", 7),
            ("nullifiers_close", 3),
            ("new", 1),
        ] {
            let mut t = s.transactions[0].clone();
            t.kind = kind.into();
            t.gas_used = gas;
            s.transactions.push(t);
        }
        for (kind, transactions, seconds) in
            [("nullifiers_record", 3, 40.0), ("nullifiers_close", 1, 8.0)]
        {
            let i = Inclusion {
                transactions,
                seconds,
            };
            s.inclusion.insert(kind.into(), i);
        }
        let parts = s.parts();
        assert_eq!((parts[2].gas, parts[2].inclusion_s), (10, Some(12.0)));
        assert_eq!((parts[3].name, parts[3].gas), ("Diğer", 1));
        let all: u64 = parts.iter().map(|p| p.gas).sum();
        assert_eq!(all, 1_000_011);
        // It is kept in the file; a file from before phase 14 has none and still reads.
        let text = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<SpendingFile>(&text).unwrap(), s);
        assert!(
            !serde_json::to_string(&sample())
                .unwrap()
                .contains("inclusion")
        );
        assert_eq!(
            (eth_unit("sepolia"), eth_unit("anvil")),
            ("SepoliaETH", "ETH")
        );
    }

    #[test]
    fn totals_and_costs_per_ballot() {
        let s = sample();
        assert_eq!(s.totals.transactions, 2);
        assert_eq!(s.totals.gas, "1000000");
        assert_eq!(s.totals.fee_wei, "1000000000000000");
        assert_eq!(s.transactions[0].hash, format!("0x{}", "01".repeat(32)));
        let c = s.costs(4);
        // 10^6 gas × 1 gwei = 0.001 ETH = 1.56 USD; 2 credits = 6.62 USD.
        assert!((c.total.eth - 0.001).abs() < 1e-15);
        assert!((c.total.usd() - (1.56 + 6.62)).abs() < 1e-9);
        let p = c.per_ballot.unwrap();
        assert!((p.credits - 0.5).abs() < 1e-12 && (p.usd() - 8.18 / 4.0).abs() < 1e-9);
        assert_eq!(s.costs(0).per_ballot, None);
        // 2 credits at 18.738… × 10^12 winc per SOL; 10^6 gas at 0.1 gwei = 0.0001 ETH = 0.156 USD.
        assert!((s.sol().unwrap() - 2e12 / 18_738_207_433_997.0).abs() < 1e-12);
        let (eth, usd) = s.mainnet_gas_estimate().unwrap();
        assert!((eth - 0.0001).abs() < 1e-15 && (usd - 0.156).abs() < 1e-9);
        let mut old = s.clone();
        old.mainnet = None;
        assert_eq!((old.sol(), old.mainnet_gas_estimate()), (None, None));
        // A file from before phase 13 has no "mainnet": it still reads.
        let text = serde_json::to_string(&old).unwrap();
        assert!(!text.contains("mainnet"));
        assert_eq!(serde_json::from_str::<SpendingFile>(&text).unwrap(), old);
    }

    #[test]
    fn the_file_round_trips() {
        let s = sample();
        let back: SpendingFile =
            serde_json::from_slice(&serde_json::to_vec_pretty(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        assert_eq!(
            source_tr(RateSource::Local, "2026-12-20"),
            "tahmin (yerel kur, 2026-12-20)"
        );
    }
}
