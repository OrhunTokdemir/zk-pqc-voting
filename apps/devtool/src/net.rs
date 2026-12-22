// SPDX-License-Identifier: MIT OR Apache-2.0

//! How devtool reaches the services: the same way the voter application does.
//!
//! - **Voter requests** (permit, commitment, ballot and their status queries) go through the relay by
//!   default: encrypted with OHTTP to the gateway's key, which is used only after the administration's
//!   signature on it checked out ([`zkv_api::ohttp::verify_ohttp_keys`]), padded to the fixed sizes. The
//!   relay sees only the address and the padded size; the services see only the gateway.
//!   `--direct` (development only) sends them straight to the services instead.
//! - **Public reads** (election, eligibility tree, voting tree, result draft) are the same bytes for
//!   everyone and are fetched directly, as devices do.
//! - **Registration** goes to e-Devlet's identified listener (the voter is logged in there anyway), and
//!   the administration's requests to the services' direct listeners.
//!
//! A `429` is answered by waiting and sending again, as a device would; every other answer is returned.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde::de::DeserializeOwned;
use zkv_api::ApiError;
use zkv_api::ohttp::{OhttpKeysResponse, verify_ohttp_keys};
use zkv_config::Config;
use zkv_net::client::{Client, Endpoint};
use zkv_ohttp::{KeyConfig, REQUEST_MEDIA_TYPE, SymmetricSuite, encapsulate, padding};
use zkv_pq_crypto::mldsa::PublicKey;

/// Bodies of public reads: the voting tree of 1,024 voters with their permits is about 5 MB of JSON.
const READ_LIMIT: usize = 64 << 20;
/// An encapsulated answer is at most 32 response buckets.
const RELAY_LIMIT: usize = 1 << 20;
const TIMEOUT: Duration = Duration::from_secs(60);
/// Waits after a `429`, doubling up to this.
const MAX_BACKOFF: Duration = Duration::from_secs(30);
/// Sends after a `429` before giving up.
const MAX_TRIES: u32 = 12;

/// A service a voter request is for (the gateway's authority names).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Voting,
    Edevlet,
}

impl Target {
    pub const fn authority(self) -> &'static str {
        match self {
            Self::Voting => "voting",
            Self::Edevlet => "edevlet",
        }
    }
}

/// An answer: HTTP status and body.
#[derive(Clone, Debug)]
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn json<T: DeserializeOwned>(&self) -> Result<T, String> {
        serde_json::from_slice(&self.body)
            .map_err(|_| format!("HTTP {}: unexpected answer", self.status))
    }

    /// The error code of a refusal (`bad_request`, `conflict`, …), or the status.
    pub fn code(&self) -> String {
        serde_json::from_slice::<ApiError>(&self.body).map_or_else(
            |_| format!("http_{}", self.status),
            |e| {
                serde_json::to_value(e.code)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default()
            },
        )
    }
}

/// Every client of a run.
pub struct Net {
    /// The voting server's listener (public reads, administration, `--direct` voter requests).
    pub voting: Client,
    /// e-Devlet's identified listener (registration, the eligibility request).
    pub edevlet_identified: Client,
    /// e-Devlet's anonymous listener (eligibility tree, `--direct` permits).
    pub edevlet_anonymous: Client,
    /// The relay and the gateway's checked key; `None` with `--direct`.
    pub relay: Option<(Client, KeyConfig)>,
    /// ArLocal (GraphQL and item data).
    pub arlocal: Client,
}

fn client(url: &str, limit: usize) -> Result<Client, String> {
    let endpoint = Endpoint::parse(url).map_err(|e| format!("{url}: {e}"))?;
    Client::new(endpoint, None, TIMEOUT, limit).map_err(|e| e.to_string())
}

fn loopback(config: &Config, port_key: &str) -> Result<String, String> {
    let port = config.port(port_key).map_err(|e| e.message().to_owned())?;
    Ok(format!("http://127.0.0.1:{port}"))
}

/// The configuration keys of the services' metrics listeners (.env.example, "Metrikler ve raporlama").
pub const METRICS_PORT_KEYS: [&str; 8] = [
    "EDEVLET_METRICS_PORT",
    "VOTING_SERVER_METRICS_PORT",
    "VERIFIER_WORKER_METRICS_PORT",
    "OHTTP_GATEWAY_METRICS_PORT",
    "RELAY_METRICS_PORT",
    "AGGREGATOR_METRICS_PORT",
    "ARWEAVE_WRITER_METRICS_PORT",
    "ADMIN_API_METRICS_PORT",
];

