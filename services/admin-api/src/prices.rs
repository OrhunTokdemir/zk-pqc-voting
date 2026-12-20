// SPDX-License-Identifier: MIT OR Apache-2.0

//! USD rates for the election report (docs/decisions.md, "Harcamaların USD karşılığı" and "Harcamaların
//! kaydı"): ETH from Coinbase's public spot price, the Turbo credit from Turbo's payment service. Neither
//! needs a key, and no request carries anything about an election. A rate that cannot be read is replaced by
//! the project's fixed value of [`LOCAL_DATE`] and marked [`RateSource::Local`] (an estimate). With
//! `PRICE_FEED=off` (CI, the end-to-end test) nothing is asked at all.
//!
//! Answers are kept [`FRESH`] long, so opening reports does not hammer the services; a failed read is
//! retried after [`RETRY`].

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use alloy::transports::http::reqwest;
use serde::Deserialize;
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

/// winc in one Turbo credit.
const WINC_PER_CREDIT: f64 = 1e12;
const TIMEOUT: Duration = Duration::from_secs(5);
pub const FRESH: Duration = Duration::from_secs(10 * 60);
pub const RETRY: Duration = Duration::from_secs(60);

/// `{"data":{"amount":"1537.85","base":"ETH","currency":"USD"}}` → 1537.85.
pub fn parse_coinbase(body: &str) -> Option<f64> {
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
    if b.data.base != "ETH" || b.data.currency != "USD" {
        return None;
    }
    positive(b.data.amount.parse().ok()?)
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
}

/// One public price, or `None` on any failure (the caller falls back to the local value).
async fn fetch(http: &reqwest::Client, url: &str, parse: fn(&str) -> Option<f64>) -> Option<f64> {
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

    #[tokio::test]
    async fn off_never_asks() {
        let r = Prices::off().rates().await;
        assert_eq!(
            (r.eth_source, r.credit_source),
            (RateSource::Local, RateSource::Local)
        );
    }
}
