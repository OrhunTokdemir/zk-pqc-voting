// SPDX-License-Identifier: MIT OR Apache-2.0

//! `devtool estimate`: what writing an election to Sepolia takes, before anything is sent there
//! (docs/decisions.md, "Faz 14"). The writes run on a local copy (anvil-fork) of the network as it is now, under
//! its own rules (Amsterdam since 2026-10-06), so the gas is what the contracts really use; the fee is that gas at
//! the network's current price. The same writes on an empty local chain under Osaka's rules give the gas on
//! mainnet today. Read-only towards every network; no key is used.
//!
//! What is written is not an election: the packet is random bytes of the largest size measured for the profile
//! ([`packet_bytes`]), the nullifiers are random values, one per voter (everybody votes). The contracts look at
//! neither, so the gas is that of a real election of that size, or a little more.

use std::fmt::Write as _;
use std::path::Path;

use serde::{Deserialize, Serialize};
use zk_pqc_voting_admin_api::prices::MainnetPrices;
use zk_pqc_voting_aggregator::chain_cmd::Paths;
use zkv_api::admin::UsdRates;
use zkv_chain::client::Spent;
use zkv_chain::guard::margin;
use zkv_chain::preview::Preview;
use zkv_chain::profile::SEPOLIA_CHAIN_ID;
use zkv_chain::{Fork, Settings, units};
use zkv_config::Config;
use zkv_core::ElectionId;

use crate::args::{Estimate, Profile};
use crate::charts::grouped;
use crate::spending::{source_tr, value_source_tr};
use crate::tables::sig;

/// The format name written into the JSON file.
pub const ESTIMATE_FORMAT: &str = "zkv-devtool-estimate/v1";

/// The largest result packet measured (docs/METRICS.md): BabyBear⁴ with two or more groups 369,772 B (64 to 1,024
/// voters; a run's own differs by a few KB), one group alone (up to 32 ballots) 432,380 B; BabyBear⁸ has no proof
/// on Ethereum, 3,413 B.
pub fn packet_bytes(profile: Profile, voters: usize) -> usize {
    match profile {
        Profile::BabyBear8 => 3_413,
        Profile::BabyBear4 if voters <= 32 => 432_380,
        Profile::BabyBear4 => 369_772,
    }
}

/// Transactions and gas of one part of the writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub transactions: usize,
    pub gas: u64,
}

impl Part {
    /// The transactions of `spent` whose kind starts with one of `kinds`.
    fn of(spent: &[&Spent], kinds: &[&str]) -> Self {
        let mut p = Self::default();
        for tx in spent.iter().flat_map(|s| &s.txs) {
            if kinds.iter().any(|k| tx.kind.starts_with(k)) {
                p.transactions += 1;
                p.gas += tx.gas_used;
            }
        }
        p
    }
}

/// The writes of one election under one network's rules, by part.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parts {
    /// The result packet's chunks as SSTORE2 contracts.
    pub packet: Part,
    /// The packet's record in `ProofRegistry`.
    pub register: Part,
    /// The nullifiers in `NullifierRegistry`, the closing included.
    pub nullifiers: Part,
}

impl Parts {
    fn of(packet: &Spent, nullifiers: &Spent) -> Self {
        let all = [packet, nullifiers];
        Self {
            packet: Part::of(&all, &["sstore2"]),
            register: Part::of(&all, &["register"]),
            nullifiers: Part::of(&all, &["nullifiers"]),
        }
    }

    pub fn total(&self) -> Part {
        let all = [self.packet, self.register, self.nullifiers];
        Part {
            transactions: all.iter().map(|p| p.transactions).sum(),
            gas: all.iter().map(|p| p.gas).sum(),
        }
    }
}

/// One election of the estimate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Case {
    pub voters: usize,
    /// `babybear4` or `babybear8`.
    pub profile: String,
    /// `batch` or `slots`.
    pub nullifiers: String,
    pub packet_bytes: usize,
    /// On the copy of Sepolia.
    pub sepolia: Parts,
    /// The same writes under Osaka's rules (mainnet today).
    pub osaka: Parts,
    /// The Sepolia gas at the price now, with the guard's 20 % margin, wei: what the wallet needs.
    pub cost_wei: String,
}

