// SPDX-License-Identifier: MIT OR Apache-2.0

//! USD rates for the election report (docs/decisions.md, "Harcamaların USD karşılığı" and "Harcamaların
//! kaydı"): ETH from Coinbase's public spot price, the Turbo credit from Turbo's payment service. Neither
//! needs a key, and no request carries anything about an election. A rate that cannot be read is replaced by
//! the project's fixed value of [`LOCAL_DATE`] and marked [`RateSource::Local`] (an estimate). With
//! `PRICE_FEED=off` (CI, the end-to-end test) nothing is asked at all.
//!
//! For devtool's experiment reports, [`Prices::mainnet`] also reads what a test-network run would cost on the
//! main networks ([`MainnetPrices`]: SOL in USD, winc per SOL, Ethereum mainnet's gas price), with local
//! values of [`LOCAL_MAINNET_DATE`] in the same way.
//!
//! Answers are kept [`FRESH`] long, so opening reports does not hammer the services; a failed read is
//! retried after [`RETRY`].

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use alloy::transports::http::reqwest;
use serde::{Deserialize, Serialize};
use zkv_api::admin::{RateSource, UsdRates};

/// The day the local values were read.
pub const LOCAL_DATE: &str = "2026-12-20";
/// USD per ETH on [`LOCAL_DATE`] (CoinGecko 1,559.42; Coinbase 1,560.30).
pub const LOCAL_ETH_USD: f64 = 1_560.0;
/// USD per Turbo credit (10^12 winc) on [`LOCAL_DATE`] (1 USD = 302,120,335,594 winc, Turbo's 35 %
/// infrastructure fee included).
pub const LOCAL_CREDIT_USD: f64 = 3.31;

/// ETH in USD.
pub const COINBASE_ETH_USD: &str = "https://api.coinbase.com/v2/prices/ETH-USD/spot";
/// How many winc 100 US cents buy (fees included). The production service: test credits of turbo-dev have
/// no price of their own.
pub const TURBO_WINC_PER_USD: &str = "https://payment.ardrive.io/v1/price/usd/100";

/// The day the local values of [`MainnetPrices`] were read.
pub const LOCAL_MAINNET_DATE: &str = "2026-12-22";
/// USD per SOL on [`LOCAL_MAINNET_DATE`] (Coinbase 57.38).
pub const LOCAL_SOL_USD: f64 = 57.38;
/// winc one SOL buys on [`LOCAL_MAINNET_DATE`] (Turbo's payment service, its 35 % infrastructure fee
/// taken off).
pub const LOCAL_WINC_PER_SOL: u128 = 18_738_207_433_997;
/// Ethereum mainnet's gas price on [`LOCAL_MAINNET_DATE`], wei (`eth_gasPrice` answered 99,950,746 wei,
/// about 0.1 gwei; rounded).
pub const LOCAL_MAINNET_GAS_PRICE_WEI: u128 = 100_000_000;

/// SOL in USD.
pub const COINBASE_SOL_USD: &str = "https://api.coinbase.com/v2/prices/SOL-USD/spot";
/// How many winc one SOL (10^9 lamports) buys, fees included.
pub const TURBO_WINC_PER_SOL: &str = "https://payment.ardrive.io/v1/price/solana/1000000000";
/// A public Ethereum mainnet JSON-RPC endpoint that needs no key. Only `eth_chainId` and `eth_gasPrice`
/// are asked: nothing about an election or an account. The operator's own mainnet RPC address is never
/// used here (it can hold an API key).
pub const PUBLIC_MAINNET_RPC: &str = "https://ethereum-rpc.publicnode.com";

/// winc in one Turbo credit.
const WINC_PER_CREDIT: f64 = 1e12;
const TIMEOUT: Duration = Duration::from_secs(5);
pub const FRESH: Duration = Duration::from_secs(10 * 60);
pub const RETRY: Duration = Duration::from_secs(60);

/// `{"data":{"amount":"1537.85","base":"ETH","currency":"USD"}}` → 1537.85.
pub fn parse_coinbase(body: &str) -> Option<f64> {
    parse_coinbase_of(body, "ETH")
}