/// Reads every configured metrics listener that answers (a service that is not running, e.g. the admin
/// API in a plain run, is skipped) and checks each scrape: the label values against the privacy rules
/// (`zkv_metrics::check_private`) and the whole text against `needles` (voter values, addresses),
/// case-insensitively. Returns how many listeners were read and what was wrong, by configuration key;
/// never the offending value itself.
pub async fn scan_metrics(config: &Config, needles: &[String]) -> (usize, Vec<String>) {
    let bind = config.get("METRICS_BIND").unwrap_or("127.0.0.1");
    let mut scraped = 0;
    let mut found = Vec::new();
    for key in METRICS_PORT_KEYS {
        let Some(port) = config.get(key) else {
            continue; // off
        };
        let Ok(c) = client(&format!("http://{bind}:{port}"), 16 << 20) else {
            found.push(format!("{key}: adres"));
            continue;
        };
        let Ok((status, body)) = c.get("/metrics").await else {
            continue; // not running in this run
        };
        let text = String::from_utf8_lossy(&body).to_lowercase();
        scraped += 1;
        if !status.is_success() {
            found.push(format!("{key}: HTTP {status}"));
        } else if zkv_metrics::check_private(&text).is_err() {
            found.push(format!("{key}: etiket"));
        } else if needles
            .iter()
            .any(|n| !n.is_empty() && text.contains(&n.to_lowercase()))
        {
            found.push(format!("{key}: seçmen değeri"));
        }
    }
    (scraped, found)
}

/// How long the aggregator's transactions took from sending to their receipts, by kind (its live metric
/// `chain_inclusion_seconds`): kind → (transactions, seconds in total). Empty when its metrics are off.
pub async fn inclusion_times(config: &Config) -> BTreeMap<String, (u64, f64)> {
    let text = scrape(config, "AGGREGATOR_METRICS_PORT").await;
    histogram_totals(&text, "chain_inclusion_seconds", ["kind"])
        .into_iter()
        .map(|([kind], totals)| (kind, totals))
        .collect()
}

/// What the verifier worker spent its jobs' time on since it started (its live metric `job_phase_seconds`):
/// (job, step) → (jobs, seconds in total). Empty when its metrics are off.
pub async fn worker_phases(config: &Config) -> BTreeMap<[String; 2], (u64, f64)> {
    let text = scrape(config, "VERIFIER_WORKER_METRICS_PORT").await;
    histogram_totals(&text, "job_phase_seconds", ["job", "phase"])
}

/// One service's live metrics as text; empty when the service has none or does not answer.
async fn scrape(config: &Config, port_key: &str) -> String {
    let bind = config.get("METRICS_BIND").unwrap_or("127.0.0.1");
    let Some(port) = config.get(port_key) else {
        return String::new();
    };
    let Ok(c) = client(&format!("http://{bind}:{port}"), 16 << 20) else {
        return String::new();
    };
    match c.get("/metrics").await {
        Ok((status, body)) if status.is_success() => String::from_utf8_lossy(&body).into_owned(),
        _ => String::new(),
    }
}

/// The counts and sums of one histogram in a Prometheus text, by the values of `labels` (a series that lacks
/// one of them is left out; series that differ only in other labels are added up). Label values are the
/// services' own fixed words (crates/metrics): no comma, brace or quote in them.
fn histogram_totals<const N: usize>(
    text: &str,
    metric: &str,
    labels: [&str; N],
) -> BTreeMap<[String; N], (u64, f64)> {
    let mut out: BTreeMap<[String; N], (u64, f64)> = BTreeMap::new();
    for line in text.lines() {
        let Some((name, rest)) = line.split_once('{') else {
            continue;
        };
        let part = name
            .strip_prefix(metric)
            .and_then(|part| part.strip_prefix('_'));
        let (Some(part @ ("sum" | "count")), Some((series, value))) = (part, rest.split_once('}'))
        else {
            continue;
        };
        let values = labels.map(|label| {
            series.split(',').find_map(|l| {
                let (name, value) = l.trim().split_once('=')?;
                (name == label).then(|| value.trim_matches('"').to_owned())
            })
        });
        let Ok(value) = value.trim().parse::<f64>() else {
            continue;
        };
        if values.iter().any(Option::is_none) {
            continue;
        }
        let entry = out
            .entry(values.map(Option::unwrap_or_default))
            .or_default();
        if part == "count" {
            entry.0 += value as u64;
        } else {
            entry.1 += value;
        }
    }
    out
}