/// The whole estimate (`--json FILE`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EstimateFile {
    /// [`ESTIMATE_FORMAT`].
    pub format: String,
    /// The Sepolia block copied, and Sepolia's gas price then.
    pub block: u64,
    pub gas_price_wei: String,
    /// Deploying the contracts, when Sepolia does not have them yet (once, not per election).
    pub deployment: Option<Part>,
    /// `SEPOLIA_BUDGET_ETH`: what one approval allows an election, wei.
    pub step_wei: String,
    /// `SEPOLIA_MAX_GAS_GWEI`, wei.
    pub price_cap_wei: String,
    pub cases: Vec<Case>,
    pub rates: UsdRates,
    pub mainnet: MainnetPrices,
}

/// Random-looking bytes without zeros (a proof has few; a zero byte is cheaper calldata).
fn noise(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x as u8) | 1
        })
        .collect()
}

/// The writes of every case on one local chain, in the order of [`cases`]. The packet does not depend on the
/// mode, so it is written once per size and profile; each list goes under an election id of its own.
async fn measure(on: &Preview, e: &Estimate) -> Result<Vec<Parts>, String> {
    let id = || ElectionId::random().map_err(|e| e.to_string());
    let mut out = Vec::new();
    for &profile in &e.profiles {
        for &voters in &e.voters {
            let packet = noise(packet_bytes(profile, voters), 7);
            let packet = on
                .write_packet(&id()?, packet)
                .await
                .map_err(|e| e.to_string())?;
            let list = noise(32 * voters, 11).as_chunks::<32>().0.to_vec();
            for &mode in &e.nullifiers {
                let spent = on
                    .write_nullifiers(&id()?, &list, mode)
                    .await
                    .map_err(|e| e.to_string())?;
                out.push(Parts::of(&packet, &spent));
            }
        }
    }
    Ok(out)
}

/// Runs the estimate. Refused in CI (it reads a live network).
pub async fn run(config: &Config, root: &Path, e: &Estimate) -> Result<EstimateFile, String> {
    let settings = Settings::from_config(config).map_err(|e| e.to_string())?;
    if settings.ci {
        return Err("estimate reads Sepolia: not in CI".into());
    }
    let paths = Paths::in_repo(root);
    let source = settings.fork_source();
    // The network's prices, its copy with every write, and the same under Osaka's rules: independent of each
    // other, so at the same time.
    let sepolia = async {
        let copy = Preview::of(
            &source,
            None,
            &paths.artifacts,
            &paths.deployments,
            settings.address_overrides,
        )
        .await
        .map_err(|e| e.to_string())?;
        if copy.chain_id != SEPOLIA_CHAIN_ID {
            return Err(format!(
                "ETH_FORK_URL is chain {}, the estimate copies Sepolia",
                copy.chain_id
            ));
        }
        let parts = measure(&copy, e).await?;
        Ok((copy, parts))
    };
    let osaka = async {
        let empty = Preview::empty(Fork::Osaka, &paths.artifacts)
            .await
            .map_err(|e| e.to_string())?;
        measure(&empty, e).await
    };
    let (sepolia, osaka, prices) = tokio::join!(sepolia, osaka, crate::scenario::prices(config));
    let ((copy, sepolia), osaka, (rates, mainnet)) = (sepolia?, osaka?, prices?);
    let mut cases = Vec::new();
    let mut measured = sepolia.into_iter().zip(osaka);
    for &profile in &e.profiles {
        for &voters in &e.voters {
            for mode in &e.nullifiers {
                let (sepolia, osaka) = measured.next().ok_or("a case without its figures")?;
                cases.push(Case {
                    voters,
                    profile: profile.as_str().into(),
                    nullifiers: mode.as_str().into(),
                    packet_bytes: packet_bytes(profile, voters),
                    sepolia,
                    osaka,
                    cost_wei: margin(u128::from(sepolia.total().gas) * copy.gas_price_wei)
                        .to_string(),
                });
            }
        }
    }
    Ok(EstimateFile {
        format: ESTIMATE_FORMAT.into(),
        block: copy.block,
        gas_price_wei: copy.gas_price_wei.to_string(),
        deployment: copy
            .deployment
            .as_ref()
            .map(|spent| Part::of(&[spent], &["deploy"])),
        step_wei: settings.sepolia_budget_wei.to_string(),
        price_cap_wei: settings.sepolia_max_fee_wei.to_string(),
        cases,
        rates,
        mainnet,
    })
}

/// A decimal amount of the file; 0 if it is not a number.
fn wei(text: &str) -> u128 {
    text.parse().unwrap_or(0)
}

fn eth(wei: u128) -> f64 {
    wei as f64 / 1e18
}