/// `{"winc":"307424693223", …}` (what one USD buys) → USD per credit (3.2529…).
pub fn parse_turbo(body: &str) -> Option<f64> {
    #[derive(Deserialize)]
    struct Body {
        winc: String,
    }
    let b: Body = serde_json::from_str(body).ok()?;
    let winc: u128 = b.winc.parse().ok()?;
    positive(WINC_PER_CREDIT / winc as f64)
}

/// `{"data":{"amount":"57.38","base":"SOL","currency":"USD"}}` → 57.38 (Coinbase's spot price of `base`).
pub fn parse_coinbase_of(body: &str, base: &str) -> Option<f64> {
    #[derive(Deserialize)]
    struct Data {
        amount: String,
        base: String,
        currency: String,
    }
    #[derive(Deserialize)]
    struct Body {
        data: Data,
    }
    let b: Body = serde_json::from_str(body).ok()?;
    if b.data.base != base || b.data.currency != "USD" {
        return None;
    }
    positive(b.data.amount.parse().ok()?)
}

/// `{"winc":"18738207433997", …}` (what one SOL buys) → 18738207433997.
pub fn parse_turbo_winc(body: &str) -> Option<u128> {
    #[derive(Deserialize)]
    struct Body {
        winc: String,
    }
    let b: Body = serde_json::from_str(body).ok()?;
    b.winc.parse::<u128>().ok().filter(|&w| w > 0)
}

/// A JSON-RPC answer `{"result":"0x5f5209a"}` → 99950746 (a quantity above zero).
pub fn parse_rpc_quantity(body: &str) -> Option<u128> {
    #[derive(Deserialize)]
    struct Body {
        result: String,
    }
    let b: Body = serde_json::from_str(body).ok()?;
    let hex = b.result.strip_prefix("0x")?;
    u128::from_str_radix(hex, 16).ok().filter(|&q| q > 0)
}

/// What a run on a test network would have cost on the main networks (docs/decisions.md, "Rapor ekleri"):
/// SOL's USD rate, how many Turbo credits one SOL buys, and Ethereum mainnet's gas price, each live or
/// the project's local value of [`LOCAL_MAINNET_DATE`] (an estimate). devtool writes it into the run's
/// `spending.json`, so a report rebuilt later shows the same numbers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MainnetPrices {
    pub sol_usd: f64,
    pub sol_source: RateSource,
    /// winc per SOL, as a decimal integer.
    pub winc_per_sol: String,
    pub winc_per_sol_source: RateSource,
    /// Ethereum mainnet's gas price, wei, as a decimal integer.
    pub gas_price_wei: String,
    pub gas_price_source: RateSource,
    /// When the live values were read (Unix seconds); absent when every value is local.
    pub read_at: Option<u64>,
    /// The day the local values were read (`YYYY-MM-DD`).
    pub local_date: String,
}

/// [`MainnetPrices`] from what could be read (`None` = not read: the local value).
pub fn mainnet_prices(
    sol_usd: Option<f64>,
    winc_per_sol: Option<u128>,
    gas_price_wei: Option<u128>,
    read_at: u64,
) -> MainnetPrices {
    let source = |live: bool| {
        if live {
            RateSource::Live
        } else {
            RateSource::Local
        }
    };
    let any = sol_usd.is_some() || winc_per_sol.is_some() || gas_price_wei.is_some();
    MainnetPrices {
        sol_source: source(sol_usd.is_some()),
        winc_per_sol_source: source(winc_per_sol.is_some()),
        gas_price_source: source(gas_price_wei.is_some()),
        sol_usd: sol_usd.unwrap_or(LOCAL_SOL_USD),
        winc_per_sol: winc_per_sol.unwrap_or(LOCAL_WINC_PER_SOL).to_string(),
        gas_price_wei: gas_price_wei
            .unwrap_or(LOCAL_MAINNET_GAS_PRICE_WEI)
            .to_string(),
        read_at: any.then_some(read_at),
        local_date: LOCAL_MAINNET_DATE.to_owned(),
    }
}

