// SPDX-License-Identifier: MIT OR Apache-2.0

//! Gas and ETH prices from the Etherscan V2 API, for cost reports (adapted from
//! `eth-data-storage-cost@5755c00`, `crates/proof-store/src/gas_oracle.rs`).
//!
//! - gas oracle (`gastracker/gasoracle`): safe / proposed / fast prices; mainnet only in practice;
//! - `proxy/eth_gasPrice`: the node's price, on chains without the oracle (Sepolia);
//! - `stats/ethprice`: ETH in USD.
//!
//! The API key travels in the query string (Etherscan's only way), so request errors are reported
//! without their URL. Prices are exact integers in wei; only the USD figure is a float (display only).

use alloy::transports::http::reqwest::{self, Url};
use serde::Deserialize;

use crate::Error;
use crate::secret::Secret;
use crate::units;

pub const ETHERSCAN_V2: &str = "https://api.etherscan.io/v2/api";

/// The oracle's three tiers and base fee, in wei.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GasOracle {
    pub last_block: u64,
    pub safe_wei: u128,
    pub propose_wei: u128,
    pub fast_wei: u128,
    pub base_fee_wei: u128,
}

#[derive(Deserialize)]
struct Envelope {
    status: Option<String>,
    message: Option<String>,
    result: serde_json::Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct OracleResult {
    last_block: String,
    safe_gas_price: String,
    propose_gas_price: String,
    fast_gas_price: String,
    #[serde(rename = "suggestBaseFee")]
    suggest_base_fee: String,
}

#[derive(Deserialize)]
struct EthPriceResult {
    ethusd: String,
}

fn bad(what: &str, detail: impl core::fmt::Display) -> Error {
    Error::Rpc(format!("Etherscan {what}: {detail}"))
}

/// A gwei decimal as Etherscan writes it (`"0.496839934"`, sometimes with more digits than gwei has:
/// those are cut off) → wei.
fn gwei(text: &str) -> Option<u128> {
    let t = text.trim();
    let t = match t.split_once('.') {
        Some((i, f)) if f.len() > units::GWEI as usize => {
            format!("{i}.{}", &f[..units::GWEI as usize])
        }
        _ => t.to_owned(),
    };
    units::parse(&t, units::GWEI)
}

/// The `result` of a successful `status = "1"` reply; errors carry Etherscan's message.
fn ok_result(body: &str, what: &str) -> Result<serde_json::Value, Error> {
    let e: Envelope = serde_json::from_str(body).map_err(|e| bad(what, e))?;
    if e.status.as_deref() != Some("1") {
        // On errors `result` is a human-readable string ("Invalid API Key", "Max rate limit reached").
        return Err(bad(
            what,
            format!("{} ({})", e.message.unwrap_or_default(), e.result),
        ));
    }
    Ok(e.result)
}

pub fn parse_oracle(body: &str) -> Result<GasOracle, Error> {
    let r: OracleResult =
        serde_json::from_value(ok_result(body, "gas oracle")?).map_err(|e| bad("gas oracle", e))?;
    let p = |s: &str| gwei(s).ok_or_else(|| bad("gas oracle", "not a price"));
    Ok(GasOracle {
        last_block: r
            .last_block
            .trim()
            .parse()
            .map_err(|e| bad("gas oracle", e))?,
        safe_wei: p(&r.safe_gas_price)?,
        propose_wei: p(&r.propose_gas_price)?,
        fast_wei: p(&r.fast_gas_price)?,
        base_fee_wei: p(&r.suggest_base_fee)?,
    })
}

/// `{"jsonrpc":"2.0","id":73,"result":"0x…"}` (hex wei); error bodies come back as errors.
pub fn parse_proxy_gas_price(body: &str) -> Result<u128, Error> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| bad("eth_gasPrice", e))?;
    if let Some(hex) = v
        .get("result")
        .and_then(serde_json::Value::as_str)
        .and_then(|r| r.strip_prefix("0x"))
    {
        return u128::from_str_radix(hex, 16).map_err(|e| bad("eth_gasPrice", e));
    }
    let msg = v
        .get("error")
        .or_else(|| v.get("result"))
        .cloned()
        .unwrap_or(v);
    Err(bad("eth_gasPrice", msg))
}