/// `0,1`: an amount of the configuration, exactly.
fn exact_eth(wei: u128) -> String {
    units::format(wei, units::ETH).replace('.', ",")
}

/// The highest gas price (gwei) at which `gas`, with the guard's margin, fits `limit_wei`.
fn price_that_fits(gas: u64, limit_wei: u128) -> f64 {
    limit_wei as f64 / (gas.max(1) as f64 * 1.2) / 1e9
}

/// The estimate as Turkish Markdown: for the terminal, and to paste into docs/METRICS.md.
pub fn text(f: &EstimateFile) -> String {
    let price = wei(&f.gas_price_wei);
    let mainnet_price = wei(&f.mainnet.gas_price_wei);
    let usd = f.rates.eth_usd;
    let gwei = |w: u128| sig(w as f64 / 1e9, 3);
    let mut m = String::new();
    let _ = writeln!(
        m,
        "Sepolia tahmini (anvil-fork: Sepolia'nın {}. bloğunun yerel kopyası, Amsterdam kuralları; ağa hiçbir şey \
         gönderilmedi).\n\n\
         - Sepolia gas fiyatı şu an {} gwei (taban ücret ve bahşiş); dakikalar içinde kat kat değişebilir. SepoliaETH test parasıdır; USD karşılığı ana ağ kuruyla bir tahmindir \
         (1 ETH = {} USD, {}).\n\
         - Ana ağ gas fiyatı {} gwei ({}). \"Ana ağ, bugün\" Osaka kurallarıyla ölçülen gas'tır; \"Glamsterdam \
         sonrası\" Sepolia'daki gas'ın ana ağ fiyatıyla karşılığıdır.\n\
         - SepoliaETH sütunu %20 pay içerir (harcama sınırı da böyle hesaplar).",
        f.block,
        gwei(price),
        grouped(usd, 2, '.'),
        source_tr(f.rates.eth_source, &f.rates.local_date),
        gwei(mainnet_price),
        value_source_tr(f.mainnet.gas_price_source, &f.mainnet.local_date),
    );
    let fee = |gas: u64| margin(u128::from(gas) * price);
    let on_mainnet = |gas: u64| {
        let e = eth(u128::from(gas) * mainnet_price);
        format!("{} ETH ≈ {} USD", sig(e, 3), sig(e * usd, 3))
    };
    if let Some(d) = &f.deployment {
        let _ = writeln!(
            m,
            "- Sözleşmeler Sepolia'da henüz yok. Kurulum bir kez yapılır: {} işlem, {} gas, {} SepoliaETH.",
            d.transactions,
            grouped(d.gas as f64, 0, '.'),
            sig(eth(fee(d.gas)), 3)
        );
    }
    for c in &f.cases {
        let profile = if c.profile == "babybear8" {
            "BabyBear⁸"
        } else {
            "BabyBear⁴"
        };
        let _ = writeln!(
            m,
            "\n**{} seçmen, {profile}, N_e listesi `{}`** (paket en çok {} bayt)\n\n\
             | Kalem | İşlem | Gas | SepoliaETH | USD karşılığı | Ana ağ, bugün | Ana ağ, Glamsterdam sonrası |\n\
             |---|---|---|---|---|---|---|",
            grouped(c.voters as f64, 0, '.'),
            c.nullifiers,
            grouped(c.packet_bytes as f64, 0, '.'),
        );
        let (s, o) = (&c.sepolia, &c.osaka);
        for (name, s, o) in [
            ("Birleşik ispat paketi (SSTORE2)", s.packet, o.packet),
            ("Kayıt (ProofRegistry)", s.register, o.register),
            (
                "N_e listesi (NullifierRegistry)",
                s.nullifiers,
                o.nullifiers,
            ),
            ("**Toplam**", s.total(), o.total()),
        ] {
            // BabyBear⁸ has no proof on Ethereum: its packet is the signed result alone.
            let name = if c.profile == "babybear8" && name.starts_with("Birleşik") {
                "Sonuç paketi, ispatsız (SSTORE2)"
            } else {
                name
            };
            let e = eth(fee(s.gas));
            let _ = writeln!(
                m,
                "| {name} | {} | {} | {} | {} | {} gas, {} | {} |",
                s.transactions,
                grouped(s.gas as f64, 0, '.'),
                sig(e, 3),
                sig(e * usd, 3),
                grouped(o.gas as f64, 0, '.'),
                on_mainnet(o.gas),
                on_mainnet(s.gas),
            );
        }
        let _ = writeln!(
            m,
            "\nBir onay seçime en çok {} SepoliaETH harcatır; bu yazım o sınıra {} gwei'e kadar sığar (gas fiyatı üst \
             sınırı {} gwei).",
            exact_eth(wei(&f.step_wei)),
            sig(price_that_fits(s.total().gas, wei(&f.step_wei)), 3),
            gwei(wei(&f.price_cap_wei)),
        );
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use zk_pqc_voting_admin_api::prices::{mainnet_prices, rates};
    use zkv_chain::client::SentTx;

    fn spent(txs: &[(&'static str, u64)]) -> Spent {
        Spent {
            txs: txs
                .iter()
                .map(|(kind, gas_used)| SentTx {
                    what: (*kind).into(),
                    kind,
                    profile: "anvil-fork",
                    hash: Default::default(),
                    gas_used: *gas_used,
                    gas_price_wei: 1,
                    fee_wei: u128::from(*gas_used),
                })
                .collect(),
        }
    }

    #[test]
    fn writes_are_split_into_packet_register_and_nullifiers() {
        let p = Parts::of(
            &spent(&[
                ("sstore2_write", 30),
                ("sstore2_write", 20),
                ("register", 5),
            ]),
            &spent(&[("nullifiers_record", 3), ("nullifiers_close", 2)]),
        );
        let part = |transactions, gas| Part { transactions, gas };
        assert_eq!((p.packet, p.register), (part(2, 50), part(1, 5)));
        assert_eq!((p.nullifiers, p.total()), (part(2, 5), part(5, 60)));
    }

    #[test]
    fn the_packet_grows_only_for_a_single_group() {
        assert_eq!(packet_bytes(Profile::BabyBear4, 32), 432_380);
        assert_eq!(packet_bytes(Profile::BabyBear4, 33), 369_772);
        assert_eq!(packet_bytes(Profile::BabyBear4, 1024), 369_772);
        assert_eq!(packet_bytes(Profile::BabyBear8, 64), 3_413);
    }

    /// 100 M gas at 1 gwei = 0.1 ETH, with the margin 0.12; the limit of 0.1 fits up to 0.833 gwei.
    #[test]
    fn the_text_names_every_part_the_limit_and_mainnet() {
        let part = |transactions, gas| Part { transactions, gas };
        let parts = Parts {
            packet: part(16, 90_000_000),
            register: part(1, 6_000_000),
            nullifiers: part(2, 4_000_000),
        };
        let mut f = EstimateFile {
            format: ESTIMATE_FORMAT.into(),
            block: 7,
            gas_price_wei: "1000000000".into(),
            deployment: Some(part(3, 10_000_000)),
            step_wei: "100000000000000000".into(),
            price_cap_wei: "10000000000".into(),
            cases: vec![Case {
                voters: 64,
                profile: "babybear4".into(),
                nullifiers: "batch".into(),
                packet_bytes: 369_772,
                sepolia: parts,
                osaka: Parts::default(),
                cost_wei: "0".into(),
            }],
            rates: rates(Some(1_000.0), None, 0),
            mainnet: mainnet_prices(None, None, Some(1_000_000_000), 0),
        };
        let t = text(&f);
        assert!(
            t.contains("| Birleşik ispat paketi (SSTORE2) | 16 | 90.000.000 | 0,108 | 108 |"),
            "{t}"
        );
        assert!(
            t.contains("| Kayıt (ProofRegistry) | 1 |")
                && t.contains("| N_e listesi (NullifierRegistry) | 2 |")
        );
        assert!(
            t.contains("| **Toplam** | 19 | 100.000.000 | 0,120 | 120 |"),
            "{t}"
        );
        // The same gas at mainnet's 1 gwei, without the margin.
        assert!(t.contains("0,100 ETH ≈ 100 USD |"), "{t}");
        assert!(
            t.contains("en çok 0,1 SepoliaETH") && t.contains("0,833 gwei'e kadar"),
            "{t}"
        );
        assert!(
            t.contains("henüz yok") && t.contains("3 işlem, 10.000.000 gas, 0,0120 SepoliaETH")
        );
        // With the contracts there, and without a proof on Ethereum.
        f.deployment = None;
        f.cases[0].profile = "babybear8".into();
        let t = text(&f);
        assert!(!t.contains("henüz yok") && t.contains("Sonuç paketi, ispatsız"));
    }
}