/// A usable rate: finite and above zero.
fn positive(x: f64) -> Option<f64> {
    (x.is_finite() && x > 0.0).then_some(x)
}

/// Rates from what could be read (`None` = not read: the local value).
pub fn rates(eth: Option<f64>, credit: Option<f64>, read_at: u64) -> UsdRates {
    let source = |x: &Option<f64>| match x {
        Some(_) => RateSource::Live,
        None => RateSource::Local,
    };
    UsdRates {
        eth_source: source(&eth),
        credit_source: source(&credit),
        read_at: (eth.is_some() || credit.is_some()).then_some(read_at),
        eth_usd: eth.unwrap_or(LOCAL_ETH_USD),
        credit_usd: credit.unwrap_or(LOCAL_CREDIT_USD),
        local_date: LOCAL_DATE.to_owned(),
    }
}

pub struct Prices {
    /// `None`: `PRICE_FEED=off`.
    http: Option<reqwest::Client>,
    /// The last answer and when it was read; held while a new one is read, so many requests ask once.
    last: tokio::sync::Mutex<Option<(Instant, UsdRates)>>,
}

impl Prices {
    /// Live rates (`PRICE_FEED=live`).
    pub fn live() -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .build()
            .map_err(|e| format!("price client: {e}"))?;
        Ok(Self {
            http: Some(http),
            last: tokio::sync::Mutex::new(None),
        })
    }

    /// Local values only (`PRICE_FEED=off`).
    pub fn off() -> Self {
        Self {
            http: None,
            last: tokio::sync::Mutex::new(None),
        }
    }

    pub async fn rates(&self) -> UsdRates {
        let Some(http) = &self.http else {
            return rates(None, None, 0);
        };
        let mut last = self.last.lock().await;
        if let Some((at, r)) = last.as_ref() {
            let all_live = r.eth_source == RateSource::Live && r.credit_source == RateSource::Live;
            if at.elapsed() < if all_live { FRESH } else { RETRY } {
                return r.clone();
            }
        }
        let (eth, credit) = tokio::join!(
            fetch(http, COINBASE_ETH_USD, parse_coinbase),
            fetch(http, TURBO_WINC_PER_USD, parse_turbo)
        );
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let r = rates(eth, credit, now);
        *last = Some((Instant::now(), r.clone()));
        r
    }

    /// [`MainnetPrices`], read now (not cached: devtool asks once per run). With `PRICE_FEED=off` nothing
    /// is asked and every value is local.
    pub async fn mainnet(&self) -> MainnetPrices {
        let Some(http) = &self.http else {
            return mainnet_prices(None, None, None, 0);
        };
        let (sol, winc, gas) = tokio::join!(
            fetch(http, COINBASE_SOL_USD, |b| parse_coinbase_of(b, "SOL")),
            fetch(http, TURBO_WINC_PER_SOL, parse_turbo_winc),
            mainnet_gas_price(http)
        );
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        mainnet_prices(sol, winc, gas, now)
    }
}

/// Ethereum mainnet's gas price from [`PUBLIC_MAINNET_RPC`], only if the endpoint says it is chain 1.
async fn mainnet_gas_price(http: &reqwest::Client) -> Option<u128> {
    let call = |method: &'static str| async move {
        let res = http
            .post(PUBLIC_MAINNET_RPC)
            .header("content-type", "application/json")
            .body(format!(
                r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":[]}}"#
            ))
            .send()
            .await
            .ok()?;
        if !res.status().is_success() {
            return None;
        }
        parse_rpc_quantity(&res.text().await.ok()?)
    };
    if call("eth_chainId").await? != 1 {
        return None;
    }
    call("eth_gasPrice").await
}