/// Unix seconds now.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Net {
    /// The clients of this machine's services (development: plain HTTP on loopback). With `direct`
    /// false, fetches the gateway's key configuration through the relay and checks the administration's
    /// signature on it.
    pub async fn connect(config: &Config, direct: bool, admin: &PublicKey) -> Result<Self, String> {
        let voting = client(&loopback(config, "VOTING_SERVER_PORT")?, READ_LIMIT)?;
        // e-Devlet's identified listener accepts a POST only from an allowed web origin (its login page
        // runs in a browser): the client sends the first of `EDEVLET_ALLOWED_ORIGINS`, as the voter's
        // browser on that site would. No other client sends an Origin.
        let origin = config
            .get("EDEVLET_ALLOWED_ORIGINS")
            .and_then(|list| list.split(',').map(str::trim).find(|o| !o.is_empty()))
            .ok_or("EDEVLET_ALLOWED_ORIGINS: no origin for e-Devlet's identified listener")?;
        let edevlet_identified = client(&loopback(config, "EDEVLET_MOCK_PORT")?, READ_LIMIT)?
            .with_origin(origin)
            .map_err(|e| format!("EDEVLET_ALLOWED_ORIGINS: {e}"))?;
        let edevlet_anonymous = client(&loopback(config, "EDEVLET_ANON_PORT")?, READ_LIMIT)?;
        let arlocal = client(&loopback(config, "ARLOCAL_PORT")?, READ_LIMIT)?;
        let relay = if direct {
            None
        } else {
            let relay = client(&loopback(config, "RELAY_PORT")?, RELAY_LIMIT)?;
            let (status, body) = relay
                .get("/v1/ohttp-keys")
                .await
                .map_err(|e| format!("relay: {e}"))?;
            let keys: OhttpKeysResponse = serde_json::from_slice(&body)
                .map_err(|_| format!("relay key configuration: HTTP {status}, not JSON"))?;
            let key = verify_ohttp_keys(&keys, admin, now())
                .map_err(|e| format!("relay key configuration refused: {e}"))?;
            Some((relay, key))
        };
        Ok(Self {
            voting,
            edevlet_identified,
            edevlet_anonymous,
            relay,
            arlocal,
        })
    }

    /// A voter request: a JSON `POST` to `target`, through the relay unless `--direct`, padded to
    /// `buckets` OHTTP buckets (the election's profile's). Returns the answer and how long the exchange took
    /// (encryption included).
    pub async fn voter_post(
        &self,
        target: Target,
        path: &str,
        body: &impl Serialize,
        buckets: usize,
    ) -> Result<(Answer, Duration), String> {
        let json = serde_json::to_vec(body).map_err(|e| e.to_string())?;
        let mut wait = Duration::from_millis(500);
        for _ in 0..MAX_TRIES {
            let started = Instant::now();
            let answer = match &self.relay {
                Some((relay, key)) => relayed(relay, key, target, path, &json, buckets).await?,
                None => {
                    let c = match target {
                        Target::Voting => &self.voting,
                        Target::Edevlet => &self.edevlet_anonymous,
                    };
                    post(c, path, json.clone()).await?
                }
            };
            let took = started.elapsed();
            if answer.status != 429 {
                return Ok((answer, took));
            }
            tokio::time::sleep(wait).await;
            wait = (wait * 2).min(MAX_BACKOFF);
        }
        Err(format!(
            "{path}: still rate limited after {MAX_TRIES} tries"
        ))
    }

    /// A direct `POST` (registration, administration), with the same `429` handling.
    pub async fn direct_post(
        &self,
        c: &Client,
        path: &str,
        body: &impl Serialize,
    ) -> Result<Answer, String> {
        let json = serde_json::to_vec(body).map_err(|e| e.to_string())?;
        let mut wait = Duration::from_millis(500);
        for _ in 0..MAX_TRIES {
            let answer = post(c, path, json.clone()).await?;
            if answer.status != 429 {
                return Ok(answer);
            }
            tokio::time::sleep(wait).await;
            wait = (wait * 2).min(MAX_BACKOFF);
        }
        Err(format!(
            "{path}: still rate limited after {MAX_TRIES} tries"
        ))
    }

    /// A public read.
    pub async fn get(c: &Client, path: &str) -> Result<Answer, String> {
        let (status, body) = c.get(path).await.map_err(|e| format!("{path}: {e}"))?;
        Ok(Answer {
            status: status.as_u16(),
            body: body.to_vec(),
        })
    }
}