/// ETH in USD.
pub fn parse_eth_price(body: &str) -> Result<f64, Error> {
    let r: EthPriceResult =
        serde_json::from_value(ok_result(body, "ethprice")?).map_err(|e| bad("ethprice", e))?;
    r.ethusd.trim().parse().map_err(|e| bad("ethprice", e))
}

/// A client for one API key.
pub struct Etherscan {
    client: reqwest::Client,
    key: Secret,
}

impl Etherscan {
    pub fn new(key: Secret) -> Self {
        Self {
            client: reqwest::Client::new(),
            key,
        }
    }

    async fn get(&self, what: &str, params: &[(&str, String)]) -> Result<String, Error> {
        let mut url = Url::parse(ETHERSCAN_V2).map_err(|e| bad(what, e))?;
        url.query_pairs_mut()
            .extend_pairs(params.iter().map(|(k, v)| (*k, v.as_str())))
            .append_pair("apikey", self.key.expose());
        let resp = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|e| bad(what, e.without_url()))?;
        resp.text().await.map_err(|e| bad(what, e.without_url()))
    }

    pub async fn gas_oracle(&self, chain_id: u64) -> Result<GasOracle, Error> {
        let params = [
            ("chainid", chain_id.to_string()),
            ("module", "gastracker".into()),
            ("action", "gasoracle".into()),
        ];
        parse_oracle(&self.get("gas oracle", &params).await?)
    }

    pub async fn gas_price(&self, chain_id: u64) -> Result<u128, Error> {
        let params = [
            ("chainid", chain_id.to_string()),
            ("module", "proxy".into()),
            ("action", "eth_gasPrice".into()),
        ];
        parse_proxy_gas_price(&self.get("eth_gasPrice", &params).await?)
    }

    /// ETH in USD (the price is the same on every chain id; mainnet's is asked).
    pub async fn eth_usd(&self) -> Result<f64, Error> {
        let params = [
            ("chainid", "1".to_owned()),
            ("module", "stats".into()),
            ("action", "ethprice".into()),
        ];
        parse_eth_price(&self.get("ethprice", &params).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real reply's shape (values from the source repository's fixture).
    const ORACLE: &str = r#"{"status":"1","message":"OK","result":{"LastBlock":"23467872","SafeGasPrice":"0.496839934","ProposeGasPrice":"0.496840168","FastGasPrice":"0.55411917","suggestBaseFee":"0.4968399341","gasUsedRatio":"0.40,0.78"}}"#;

    #[test]
    fn parses_the_oracle_exactly() {
        let o = parse_oracle(ORACLE).unwrap();
        assert_eq!(o.last_block, 23_467_872);
        assert_eq!(o.safe_wei, 496_839_934);
        assert_eq!(o.propose_wei, 496_840_168);
        assert_eq!(o.fast_wei, 554_119_170);
        assert_eq!(o.base_fee_wei, 496_839_934); // the 10th decimal is below one wei
    }

    #[test]
    fn errors_carry_etherscans_message() {
        let e = parse_oracle(r#"{"status":"0","message":"NOTOK","result":"Invalid API Key"}"#)
            .unwrap_err();
        assert!(e.to_string().contains("Invalid API Key"));
        assert!(
            parse_eth_price(
                r#"{"status":"0","message":"NOTOK","result":"Max rate limit reached"}"#
            )
            .is_err()
        );
    }

    #[test]
    fn parses_proxy_price_and_eth_price() {
        assert_eq!(
            parse_proxy_gas_price(r#"{"jsonrpc":"2.0","id":73,"result":"0x3b9aca00"}"#).unwrap(),
            1_000_000_000
        );
        assert!(
            parse_proxy_gas_price(
                r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"x"}}"#
            )
            .is_err()
        );
        let usd = parse_eth_price(
            r#"{"status":"1","message":"OK","result":{"ethbtc":"0.03","ethbtc_timestamp":"1","ethusd":"3120.55","ethusd_timestamp":"1"}}"#,
        )
        .unwrap();
        assert!((usd - 3120.55).abs() < 1e-9);
    }
}