/// One public price, or `None` on any failure (the caller falls back to the local value).
async fn fetch<T>(
    http: &reqwest::Client,
    url: &str,
    parse: impl Fn(&str) -> Option<T>,
) -> Option<T> {
    let res = http.get(url).send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    parse(&res.text().await.ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coinbase_and_turbo_answers_are_read() {
        let eth = r#"{"data":{"amount":"1537.85","base":"ETH","currency":"USD"}}"#;
        assert_eq!(parse_coinbase(eth), Some(1537.85));
        // What 2026-12-21's service answered for 100 cents.
        let turbo =
            r#"{"winc":"307424693223","adjustments":[],"fees":[],"actualPaymentAmount":100}"#;
        let credit = parse_turbo(turbo).unwrap();
        assert!((credit - 3.2529).abs() < 1e-4, "{credit}");
        // The local value is the same computation on 2026-12-20's answer.
        assert!((1e12 / 302_120_335_594.0 - LOCAL_CREDIT_USD).abs() < 0.005);
    }

    #[test]
    fn anything_else_is_no_rate() {
        for body in [
            "",
            "{}",
            r#"{"data":{"amount":"0","base":"ETH","currency":"USD"}}"#,
            r#"{"data":{"amount":"1500","base":"BTC","currency":"USD"}}"#,
            r#"{"data":{"amount":"NaN","base":"ETH","currency":"USD"}}"#,
        ] {
            assert_eq!(parse_coinbase(body), None, "{body}");
        }
        for body in ["", r#"{"winc":"0"}"#, r#"{"winc":"-5"}"#, r#"{"winc":12}"#] {
            assert_eq!(parse_turbo(body), None, "{body}");
        }
    }

    #[test]
    fn missing_rates_fall_back_to_the_local_values() {
        let r = rates(None, Some(3.0), 7);
        assert_eq!(
            (
                r.eth_usd,
                r.eth_source,
                r.credit_usd,
                r.credit_source,
                r.read_at
            ),
            (
                LOCAL_ETH_USD,
                RateSource::Local,
                3.0,
                RateSource::Live,
                Some(7)
            )
        );
        let r = rates(None, None, 7);
        assert_eq!((r.read_at, r.local_date.as_str()), (None, LOCAL_DATE));
    }

    #[test]
    fn mainnet_answers_are_read() {
        // What 2026-12-22's services answered.
        let sol = r#"{"data":{"amount":"57.38","base":"SOL","currency":"USD"}}"#;
        assert_eq!(parse_coinbase_of(sol, "SOL"), Some(57.38));
        assert_eq!(parse_coinbase_of(sol, "ETH"), None);
        assert_eq!(parse_coinbase(sol), None);
        let winc = r#"{"winc":"18738207433997","fees":[],"actualPaymentAmount":"28828011436919"}"#;
        assert_eq!(parse_turbo_winc(winc), Some(LOCAL_WINC_PER_SOL));
        assert_eq!(
            parse_rpc_quantity(r#"{"jsonrpc":"2.0","id":1,"result":"0x5f5209a"}"#),
            Some(99_950_746)
        );
        for body in [
            "",
            r#"{"result":"0x0"}"#,
            r#"{"result":"5f5209a"}"#,
            r#"{"error":{"code":-32000}}"#,
        ] {
            assert_eq!(parse_rpc_quantity(body), None, "{body}");
        }
        assert_eq!(parse_turbo_winc(r#"{"winc":"0"}"#), None);
    }

    #[test]
    fn missing_mainnet_prices_fall_back_to_the_local_values() {
        let p = mainnet_prices(Some(60.0), None, None, 9);
        assert_eq!(
            (p.sol_source, p.winc_per_sol_source, p.gas_price_source),
            (RateSource::Live, RateSource::Local, RateSource::Local)
        );
        assert_eq!(p.winc_per_sol, LOCAL_WINC_PER_SOL.to_string());
        assert_eq!(p.gas_price_wei, "100000000");
        assert_eq!(p.read_at, Some(9));
        let p = mainnet_prices(None, None, None, 9);
        assert_eq!(
            (p.read_at, p.local_date.as_str()),
            (None, LOCAL_MAINNET_DATE)
        );
    }

    #[tokio::test]
    async fn off_never_asks() {
        let p = Prices::off().mainnet().await;
        assert_eq!(p, mainnet_prices(None, None, None, 0));
        let r = Prices::off().rates().await;
        assert_eq!(
            (r.eth_source, r.credit_source),
            (RateSource::Local, RateSource::Local)
        );
    }
}