async fn post(c: &Client, path: &str, json: Vec<u8>) -> Result<Answer, String> {
    let reply = c
        .post(path, "application/json", json.into())
        .await
        .map_err(|e| format!("{path}: {e}"))?;
    Ok(Answer {
        status: reply.status.as_u16(),
        body: reply.body.to_vec(),
    })
}

/// One OHTTP exchange through the relay: pad, encapsulate, send, decapsulate, unpad.
async fn relayed(
    relay: &Client,
    key: &KeyConfig,
    target: Target,
    path: &str,
    json: &[u8],
    buckets: usize,
) -> Result<Answer, String> {
    let padded = padding::encode_request_padded(target.authority(), path, json, buckets)
        .map_err(|e| e.to_string())?;
    let (enc_request, state) =
        encapsulate(key, SymmetricSuite::DEFAULT, &padded).map_err(|e| e.to_string())?;
    let reply = relay
        .post("/v1/ohttp", REQUEST_MEDIA_TYPE, enc_request.into())
        .await
        .map_err(|e| format!("relay: {e}"))?;
    if !reply.status.is_success() {
        // The relay itself refused (busy, rate limited, gateway down): no inner answer.
        return Ok(Answer {
            status: reply.status.as_u16(),
            body: reply.body.to_vec(),
        });
    }
    let inner = state
        .decapsulate(&reply.body)
        .and_then(|plain| padding::decode_response(&plain))
        .map_err(|e| format!("relay answer: {e}"))?;
    Ok(Answer {
        status: inner.status,
        body: inner.body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inclusion_times_come_from_the_sums_and_counts() {
        let text = "\
# TYPE chain_inclusion_seconds histogram
chain_inclusion_seconds_bucket{profile=\"sepolia\",kind=\"register\",le=\"+Inf\"} 1
chain_inclusion_seconds_sum{profile=\"sepolia\",kind=\"register\"} 13.5
chain_inclusion_seconds_count{profile=\"sepolia\",kind=\"register\"} 1
chain_inclusion_seconds_sum{profile=\"sepolia\",kind=\"sstore2_write\"} 240.25
chain_inclusion_seconds_count{profile=\"sepolia\",kind=\"sstore2_write\"} 16
chain_tx_gas_sum{profile=\"sepolia\",kind=\"register\"} 5
up 1
";
        let read = |text| histogram_totals(text, "chain_inclusion_seconds", ["kind"]);
        let t = read(text);
        assert_eq!(t.len(), 2);
        assert_eq!(t[&["register".to_owned()]], (1, 13.5));
        assert_eq!(t[&["sstore2_write".to_owned()]], (16, 240.25));
        assert!(read("").is_empty());
    }

    #[test]
    fn a_histogram_is_read_by_two_labels() {
        let text = "\
job_phase_seconds_bucket{job=\"ballot\",phase=\"take\",le=\"+Inf\"} 3
job_phase_seconds_sum{job=\"ballot\",phase=\"take\"} 0.075
job_phase_seconds_count{job=\"ballot\",phase=\"take\"} 3
job_phase_seconds_sum{phase=\"take\",job=\"commitment\"} 0.01
job_phase_seconds_count{phase=\"take\",job=\"commitment\"} 1
job_phase_seconds_sum{job=\"ballot\"} 9
job_duration_seconds_sum{job=\"ballot\",phase=\"take\"} 9
";
        let t = histogram_totals(text, "job_phase_seconds", ["job", "phase"]);
        let key = |job: &str| [job.to_owned(), "take".to_owned()];
        assert_eq!(t.len(), 2);
        assert_eq!(t[&key("ballot")], (3, 0.075));
        assert_eq!(t[&key("commitment")], (1, 0.01));
    }
}
