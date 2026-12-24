// SPDX-License-Identifier: MIT OR Apache-2.0

//! `devtool scenario full`: a whole election with fake voters on this machine's services.
//!
//! accounts → registration → manifest (e-Devlet and voting server) → cutoff → permits and commitments
//! → voting root signed → ballots (with the chosen injections) → closing → aggregation → result
//! checked and signed → Ethereum and Arweave → final. Then the end checks:
//!
//! 1. the proven tally is the tally the fake voters cast (`expected.json`; for a voter who sent two
//!    ballots at the same time, the vote of the receipt their device got), and the result's counts
//!    are the trees' and the counted ballots';
//! 2. the packet read back from the chain is the aggregator's folder's, byte for byte;
//! 3. every item on ArLocal, found by the publisher and tags, joined and digest-checked, is exactly
//!    what the run expects (manifest, both trees, each counted ballot's proof, the ballot list, the
//!    aggregate packet), and there is nothing else;
//! 4. the receipt commitment rebuilt from the published ballot list is the signed result's;
//! 5. every fake voter's (N_e, vote) is in that list with the vote they cast (their receipts were
//!    checked when the ballots counted).
//!
//! With `--panel` a person does the administration's part in the panel (apps/admin-web): panel.rs waits for
//! the election and for each signature, and everything else, the end checks included, is the same.
//!
//! With `--guest` one more voter takes part through the voter application in a browser (guest.rs): devtool
//! opens the account and waits for the registration; the ballot is the one in the published list that is
//! no fake voter's, compared with the receipt the browser test saved.
//!
//! With `--profile babybear8` the election is of the BabyBear⁸ proof profile (docs/decisions.md, "Faz 11b"):
//! wide values, BabyBear⁸ proofs, two-bucket requests, no aggregation (the count verifies every ballot
//! proof), and checks 3 and 4 use the wide ballot list and receipt commitment. Everything after the
//! accounts is written once, generic over the profile ([`crate::profile::Run`]).
//!
//! The run folder gets the report's files (report.rs): besides the summary and the timings, `run.json` (the
//! code, the machine and the profiles; runinfo.rs) and `spending.json` (the election's recorded spending and
//! the USD rates; spending.rs).
//!
//! `--voting-only` stops when every ballot is decided and writes the timings: the rest of a large run takes
//! hours and says nothing about the decisions. Such a run checks the injections and the privacy rules only.
//!
//! Tests and measurements use fake voters; the system is for real voters. Proofs, requests and checks
//! are the voter application's; only the accounts and the administration's keys are development ones.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use zk_pqc_voting_aggregator::chain_cmd::{self, Command as ChainCommand, Paths};
use zk_pqc_voting_edevlet_mock::accounts::{Argon2Cost, TestAccount, create_test_account};
use zkv_api::publication::{Kind, Part};
use zkv_api::voting::ElectionPhase;
use zkv_chain::guard::NoTerminal;
use zkv_chain::{Chain, Contracts, Settings};
use zkv_config::Config;
use zkv_core::codec::to_canonical_bytes;
use zkv_core::manifest::{EthAddress, Manifest, NamedAddress, Schedule, SolanaAddress};
use zkv_core::merkle::MerkleTree;
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::suite::SuiteDigest as _;
use zkv_core::{ElectionId, Secret, Vote};
use zkv_db::Database;

use crate::admin::{self, Keys, ManifestSpec};
use crate::args::{Injections, Profile, Scenario};
use crate::arweave::ItemKey;
use crate::device::{self, BallotOutcome, BallotPlan, CommitOutcome, Ctx, Size, Timings, Voter};
use crate::guest::{self, Guest};
use crate::limits;
use crate::net::Net;
use crate::panel;
use crate::profile::{Narrow, Run, Wide};
use crate::report::Inputs;
use crate::runinfo::{self, RunInfo};
use crate::spending::{Inclusion, SpendingFile};
use crate::stats::{self, Stage};
use crate::store::{self, StoredVoter};

/// The fake voters' province (Ankara's plate code) and birth date (an adult on any cutoff).
const PROVINCE: u8 = 6;
const BIRTH_DATE: &str = "1990-01-01";

/// What the run expects and what it saw (`summary.json`). No secret, N_e, C_e or address.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RunSummary {
    /// [`SUMMARY_FORMAT`]: readers (the report, later phases' tools) check it first.
    pub format: String,
    /// The election's id (hex): public, it is in the manifest.
    pub election_id: String,
    /// The run's options: fake voters, relay or direct, profiles, ballot shape.
    pub voters: usize,
    /// One more voter took part in a browser (`--guest`).
    #[serde(default)]
    pub guest: bool,
    pub direct: bool,
    pub eth: String,
    pub arweave: String,
    pub candidates: usize,
    /// The proof profile's name (`BabyBear⁴`, `BabyBear⁸`); runs from before the second profile have none.
    #[serde(default)]
    pub proof_profile: String,
    /// Ballots per group proof; 0 in BabyBear⁸ (no aggregation).
    pub group_size: u16,
    pub tree_depth: u8,
    pub machine: Machine,
    /// How many voters carried each injection (`invalid`, `wrong_root`, `double`, `race`, `unsigned`).
    pub injections: BTreeMap<String, usize>,
    /// The run's timeline.
    pub phases: Vec<PhaseSpan>,
    /// What the decision stages are timed from: [`DECISIONS_FROM_SENDING`]. Empty in runs from before phase 14,
    /// whose decision times also hold the wait in devtool's own request queue.
    #[serde(default)]
    pub decisions_timed: String,
    /// The run stopped when every ballot was decided (`--voting-only`): it has no proven tally and no spending.
    #[serde(default)]
    pub voting_only: bool,
    /// What the verifier worker spent its jobs' time on, as its live metrics had it when the run ended.
    #[serde(default)]
    pub worker_steps: Vec<WorkerStep>,
    /// Percentiles per stage (stats.rs), in milliseconds.
    pub stages: BTreeMap<String, stats::Summary>,
    /// Sizes in bytes (proofs as "smallest–largest"), and the Arweave item count.
    pub sizes: BTreeMap<String, String>,
    /// Gas and transactions of the institution's account: Anvil's blocks, or Sepolia's receipts.
    pub chain: Option<ChainUsage>,
    /// What the services answered: accepted and counted, and the refusal codes with their counts.
    pub commitments_accepted: usize,
    pub commitment_refusals: BTreeMap<String, usize>,
    pub ballots_counted: usize,
    pub ballot_refusals: BTreeMap<String, usize>,
    /// The choices' names (candidates, then the blank vote) and the two tallies to compare.
    pub choices: Vec<String>,
    pub expected_tally: Vec<u32>,
    pub proven_tally: Vec<u32>,
    /// The end checks, in order; the run passes when every one is `ok`.
    pub checks: Vec<Check>,
    /// verifier-cli's output on the result folder, before the administration signed.
    pub verifier: Vec<String>,
    /// devtool's own peak memory (VmHWM), not the services'.
    pub peak_rss_mib: Option<f64>,
    /// Seconds from start to end.
    pub total_s: f64,
}

/// The format name written into `summary.json`; a change to the fields' meaning gets a new name.
pub const SUMMARY_FORMAT: &str = "zkv-devtool-run/v1";

/// [`RunSummary::decisions_timed`] of a run whose decision times start when the submission is sent.
pub const DECISIONS_FROM_SENDING: &str = "from_sending";

/// The machine the run used, and the limits devtool chose from it (limits.rs).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Machine {
    pub cores: usize,
    pub free_memory_gb: Option<f64>,
    pub proof_concurrency: usize,
    pub requests_in_flight: usize,
}

/// A phase of the run: seconds from the start.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PhaseSpan {
    pub name: String,
    pub start_s: f64,
    pub end_s: f64,
}

/// One step of the verifier worker's jobs (docs/METRICS.md, `job_phase_seconds`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkerStep {
    /// The queue's job kind: `verify_commitment` or `verify_ballot`.
    pub job: String,
    /// `take`, `read`, `verify`, `sign`, `decide` or `commit`.
    pub step: String,
    /// How many jobs had this step, and the seconds they spent in it together.
    pub jobs: u64,
    pub seconds: f64,
}

/// The institution account's transactions during the run and the gas they used.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChainUsage {
    pub transactions: usize,
    pub gas: u64,
}

/// One end check: a Turkish name (shown in the report and the CI summary), the result, and a short
/// detail with the numbers compared (never a voter's value).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

impl RunSummary {
    /// True when there are checks and every one passed (a run that recorded none did not pass).
    pub fn ok(&self) -> bool {
        !self.checks.is_empty() && self.checks.iter().all(|c| c.ok)
    }

    /// Records one check.
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        self.checks.push(Check {
            name: name.into(),
            ok,
            detail: detail.into(),
        });
    }
}

/// Who does what in a run: the voters who send an unsigned commitment (and do not vote), and the
/// ballot plan of every other voter. Votes follow the distribution by largest remainder and are dealt
/// round-robin over the choices, so injections fall on every choice.
#[derive(Clone, Debug, PartialEq)]
pub struct Assignment {
    pub unsigned: Vec<usize>,
    pub ballots: Vec<(usize, BallotPlan)>,
    /// What the proven tally must be: every voting voter ends with one counted ballot. A race voter
    /// ([`BallotPlan::Race`]) is counted here with its `a` vote; the scenario moves that count to `b`
    /// when the `b` ballot reached the server first (the receipt says which one counted).
    pub expected: Vec<u32>,
}

/// Longest wait for the aggregator's result folder after voting ends.
const RESULT_WAIT: Duration = Duration::from_secs(4 * 3600);

/// How many of `n` voters a share `p` (0.125 = 12.5 %) is, rounded to the nearest whole voter.
fn share_count(n: usize, p: f64) -> usize {
    ((n as f64) * p).round() as usize
}

/// Splits `total` into whole parts proportional to `weights` (largest remainder; ties to the lower
/// index).
pub fn apportion(total: usize, weights: &[f64]) -> Vec<usize> {
    // Each part's exact (fractional) share, and its whole part rounded down.
    let raw: Vec<f64> = weights.iter().map(|w| w * total as f64).collect();
    let mut parts: Vec<usize> = raw.iter().map(|r| r.floor() as usize).collect();
    // The units the rounding left over go one each to the largest fractional remainders.
    let mut order: Vec<usize> = (0..weights.len()).collect();
    order.sort_by(|&a, &b| {
        (raw[b] - raw[b].floor())
            .total_cmp(&(raw[a] - raw[a].floor()))
            .then(a.cmp(&b))
    });
    let mut left = total - parts.iter().sum::<usize>();
    for i in order.into_iter().cycle() {
        if left == 0 {
            break;
        }
        parts[i] += 1;
        left -= 1;
    }
    parts
}

/// Decides, before any commitment or ballot is sent, what every fake voter will do (so `expected.json` is
/// fixed in advance and cannot be fitted to the result):
///
/// - the last `round(n × unsigned)` voters send a commitment without e-Devlet's signature and never vote;
/// - every other voter casts one counted vote; their votes follow `weights` (largest remainder) and are
///   dealt round-robin over the choices;
/// - the first voters (in that order) carry the ballot injections: an invalid proof, then a wrong root,
///   then a second ballot after the first counted, then two ballots at the same time (a race); the rest
///   vote honestly. A refused injection is followed by the correct ballot, and of a race's two ballots
///   exactly one counts, so the expected tally counts each voter once.
pub fn assign(n: usize, choices: u32, weights: &[f64], inj: Injections) -> Assignment {
    let unsigned_n = share_count(n, inj.unsigned).min(n);
    let voting = n - unsigned_n;
    let counts = apportion(voting, weights);
    // Deal the votes round-robin: 0, 1, 2, 0, 1, 2, … while each choice has some left.
    let mut left = counts.clone();
    let mut votes = Vec::with_capacity(voting);
    while votes.len() < voting {
        for (c, l) in left.iter_mut().enumerate() {
            if *l > 0 {
                *l -= 1;
                votes.push(Vote(c as u32));
            }
        }
    }
    let (invalid, wrong, double, race) = (
        share_count(n, inj.invalid),
        share_count(n, inj.wrong_root),
        share_count(n, inj.double),
        share_count(n, inj.race),
    );
    // The "other" vote of an injection: the next choice, wrapping around.
    let next = |v: Vote| Vote((v.0 + 1) % choices);
    let ballots = votes
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let plan = if i < invalid {
                BallotPlan::InvalidProof {
                    proved: v,
                    sent: next(v),
                }
            } else if i < invalid + wrong {
                BallotPlan::WrongRoot(v)
            } else if i < invalid + wrong + double {
                BallotPlan::Double {
                    first: v,
                    second: next(v),
                }
            } else if i < invalid + wrong + double + race {
                BallotPlan::Race { a: v, b: next(v) }
            } else {
                BallotPlan::Honest(v)
            };
            (i, plan)
        })
        .collect();
    Assignment {
        unsigned: (voting..n).collect(),
        ballots,
        expected: counts.into_iter().map(|c| c as u32).collect(),
    }
}

/// Tree depth for `n` voters: room for one more level (other runs' voters in a reused schema), at
/// most 10.
pub fn tree_depth(n: usize) -> u8 {
    let need = n.max(2).next_power_of_two().trailing_zeros() as u8;
    (need + 1).clamp(2, 10)
}

/// Writes the election's shape and the plan for it into the summary.
fn describe(summary: &mut RunSummary, m: &Manifest, plan: &Assignment) {
    summary.election_id = m.election_id.to_hex();
    summary.candidates = m.candidates.len();
    summary.proof_profile = m.proof_profile.name().to_owned();
    summary.group_size = m.group_size().unwrap_or(0);
    summary.tree_depth = m.tree_depth;
    summary.choices = m.candidates.iter().map(|c| c.name.clone()).collect();
    if m.blank_vote {
        summary.choices.push("Boş oy".into());
    }
    summary.expected_tally = plan.expected.clone();
    let count = |is: fn(&BallotPlan) -> bool| plan.ballots.iter().filter(|(_, b)| is(b)).count();
    summary.injections = [
        (
            "invalid",
            count(|b| matches!(b, BallotPlan::InvalidProof { .. })),
        ),
        (
            "wrong_root",
            count(|b| matches!(b, BallotPlan::WrongRoot(_))),
        ),
        ("double", count(|b| matches!(b, BallotPlan::Double { .. }))),
        ("race", count(|b| matches!(b, BallotPlan::Race { .. }))),
        ("unsigned", plan.unsigned.len()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
}

/// The windows of the schedule, from the time one proof takes here.
///
/// Returns (preparation, voting) in seconds. Each window is three times the proving work (`count` proofs
/// of `proof_secs`, `provers` at a time), plus the random waits (`--jitter`, counted generously), plus
/// 30 s for the requests and the decisions. A window that is too short would make honest voters miss it;
/// one that is too long only makes the run slower.
pub fn windows(n: usize, proof_secs: f64, provers: usize, jitter_secs: f64) -> (u64, u64) {
    let work = |count: usize| {
        let proofs = 3.0 * count as f64 * proof_secs / provers.max(1) as f64;
        let waits = jitter_secs * 4.0 * count.div_ceil(limits::MAX_IN_FLIGHT) as f64;
        (proofs + waits).ceil() as u64 + 30
    };
    // Voting: up to two proofs per voter (a refused ballot and the correct one).
    (work(n), work(2 * n))
}

/// The run's clock: phases as seconds from the start.
struct Clock {
    start: Instant,
    spans: Vec<PhaseSpan>,
    current: Option<(String, f64)>,
}

impl Clock {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            spans: Vec::new(),
            current: None,
        }
    }

    /// Seconds since the start.
    fn at(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    /// Ends the current phase and starts `name` (also printed, so a long run shows where it is).
    fn phase(&mut self, name: &str) {
        self.close();
        eprintln!("devtool: [{:>7.1} s] {name}", self.at());
        self.current = Some((name.to_owned(), self.at()));
    }

    /// Ends the current phase, if any.
    fn close(&mut self) {
        if let Some((name, start)) = self.current.take() {
            self.spans.push(PhaseSpan {
                name,
                start_s: start,
                end_s: self.at(),
            });
        }
    }
}

/// The publisher's address and owner, from the writer (`arweave-writer address`).
async fn publisher(
    root: &Path,
    profile: ArweaveProfile,
) -> Result<(SolanaAddress, String), String> {
    let out = tokio::process::Command::new("node")
        .arg("services/arweave-writer/src/main.mjs")
        .arg("address")
        .current_dir(root)
        .output()
        .await
        .map_err(|e| format!("node: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "arweave-writer address: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let v: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|_| "arweave-writer address: not JSON")?;
    if v["profile"] != profile.as_str() {
        return Err(format!(
            "the writer runs with ARWEAVE_PROFILE={}, the election is for {}",
            v["profile"],
            profile.as_str()
        ));
    }
    let address = v["publisher"]
        .as_str()
        .and_then(|a| a.parse::<SolanaAddress>().ok())
        .ok_or("arweave-writer address: no publisher")?;
    let owner = v["owner"]
        .as_str()
        .ok_or("arweave-writer address: no owner")?
        .to_owned();
    Ok((address, owner))
}

/// A JSON-RPC call to the local Anvil (public data only).
async fn rpc(
    c: &zkv_net::client::Client,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let body = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let reply = c
        .post(
            "/",
            "application/json",
            serde_json::to_vec(&body).map_err(|e| e.to_string())?.into(),
        )
        .await
        .map_err(|e| format!("anvil: {e}"))?;
    let v: serde_json::Value =
        serde_json::from_slice(&reply.body).map_err(|_| "anvil: not JSON")?;
    Ok(v["result"].clone())
}

/// A JSON-RPC quantity ("0x1a") as a number; anything else is 0 (the figures are for the report only).
fn hex_u64(v: &serde_json::Value) -> u64 {
    v.as_str()
        .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
        .unwrap_or(0)
}

/// The election's spending as the voting database recorded it (docs/decisions.md, "Harcamaların kaydı").
async fn read_spending(
    config: &Config,
    id: &ElectionId,
) -> Result<zkv_db::spending::Spending, String> {
    let pool = zkv_db::connect(config, Database::Voting, 1)
        .await
        .map_err(|e| e.to_string())?;
    let s = zkv_db::spending::election_spending(&pool, &id.to_bytes())
        .await
        .map_err(|e| e.to_string())?;
    pool.close().await;
    Ok(s)
}

/// Compares the election's recorded spending with what the chain shows for the run: the same number of
/// transactions and the same gas, and no uploaded Arweave item without its cost. `(passes, detail)`.
fn spending_check(s: &zkv_db::spending::Spending, usage: &ChainUsage) -> (bool, String) {
    let uploaded: i64 = s.uploads.values().map(|u| u.uploaded).sum();
    let unrecorded: i64 = s.uploads.values().map(|u| u.unrecorded).sum();
    let ok = s.transactions.len() == usage.transactions
        && s.gas() == u128::from(usage.gas)
        && uploaded > 0
        && unrecorded == 0;
    (
        ok,
        format!(
            "kayıtlı {} işlem, {} gas (zincirde {} işlem, {} gas); yüklenen {uploaded} öğe, maliyeti kayıtsız {unrecorded}",
            s.transactions.len(),
            s.gas(),
            usage.transactions,
            usage.gas
        ),
    )
}

/// The USD rates of the run's spending and the main networks' prices for its estimates (SOL, winc per SOL,
/// Ethereum mainnet's gas price): admin-api's price feed, live unless `PRICE_FEED=off` (CI and `make e2e`;
/// then no request leaves the machine and the project's local values are used).
pub(crate) async fn prices(
    config: &Config,
) -> Result<
    (
        zkv_api::admin::UsdRates,
        zk_pqc_voting_admin_api::prices::MainnetPrices,
    ),
    String,
> {
    use zk_pqc_voting_admin_api::prices::Prices;
    let prices = match config.get("PRICE_FEED").unwrap_or("live") {
        "off" => Prices::off(),
        "live" => Prices::live()?,
        _ => return Err("PRICE_FEED: live or off".into()),
    };
    Ok(tokio::join!(prices.rates(), prices.mainnet()))
}

/// Transactions and gas the institution's account spent in blocks after `from_block`.
async fn chain_usage(
    rpc_client: &zkv_net::client::Client,
    from_block: u64,
    sender: &str,
) -> Result<ChainUsage, String> {
    let latest = hex_u64(&rpc(rpc_client, "eth_blockNumber", serde_json::json!([])).await?);
    let mut usage = ChainUsage {
        transactions: 0,
        gas: 0,
    };
    // Anvil mines one block per transaction: walk the run's blocks and add up the institution's own
    // transactions (contract writes); other accounts' transactions are not the run's.
    for n in from_block + 1..=latest {
        let block = rpc(
            rpc_client,
            "eth_getBlockByNumber",
            serde_json::json!([format!("{n:#x}"), true]),
        )
        .await?;
        for tx in block["transactions"].as_array().into_iter().flatten() {
            if tx["from"]
                .as_str()
                .is_some_and(|f| f.eq_ignore_ascii_case(sender))
            {
                let receipt = rpc(
                    rpc_client,
                    "eth_getTransactionReceipt",
                    serde_json::json!([tx["hash"]]),
                )
                .await?;
                usage.transactions += 1;
                usage.gas += hex_u64(&receipt["gasUsed"]);
            }
        }
    }
    Ok(usage)
}

/// How often, and how far apart, something is read again from a live network's public node.
const LIVE_TRIES: u32 = 6;
const LIVE_WAIT: Duration = Duration::from_secs(10);

/// How long the publication may take. On Sepolia every transaction waits for a block, and the write may wait for
/// the owner at its spending limit (docs/decisions.md, "Sepolia harcama sınırı").
fn publish_wait(eth: EthProfile) -> Duration {
    match eth {
        EthProfile::Anvil => Duration::from_secs(1800),
        _ => Duration::from_secs(6 * 3600),
    }
}

/// The recorded transactions as the network has them: how many are mined, not reverted and sent by `sender`, and
/// their gas. For Sepolia, where a run's blocks hold everybody's transactions.
async fn receipts(
    chain: &Chain,
    sender: zkv_chain::alloy::primitives::Address,
    s: &zkv_db::spending::Spending,
) -> Result<ChainUsage, String> {
    let mut usage = ChainUsage {
        transactions: 0,
        gas: 0,
    };
    for t in &s.transactions {
        let mut tries = 1;
        let mined = loop {
            match chain.mined(t.tx_hash.into()).await {
                Ok(Some(m)) => break Some(m),
                // Not known yet to the node that answered, or no answer: once more.
                _ if tries < LIVE_TRIES => tries += 1,
                Ok(None) => break None,
                Err(e) => return Err(e.to_string()),
            }
            tokio::time::sleep(LIVE_WAIT).await;
        };
        if let Some(m) = mined.filter(|m| m.ok && m.from == sender) {
            usage.transactions += 1;
            usage.gas += m.gas_used;
        }
    }
    Ok(usage)
}

/// A fake voter's random e-Devlet password: 16 random bytes as 32 hex characters.
fn random_password() -> Result<String, String> {
    Ok(hex::encode(
        &Secret::random().map_err(|e| e.to_string())?.expose_bytes()[..16],
    ))
}

/// A tree whose root is not the election's but in which `own` still has a path: the leaves with one
/// fresh leaf added (or, if the tree is full, one other leaf replaced). In the election's profile `P`.
fn other_tree<P: Run>(
    leaves: &[P::Digest],
    own: &P::Digest,
    depth: u8,
    id: &ElectionId,
) -> Result<MerkleTree<P::Digest>, String> {
    let fresh = P::commitment_digest(&P::commitment(
        &Secret::random().map_err(|e| e.to_string())?,
        id,
    ));
    let mut l = leaves.to_vec();
    if l.len() < 1 << depth {
        l.push(fresh);
    } else {
        let i = l.iter().position(|d| d != own).ok_or("no other leaf")?;
        l[i] = fresh;
    }
    MerkleTree::build_sorted(l, usize::from(depth)).map_err(|e| e.to_string())
}

/// Runs `scenario full`. Returns the summary (also written to the run folder) whether or not every
/// check passed; `Err` when the run could not go on.
pub async fn full(
    config: &Config,
    root: &Path,
    s: &Scenario,
    eth: EthProfile,
    arweave: ArweaveProfile,
) -> Result<(RunSummary, PathBuf), String> {
    match s.profile {
        Profile::BabyBear4 => full_as::<Narrow>(config, root, s, eth, arweave).await,
        Profile::BabyBear8 => full_as::<Wide>(config, root, s, eth, arweave).await,
    }
}

/// [`full`] in the proof profile `P`.
async fn full_as<P: Run>(
    config: &Config,
    root: &Path,
    s: &Scenario,
    eth: EthProfile,
    arweave: ArweaveProfile,
) -> Result<(RunSummary, PathBuf), String> {
    // A fresh, random election id: every run is a new election, also in a reused database schema.
    let mut clock = Clock::new();
    // run.json: when the run started, the commit it runs (read now: a long run must not record a commit
    // made while it ran), and the machine's memory use until it ends (runinfo.rs).
    let started_utc = runinfo::now_utc();
    let git = runinfo::git(root);
    let memory = runinfo::MemorySampler::start();
    let id = ElectionId::random().map_err(|e| e.to_string())?;
    let hex = id.to_hex();
    let dir = s.out.clone().unwrap_or_else(|| store::run_dir(root, &hex));
    store::private_dir(&dir)?;
    let depth = tree_depth(s.voters + usize::from(s.guest_secs.is_some()));
    if s.guest_secs.is_some() {
        guest::allowed(arweave)?;
        guest::clear(&dir)?;
    }

    // How many proofs run at once: bounded by the cores and by the memory free right now (limits.rs).
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let free = limits::available_memory_gb();
    let provers = limits::proof_concurrency(cores, free, s.concurrency);
    let mut summary = RunSummary {
        format: SUMMARY_FORMAT.into(),
        election_id: hex.clone(),
        voters: s.voters,
        guest: s.guest_secs.is_some(),
        direct: s.direct,
        eth: eth.as_str().into(),
        arweave: arweave.as_str().into(),
        decisions_timed: DECISIONS_FROM_SENDING.into(),
        voting_only: s.voting_only,
        machine: Machine {
            cores,
            free_memory_gb: free,
            proof_concurrency: provers,
            requests_in_flight: limits::MAX_IN_FLIGHT,
        },
        ..RunSummary::default()
    };

    // Keys, services, chain, publisher.
    //
    // The development keys (admin seed, e-Devlet's and the server's public keys) come from the files
    // `make keys-dev` wrote. Connecting fetches the relay's OHTTP keys and checks the administration's
    // signature on them, as the voter application does.
    clock.phase("hazırlık (anahtarlar, servisler, zincir)");
    let keys = Keys::load(config)?;
    let net = Arc::new(Net::connect(config, s.direct, keys.admin.public_key()).await?);
    // The institution's Ethereum account (Anvil's public test key) and the deployed contracts go into the
    // manifest: the verifier reads exactly that account's records in exactly those contracts.
    let settings = Settings::from_config(config).map_err(|e| e.to_string())?;
    let target = settings.target(eth).map_err(|e| e.to_string())?;
    let chain = Chain::connect(&target).await.map_err(|e| e.to_string())?;
    let sender = chain.sender().map_err(|e| e.to_string())?;
    let paths = Paths::in_repo(root);
    let contracts = Contracts::load(
        &paths.deployments,
        target.chain_id,
        settings.address_overrides,
    )
    .map_err(|e| e.to_string())?;
    // The Arweave publisher (a Solana address in the manifest) and its owner address (for GraphQL).
    let (publisher_address, owner) = publisher(root, arweave).await?;
    // For the report's gas figures on Anvil: a JSON-RPC client to it (public data), and the block the run starts
    // after. On Sepolia the figures come from the receipts of the recorded transactions (`receipts`).
    let anvil_rpc = config
        .get("ANVIL_RPC_URL")
        .filter(|_| eth == EthProfile::Anvil)
        .filter(|u| zkv_chain::profile::is_loopback_http(u))
        .map(|u| {
            zkv_net::client::Client::new(
                zkv_net::client::Endpoint::parse(u).map_err(|e| e.to_string())?,
                None,
                Duration::from_secs(30),
                16 << 20,
            )
            .map_err(|e| e.to_string())
        })
        .transpose()?;
    let from_block = match &anvil_rpc {
        Some(c) => hex_u64(&rpc(c, "eth_blockNumber", serde_json::json!([])).await?),
        None => 0,
    };

    // Fake voters and their TEST- accounts (development only).
    //
    // Each fake voter gets a TEST- identity (unique per run: the election id's first 8 hex), a random
    // password and a random secret s. They are saved to voters.json (0600) before anything is sent, so a
    // run that stops halfway can still be looked into. The same values are never written anywhere else.
    clock.phase("sahte seçmenler ve TEST- hesapları");
    let tag = &hex[..8];
    let mut stored = Vec::with_capacity(s.voters);
    let mut voters = Vec::with_capacity(s.voters);
    for i in 0..s.voters {
        let secret = Secret::random().map_err(|e| e.to_string())?;
        let v = StoredVoter {
            identity: format!("TEST-{tag}-{i}"),
            password: random_password()?,
            secret: hex::encode(secret.expose_bytes()),
            birth_date: BIRTH_DATE.into(),
            province: PROVINCE,
        };
        voters.push(Arc::new(Voter {
            identity: v.identity.clone(),
            password: v.password.clone(),
            secret,
        }));
        stored.push(v);
    }
    store::private_file(
        &dir.join("voters.json"),
        &serde_json::to_vec(&stored).map_err(|e| e.to_string())?,
    )?;
    drop(stored);
    // The accounts go into e-Devlet's database with the mock's own `create_test_account` (the code behind
    // `edevlet-mock create-test-accounts`), with the configured Argon2 cost so logins check the same way.
    // Argon2 is slow on purpose: at most 4 accounts are hashed at once.
    let cost = Argon2Cost::new(
        number(config, "ARGON2_MEMORY_KIB")?,
        number(config, "ARGON2_ITERATIONS")?,
        number(config, "ARGON2_PARALLELISM")?,
    )?;
    let edevlet_db = zkv_db::connect(config, Database::Edevlet, 4)
        .await
        .map_err(|e| e.to_string())?;
    let guest = match s.guest_secs {
        Some(_) => Some(Guest::new(
            &hex,
            format!("TEST-{tag}-guest"),
            random_password()?,
        )),
        None => None,
    };
    if let Some(g) = &guest {
        let account = g.account(BIRTH_DATE, PROVINCE);
        create_test_account(&edevlet_db, &account, cost).await?;
    }
    {
        let mut tasks = JoinSet::new();
        let slots = Arc::new(Semaphore::new(cores.clamp(1, 4)));
        for v in &voters {
            let (pool, slots) = (edevlet_db.clone(), slots.clone());
            let account = TestAccount {
                identity: v.identity.clone(),
                password: v.password.clone(),
                birth_date: BIRTH_DATE.into(),
                province: PROVINCE,
            };
            tasks.spawn(async move {
                let _slot = slots.acquire().await.map_err(|e| e.to_string())?;
                create_test_account(&pool, &account, cost).await
            });
        }
        while let Some(r) = tasks.join_next().await {
            r.map_err(|_| "account task failed")??;
        }
    }
    edevlet_db.close().await;

    // Registration with e-Devlet (before the election exists: K is not per election).
    //
    // Each device logs in to e-Devlet's identified listener directly (as a voter's phone would) and
    // registers its K; e-Devlet's acknowledgement signature is checked. At the cutoff e-Devlet builds the
    // eligibility tree from every active K that meets the manifest's criteria.
    clock.phase("e-Devlet kaydı");
    let timings = Timings::default();
    let edevlet_key = Arc::new(keys.edevlet.clone());
    {
        let requests = Arc::new(Semaphore::new(limits::MAX_IN_FLIGHT));
        let mut tasks = JoinSet::new();
        for v in &voters {
            let (net, v, k, t, requests) = (
                net.clone(),
                v.clone(),
                edevlet_key.clone(),
                timings.clone(),
                requests.clone(),
            );
            tasks.spawn(async move {
                let _slot = requests.acquire().await.map_err(|e| e.to_string())?;
                device::register(&net, &v, &k, &t).await
            });
        }
        while let Some(r) = tasks.join_next().await {
            r.map_err(|_| "registration task failed")??;
        }
    }

    // The guest registers in the browser. The election is published only after that: its cutoff is
    // seconds away, and a voter who is not registered by then is not in the eligibility tree. When a person
    // sets the schedule, or the registration stays open for a while, the guest may also stay away.
    if let Some(g) = &guest {
        g.invite(&dir)?;
        if !s.panel && s.register_secs.is_none() {
            clock.phase("misafirin kaydı bekleniyor (tarayıcı)");
            g.wait_for_registration(&net).await?;
        }
    }

    // One proof here sets the schedule's windows: a permit proof for a throwaway secret in a one-leaf tree
    // of the election's depth, timed. The windows then fit this machine (a slow machine gets more time).
    let proof_secs = {
        let probe = Secret::random().map_err(|e| e.to_string())?;
        let leaf = P::eligibility_leaf(&probe, &id);
        let tree =
            MerkleTree::build_sorted(vec![leaf], usize::from(depth)).map_err(|e| e.to_string())?;
        let started = Instant::now();
        tokio::task::spawn_blocking(move || {
            let path = tree.path(0).map_err(|e| e.to_string())?;
            P::prove_permit(&probe, &id, &path, tree.root())
                .map(drop)
                .map_err(|e| e.to_string())
        })
        .await
        .map_err(|_| "probe proof failed")??;
        started.elapsed().as_secs_f64()
    };
    let (prep_secs, vote_secs) = windows(s.voters, proof_secs, provers, s.jitter_secs);
    let signed = if s.panel {
        // The person publishes the election in the panel; devtool takes the first one that its voters can
        // take part in.
        clock.phase("oylamanın panelden yayımlanması bekleniyor");
        let need = panel::Need {
            voters: s.voters,
            room: s.voters + usize::from(guest.is_some()),
            province: PROVINCE,
            preparation: prep_secs,
            voting: vote_secs,
            wide: matches!(
                P::proof_profile(0),
                zkv_core::manifest::ProofProfile::BabyBear8
            ),
        };
        panel::wait_for_election(&net, keys.admin.public_key(), &need).await?
    } else {
        // `--voting-only` runs measure a machine under full load, where a proof can take several times as long as
        // the probe above: a minute more in each window. It costs only waiting before the voting starts, since
        // such a run ends with its last decision.
        let extra = s.guest_secs.unwrap_or(if s.voting_only { 60 } else { 0 });
        let (prep_secs, vote_secs) = (prep_secs + extra, vote_secs + extra);
        // The schedule (Unix seconds). The cutoff is 15 s away (time to publish the manifest), or as far as
        // `--register` says; then
        // preparation (permits and commitments), a 15 s pause before voting so the administration can sign the
        // voting root, and the voting window. The voting server's scheduler moves the phases on these times.
        let now = crate::net::now();
        let cutoff = now + s.register_secs.unwrap_or(15);
        let schedule = Schedule {
            registration_cutoff: cutoff,
            preparation_start: cutoff,
            preparation_end: cutoff + 15 + prep_secs,
            voting_start: cutoff + 15 + prep_secs + 15,
            voting_end: cutoff + 15 + prep_secs + 15 + vote_secs,
        };

        // The administration publishes the election: the manifest is signed with the development admin key
        // and sent to e-Devlet first (which builds the eligibility tree at the cutoff), then to the voting
        // server.
        clock.phase("bildirgenin yayımı ve kesim");
        let signed = admin::manifest(
            &ManifestSpec {
                id,
                candidates: s.candidates,
                tree_depth: depth,
                proof_profile: P::proof_profile(s.group_size),
                schedule,
                ethereum: eth,
                contracts: contracts
                    .named()
                    .into_iter()
                    .map(|(name, a)| NamedAddress {
                        name: name.into(),
                        address: EthAddress(a.0.0),
                    })
                    .collect(),
                institution: EthAddress(sender.0.0),
                arweave,
                publisher: publisher_address,
                province: PROVINCE,
            },
            &keys,
        )?;
        admin::publish(&net, &signed).await?;
        signed
    };
    // From here on everything follows the published manifest. Its canonical bytes are kept: the Arweave
    // manifest item must be exactly these bytes.
    let manifest_bytes = signed.to_canonical_bytes().map_err(|e| e.to_string())?;
    let (id, depth, schedule) = (
        signed.manifest.election_id,
        signed.manifest.tree_depth,
        signed.manifest.schedule,
    );
    let hex = id.to_hex();
    if !P::is_profile_of(signed.manifest.proof_profile) {
        return Err(format!(
            "the election is of the {} profile, the run's devices prove in {}",
            signed.manifest.proof_profile.name(),
            P::KEY
        ));
    }
    let choices = signed.manifest.choice_count();
    let weights = s
        .distribution
        .clone()
        .unwrap_or_else(|| vec![1.0 / f64::from(choices); choices as usize]);
    let plan = assign(s.voters, choices, &weights, s.injections);
    describe(&mut summary, &signed.manifest, &plan);
    // How long to wait for a phase that starts at Unix time `t`: until then, plus a minute of slack.
    let until = |t: u64| Duration::from_secs(t.saturating_sub(crate::net::now()) + 60);
    admin::wait_for(
        &net,
        &id,
        ElectionPhase::Preparation,
        until(schedule.registration_cutoff),
    )
    .await?;
    // In an election from the panel the preparation may start later than the cutoff.
    let early = schedule.preparation_start.saturating_sub(crate::net::now());
    tokio::time::sleep(Duration::from_secs(early)).await;

    // Devices: the eligibility tree, proof 1, permit, commitment.
    //
    // Every device downloads e-Devlet's eligibility tree and checks e-Devlet's signature on its root (as
    // the voter application does); the tree is the same for all, so it is fetched and checked once here.
    clock.phase("izinler ve taahhütler");
    let a = Net::get(
        &net.edevlet_anonymous,
        &format!("/v1/elections/{hex}/eligibility"),
    )
    .await?;
    if !a.ok() {
        return Err(format!("eligibility tree: {}", a.code()));
    }
    let eligibility: P::EligibilityTree = a.json()?;
    let eligibility_leaves = P::verify_eligibility_tree(&eligibility, &keys.edevlet, &id, depth)
        .map_err(|e| format!("eligibility tree refused: {e}"))?;
    let eligibility_bytes = to_canonical_bytes(&eligibility).map_err(|e| e.to_string())?;
    let eligible = eligibility_leaves.len() as u32;
    let eligibility_tree = Arc::new(
        MerkleTree::build_sorted(eligibility_leaves, usize::from(depth))
            .map_err(|e| e.to_string())?,
    );
    // What every device task shares: the clients, the keys, the timing records, and two limits (proofs
    // at once, requests at once) that keep one machine from overloading itself or the relay.
    let ctx = Ctx {
        net: net.clone(),
        election: id,
        edevlet_key: edevlet_key.clone(),
        server_key: Arc::new(keys.server.clone()),
        choices,
        timings: timings.clone(),
        provers: Arc::new(Semaphore::new(provers)),
        requests: Arc::new(Semaphore::new(limits::MAX_IN_FLIGHT)),
        jitter_secs: s.jitter_secs,
        buckets: P::REQUEST_BUCKETS,
        receipt: Arc::default(),
    };
    // All devices at once (bounded by the limits in `ctx`): permit proof → permit from e-Devlet →
    // commitment to the voting server → wait for its decision. An `unsigned` voter sends its commitment
    // with a forged permit, which must be refused; any other refusal stops the run.
    let mut accepted: Vec<P::Commitment> = Vec::new();
    let mut unsigned_accepted = 0usize;
    {
        let mut tasks = JoinSet::new();
        for (i, v) in voters.iter().enumerate() {
            let (ctx, v, tree) = (ctx.clone(), v.clone(), eligibility_tree.clone());
            let unsigned = plan.unsigned.contains(&i);
            tasks.spawn(async move {
                let outcome = device::commit::<P>(&ctx, &v, &tree, unsigned).await;
                (P::commitment(&v.secret, &ctx.election), unsigned, outcome)
            });
        }
        while let Some(r) = tasks.join_next().await {
            let (c, unsigned, outcome) = r.map_err(|_| "commitment task failed")?;
            match outcome? {
                CommitOutcome::Accepted if !unsigned => accepted.push(c),
                CommitOutcome::Accepted => unsigned_accepted += 1,
                CommitOutcome::Refused(code) => {
                    *summary.commitment_refusals.entry(code.clone()).or_default() += 1;
                    if !unsigned {
                        return Err(format!("an honest commitment was refused: {code}"));
                    }
                }
            }
        }
    }
    summary.commitments_accepted = accepted.len();
    let refused: usize = summary.commitment_refusals.values().sum();
    summary.check(
        "imzasız taahhütler reddedildi",
        unsigned_accepted == 0 && refused == plan.unsigned.len(),
        format!("{} gönderildi, {refused} reddedildi", plan.unsigned.len()),
    );
    // The administration checks the voting tree against these (sorted like the tree's leaves).
    accepted.sort_by_key(|c| P::commitment_digest(c));

    // The administration signs the frozen voting tree; voting opens.
    //
    // At the end of preparation the voting server freezes the accepted commitments into the voting tree
    // and drafts its root. The administration rebuilds the tree, checks that every commitment it saw
    // accepted is in it, and signs the root. Then every device downloads the tree and checks the signed
    // root and every leaf's e-Devlet permit, as the voter application does.
    clock.phase("oylama kökünün imzası");
    if s.panel {
        eprintln!(
            "devtool: {} sahte seçmen hazır; hazırlık bitince oylama kökünü panelde imzalayın",
            accepted.len()
        );
    } else {
        let accepted: Vec<Vec<u8>> = accepted
            .iter()
            .map(|c| P::commitment_digest(c).to_byte_vec())
            .collect();
        admin::sign_voting_root(
            &net,
            &keys,
            &signed.manifest,
            &accepted,
            until(schedule.preparation_end),
        )
        .await?;
    }
    // A person may sign later than the start; after the end of the voting there is nothing to wait for.
    let opens = if s.panel {
        schedule.voting_end
    } else {
        schedule.voting_start
    };
    admin::wait_for(&net, &id, ElectionPhase::Voting, until(opens)).await?;
    let a = Net::get(&net.voting, &format!("/v1/elections/{hex}/voting-tree")).await?;
    if !a.ok() {
        return Err(format!("voting tree: {}", a.code()));
    }
    let voting: P::VotingTree = a.json()?;
    let voting_leaves =
        P::verify_voting_tree(&voting, keys.admin.public_key(), &id, depth, &keys.edevlet)
            .map_err(|e| format!("voting tree refused: {e}"))?;
    let voting_bytes = to_canonical_bytes(&voting).map_err(|e| e.to_string())?;
    // No accepted commitment may be left out, whoever signed the root.
    let missing = accepted
        .iter()
        .filter(|c| !voting_leaves.contains(&P::commitment_digest(c)))
        .count();
    if missing > 0 {
        return Err(format!(
            "{missing} accepted commitment(s) missing from the voting tree"
        ));
    }
    let voting_tree = Arc::new(
        MerkleTree::build_sorted(voting_leaves.clone(), usize::from(depth))
            .map_err(|e| e.to_string())?,
    );

    // Ballots, with the injections.
    //
    // Each voting device proves its ballot against the voting tree (proof 2) and sends it through the
    // relay, then waits for the decision and checks the server's signed receipt. A wrong-root voter first
    // proves against `other_tree` (the same leaves plus one fresh leaf, so a different root in which the
    // voter still has a path). `counted` keeps (N_e, vote, SHA-256 of the ballot's Arweave item) of each
    // counted ballot, for the end checks.
    clock.phase("oylar");
    let mut counted: Vec<(P::Nullifier, Vote, [u8; 32])> = Vec::new();
    // The bytes of the counted ballots' Arweave items (the guest's is added when found).
    let mut counted_bytes: u64 = 0;
    let mut injected_counted = 0usize;
    // The expected tally, with each race counted by the ballot that won it (see `Assignment::expected`),
    // and how many races each ballot (a, b) won.
    let mut expected = plan.expected.clone();
    let mut race_wins = [0usize; 2];
    {
        let mut tasks = JoinSet::new();
        for &(i, ballot_plan) in &plan.ballots {
            let (ctx, v, tree) = (ctx.clone(), voters[i].clone(), voting_tree.clone());
            let other = if matches!(ballot_plan, BallotPlan::WrongRoot(_)) {
                let own = P::commitment_digest(&P::commitment(&v.secret, &id));
                Arc::new(other_tree::<P>(&voting_leaves, &own, depth, &id)?)
            } else {
                voting_tree.clone()
            };
            tasks.spawn(async move {
                let outcomes = device::vote::<P>(&ctx, &v, &tree, &other, ballot_plan).await;
                (
                    P::nullifier(&v.secret, &ctx.election),
                    ballot_plan,
                    outcomes,
                )
            });
        }
        while let Some(r) = tasks.join_next().await {
            let (nullifier, ballot_plan, outcomes) = r.map_err(|_| "ballot task failed")?;
            let outcomes = outcomes?;
            // Which ballot of the plan must count (0 = the first sent, 1 = the one after a refused
            // injection) and with which vote; every other ballot of the plan must be refused.
            let (must_count, vote) = match ballot_plan {
                BallotPlan::Honest(v) => (0, v),
                BallotPlan::InvalidProof { proved, .. } => (1, proved),
                BallotPlan::WrongRoot(v) => (1, v),
                BallotPlan::Double { first, .. } => (0, first),
                // A race: whichever ballot reached the server first counts and the other is
                // refused. Its receipt (checked by the device) says which one; a second counted
                // ballot would be one N_e counted twice, which fails the injection check below.
                BallotPlan::Race { a, b } => {
                    let mut winner = None;
                    for (k, o) in outcomes.iter().enumerate() {
                        match o {
                            BallotOutcome::Counted {
                                item_sha256,
                                item_bytes,
                            } if winner.is_none() => {
                                winner = Some((k, *item_sha256, *item_bytes));
                            }
                            BallotOutcome::Counted { .. } => injected_counted += 1,
                            BallotOutcome::Refused(code) => {
                                *summary.ballot_refusals.entry(code.clone()).or_default() += 1;
                            }
                        }
                    }
                    let (k, item_sha256, item_bytes) =
                        winner.ok_or("both ballots of a race were refused: one must count")?;
                    counted_bytes += item_bytes as u64;
                    let vote = if k == 0 { a } else { b };
                    if k == 1 {
                        expected[a.0 as usize] -= 1;
                        expected[b.0 as usize] += 1;
                    }
                    race_wins[k] += 1;
                    counted.push((nullifier, vote, item_sha256));
                    continue;
                }
            };
            for (k, o) in outcomes.iter().enumerate() {
                match o {
                    BallotOutcome::Counted {
                        item_sha256,
                        item_bytes,
                    } if k == must_count => {
                        counted.push((nullifier, vote, *item_sha256));
                        counted_bytes += *item_bytes as u64;
                    }
                    BallotOutcome::Refused(code) if k != must_count => {
                        *summary.ballot_refusals.entry(code.clone()).or_default() += 1;
                    }
                    BallotOutcome::Counted { .. } => injected_counted += 1,
                    BallotOutcome::Refused(code) => {
                        return Err(format!("a correct ballot was refused: {code}"));
                    }
                }
            }
        }
    }
    summary.ballots_counted = counted.len();
    summary.expected_tally = expected.clone();
    // Each injected ballot must have been refused (one per invalid, wrong-root, double and race voter).
    let injected: usize = ["invalid", "wrong_root", "double", "race"]
        .iter()
        .map(|k| summary.injections.get(*k).copied().unwrap_or(0))
        .sum();
    let refused: usize = summary.ballot_refusals.values().sum();
    summary.check(
        "oy enjeksiyonları reddedildi",
        injected_counted == 0 && refused == injected,
        format!("{injected} gönderildi, {refused} reddedildi"),
    );
    let races = summary.injections.get("race").copied().unwrap_or(0);
    if races > 0 {
        summary.check(
            "aynı anda gönderilen iki oydan tam biri sayıldı",
            race_wins[0] + race_wins[1] == races && injected_counted == 0,
            format!(
                "{races} seçmen; önce varan sayıldı: a oyu {}, b oyu {} kez",
                race_wins[0], race_wins[1]
            ),
        );
    }
    // For the independent verifier that scripts/e2e runs at the end: the administration's public key, which
    // it pins, and another one, under which the election must not pass.
    for (file, key) in [
        ("admin.pub", keys.admin.public_key()),
        ("edevlet.pub", &keys.edevlet),
    ] {
        store::private_file(&dir.join(file), key.to_base64().as_bytes())?;
    }
    // And one fake voter's receipt, as the voter application saves it. It holds an N_e with its vote, so it
    // stays in the private run folder.
    if let Some(receipt) = ctx.receipt.get() {
        store::private_file(&dir.join("receipt.json"), receipt.as_bytes())?;
    }
    // Ascending N_e: the order of the published ballot list and of the receipt groups.
    counted.sort_by_key(|c| c.0);
    let ending = Ending {
        config,
        root,
        scenario: s,
        timings: &timings,
        voters: &voters,
        id,
        started_utc,
        git,
        memory,
        dir: dir.clone(),
    };
    // Every ballot is decided and its receipt checked: all that `--voting-only` measures. The election stays
    // open in the database; scripts/e2e ends the services and starts the next run with a fresh schema.
    if s.voting_only {
        proof_sizes(&mut summary, &timings);
        return finish(ending, clock, summary, None, Vec::new()).await;
    }

    // Closing, aggregation, the result checked and signed.
    //
    // At the end of voting the server closes the election (`counting`), queues the ballot proofs for
    // Arweave in N_e order and, once they are uploaded, queues the aggregation. The administration waits
    // for the aggregator's result folder, verifies it with verifier-cli, compares the server's draft with
    // the proof's statement and signs the result; the aggregator then writes it to the chain and queues
    // the aggregate proof for Arweave, and the server moves the election to `final`.
    // A BabyBear⁸ election aggregates nothing: its count is a recount of every ballot proof.
    clock.phase(if P::KEY == "babybear8" {
        "kapanış ve yeniden sayım"
    } else {
        "kapanış ve birleştirme"
    });
    admin::wait_for(
        &net,
        &id,
        ElectionPhase::Counting,
        until(schedule.voting_end),
    )
    .await?;
    let results_dir = config
        .path("AGGREGATOR_RESULTS_PATH")
        .map_err(|e| e.message().to_owned())?;
    let folder = results_dir.join(&hex);
    // Only a guard against a hang: the Arweave upload of every ballot proof comes first, and the
    // aggregation of 1,024 ballots alone takes about 40 minutes on 8 cores (docs/METRICS.md).
    let (signed_result, verifier_lines) = if s.panel {
        eprintln!(
            "devtool: oylar verildi; oylama kapanıp ispatlar birleşince sonucu panelde imzalayın"
        );
        panel::wait_for_result(
            &net,
            &keys,
            &signed.manifest,
            &folder,
            eligible,
            RESULT_WAIT,
        )
        .await?
    } else {
        admin::sign_result(
            &net,
            &keys,
            &signed.manifest,
            &folder,
            eligible,
            RESULT_WAIT,
        )
        .await?
    };
    let signed_result =
        P::signed_result(signed_result).ok_or("the signed result is of another proof profile")?;
    summary.verifier = verifier_lines;
    clock.phase("Ethereum ve Arweave yayını");
    admin::wait_for(&net, &id, ElectionPhase::Final, publish_wait(eth)).await?;

    // The survey (survey.rs): every fake voter whose ballot counted answers, and three attempts to answer for
    // someone else or to change an answer are refused.
    clock.phase("anket");
    let counted_nullifiers: HashSet<_> = counted.iter().map(|c| c.0).collect();
    let answering: Vec<Arc<Voter>> = voters
        .iter()
        .filter(|v| counted_nullifiers.contains(&P::nullifier(&v.secret, &id)))
        .cloned()
        .collect();
    let (ok, detail) =
        crate::survey::run::<P>(&ctx, &answering, &voting_tree, guest.is_some()).await?;
    summary.check(
        "ankete yalnızca oyun sahibi yanıt verebildi, ilk yanıt geçerli",
        ok,
        detail,
    );

    // End checks (module documentation, 1–5). Each one is a row of summary.json and of the report.
    clock.phase("son denetimler");
    let result = P::result_view(&signed_result.statement);
    summary.proven_tally = result.tally.to_vec();
    let digest = |b: &[u8]| -> [u8; 32] { Sha256::digest(b).into() };
    let items = match arweave {
        ArweaveProfile::Arlocal => {
            Some(crate::arweave::read_items(&net.arlocal, &owner, &id).await)
        }
        _ => None,
    };
    // The guest's ballot: the published entry that no fake voter cast. From here on it is one of the
    // counted ballots, so every check below covers it like the others.
    let mut guest_nullifier = None;
    let mut guest_sent_bytes: Option<u64> = None;
    if guest.is_some() {
        // Looked up in the copies the writer uploaded from: turbo-dev's gateway shows new items only after a
        // while. On ArLocal the comparison below still reads every item back, the guest's included.
        let pool = zkv_db::connect(config, Database::Voting, 1)
            .await
            .map_err(|e| e.to_string())?;
        let published = zkv_db::arweave::uploaded(&pool, &id, Kind::BallotList, Part::Only)
            .await
            .map_err(|e| e.to_string())?
            .and_then(|b| P::read_ballot_list(&b, &id).ok())
            .ok_or("the published ballot list could not be read")?;
        let found = guest::find_ballot(&published, &counted)?;
        let (ok, detail) = guest::compare::<P>(found.as_ref(), &dir, &keys.server, &id)?;
        summary.check(
            "misafirin oyu yayımlanan listede, fişindeki gibi",
            ok,
            detail,
        );
        if let Some((nullifier, vote)) = found {
            let part = P::ballot_part(&nullifier);
            let item = zkv_db::arweave::uploaded(&pool, &id, Kind::BallotProof, part)
                .await
                .map_err(|e| e.to_string())?
                .ok_or("the guest's ballot proof was not uploaded")?;
            *expected
                .get_mut(vote.0 as usize)
                .ok_or("the guest's vote is not a choice")? += 1;
            guest_nullifier = Some(P::nullifier_hex(&nullifier));
            counted.push((nullifier, vote, digest(&item)));
            // The guest's ballot was sent and counted: its item's bytes go into both totals.
            counted_bytes += item.len() as u64;
            guest_sent_bytes = Some(item.len() as u64);
            counted.sort_by_key(|c| c.0);
            summary.ballots_counted = counted.len();
            summary.expected_tally = expected.clone();
        }
        pool.close().await;
    }
    summary.check(
        "ispatlanan sayım beklenen sayıma eşit",
        result.tally == expected.as_slice(),
        format!("beklenen {:?}, ispatlanan {:?}", expected, result.tally),
    );
    summary.check(
        "sonuçtaki sayılar ağaçlara ve sayılan oylara eşit",
        result.eligible == eligible
            && result.commitments as usize == voting_leaves.len()
            && result.valid_ballots as usize == counted.len(),
        format!(
            "uygun {}, taahhüt {}, geçerli oy {}",
            result.eligible, result.commitments, result.valid_ballots
        ),
    );
    // 2. The chain: the aggregator's `chain read` code reads the institution's record for this election
    //    back from Anvil into a scratch file, which is compared with the folder's packet and removed.
    let packet = chain_cmd::load_folder(&folder)?.packet;
    let read_back = dir.join("packet.bin");
    let mut tries = 1;
    loop {
        let read = chain_cmd::run(
            ChainCommand::Read {
                network: eth,
                writer: EthAddress(sender.0.0).to_hex(),
                election: hex.clone(),
                out: Some(read_back.clone()),
            },
            &settings,
            &paths,
            &mut NoTerminal,
            &mut Vec::new(),
        )
        .await;
        match read {
            Ok(()) => break,
            // A public node may refuse for a while: that must not lose the report of a run already paid for.
            Err(_) if eth != EthProfile::Anvil && tries < LIVE_TRIES => {
                tries += 1;
                tokio::time::sleep(LIVE_WAIT).await;
            }
            Err(e) => return Err(e),
        }
    }
    let chain_packet = std::fs::read(&read_back).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&read_back);
    summary.check(
        "zincirden geri okunan paket klasördekiyle aynı",
        chain_packet == packet,
        format!("{} bayt", packet.len()),
    );
    // Sizes for the report.
    summary
        .sizes
        .insert("aggregate_packet".into(), packet.len().to_string());
    if let Ok(m) = std::fs::metadata(folder.join("final.bin")) {
        summary
            .sizes
            .insert("final_proof".into(), m.len().to_string());
    }
    proof_sizes(&mut summary, &timings);
    // The space the ballots take (docs/decisions.md, "Raporlarda cihaz bilgisi ve okunaklılık"): every
    // ballot sent (refused ones too) and the counted ones, each as its Arweave item (`BallotProofItem`).
    let (mut sent, mut sent_bytes) = timings.size_total(Size::BallotItem);
    if let Some(b) = guest_sent_bytes {
        (sent, sent_bytes) = (sent + 1, sent_bytes + b);
    }
    for (key, value) in [
        ("ballots_sent", sent as u64),
        ("ballots_sent_bytes", sent_bytes),
        ("ballots_counted_bytes", counted_bytes),
    ] {
        summary.sizes.insert(key.into(), value.to_string());
    }

    // The (N_e, vote) list this run expects to find published: the counted ballots, sorted by N_e.
    let entries: Vec<(P::Nullifier, Vote)> = counted.iter().map(|&(n, v, _)| (n, v)).collect();
    let list = P::ballot_list(id, &entries)?;
    // 3. Arweave: every item the publisher posted for this election, found on ArLocal by owner and tags,
    //    its chunks joined and digest-checked (arweave.rs). Compared by SHA-256 with what the run expects:
    //    the manifest, both trees as downloaded, each counted ballot's proof item, the ballot list and the
    //    aggregate packet; nothing may be missing, different or extra.
    if let Some(items) = items {
        match items {
            Ok(items) => {
                let total: usize = items.values().map(Vec::len).sum();
                summary
                    .sizes
                    .insert("arweave_items".into(), items.len().to_string());
                summary
                    .sizes
                    .insert("arweave_bytes".into(), total.to_string());
                let mut expected: BTreeMap<ItemKey, [u8; 32]> = BTreeMap::new();
                expected.insert((Kind::Manifest, Part::Only), digest(&manifest_bytes));
                expected.insert(
                    (Kind::EligibilityTree, Part::Only),
                    digest(&eligibility_bytes),
                );
                expected.insert((Kind::VotingTree, Part::Only), digest(&voting_bytes));
                expected.insert((Kind::BallotList, Part::Only), digest(&list));
                // The packet the chain holds: the aggregate proof's in BabyBear⁴, the signed result
                // alone in BabyBear⁸.
                expected.insert((Kind::AggregateProof, Part::Only), digest(&packet));
                // Every proof below the final one, as the aggregator's folder holds it (BabyBear⁴).
                for (key, item) in P::layer_items(&folder, &id)? {
                    expected.insert(key, digest(&item));
                }
                // The order to end the preparation early, if the person at the panel gave one.
                if let Some(order) = admin::info(&net, &id).await?.preparation_end {
                    let order = to_canonical_bytes(&order).map_err(|e| e.to_string())?;
                    expected.insert((Kind::PreparationEnd, Part::Only), digest(&order));
                }
                for (n, _, item) in &counted {
                    expected.insert((Kind::BallotProof, P::ballot_part(n)), *item);
                }
                let got: BTreeMap<_, [u8; 32]> =
                    items.iter().map(|(k, b)| (*k, digest(b))).collect();
                let wrong = expected
                    .iter()
                    .filter(|(k, d)| got.get(*k) != Some(*d))
                    .count();
                let extra = got.keys().filter(|k| !expected.contains_key(*k)).count();
                summary.check(
                    "Arweave öğeleri beklenenle bayt bayt aynı",
                    wrong == 0 && extra == 0,
                    format!(
                        "{} öğe; eksik ya da farklı {wrong}, fazla {extra}",
                        items.len()
                    ),
                );
                match items
                    .get(&(Kind::BallotList, Part::Only))
                    .map(|b| P::read_ballot_list(b, &id))
                {
                    Some(Ok(published)) => {
                        // 4. Anyone can rebuild the receipt commitment from the published list
                        //    (BabyBear⁴: in groups of 2^group_depth, each group's receipt root, folded;
                        //    BabyBear⁸: every receipt leaf folded).
                        let (rebuilt, note) = P::rebuilt_receipt_commitment(&published, &folder)?;
                        summary.check(
                            "listeden kurulan fiş taahhüdü imzalı sonuçtakiyle aynı",
                            rebuilt == *result.receipt_commitment,
                            note,
                        );
                        // 5. Each fake voter finds their own (N_e, vote) in the published list.
                        let missing = counted
                            .iter()
                            .filter(|(n, v, _)| !published.contains(&(*n, *v)))
                            .count();
                        summary.check(
                            "her sahte seçmenin oyu yayımlanan listede",
                            missing == 0,
                            format!("{} seçmen, {missing} eksik ya da farklı", counted.len()),
                        );
                    }
                    _ => summary.check(
                        "yayımlanan oy listesi okunuyor",
                        false,
                        "missing or malformed",
                    ),
                }
            }
            Err(e) => summary.check("Arweave öğeleri okunuyor", false, e),
        }
    } else {
        // Turbo's items are read through an ar.io gateway (TLS), which devtool does not do: the receipt
        // commitment is checked against this run's own list instead. The independent verifier reads them
        // back afterwards (scripts/e2e).
        let (rebuilt, _) = P::rebuilt_receipt_commitment(&entries, &folder)?;
        summary.check(
            "fiş taahhüdü (bu koşunun listesinden) imzalı sonuçtakiyle aynı",
            rebuilt == *result.receipt_commitment,
            format!("{}: Arweave'den geri okuma yapılmadı", arweave.as_str()),
        );
    }
    // Gas and transactions of the institution's account during the run (report only; not a check).
    if let Some(c) = &anvil_rpc {
        summary.chain = chain_usage(c, from_block, &sender.to_string()).await.ok();
    }
    // The election's spending in the voting database (docs/decisions.md, "Harcamaların kaydı"): each of the
    // institution's transactions of the run, and the cost of each uploaded Arweave item. Counts only.
    // The same record goes into spending.json with the USD rates used.
    let spent = read_spending(config, &id).await;
    if let (EthProfile::Sepolia, Ok(s)) = (eth, &spent) {
        match receipts(&chain, sender, s).await {
            Ok(usage) => summary.chain = Some(usage),
            Err(e) => summary.check("harcamalar veritabanına kaydedildi", false, e),
        }
    }
    if let Some(usage) = summary.chain.clone() {
        let (ok, detail) = match &spent {
            Ok(s) => spending_check(s, &usage),
            Err(e) => (false, e.clone()),
        };
        summary.check("harcamalar veritabanına kaydedildi", ok, detail);
    }
    let spending = match spent {
        Ok(s) => {
            let (rates, mainnet) = prices(config).await?;
            let mut file = SpendingFile::new(s, rates, Some(mainnet));
            file.inclusion = crate::net::inclusion_times(config)
                .await
                .into_iter()
                .map(|(kind, (transactions, seconds))| {
                    (
                        kind,
                        Inclusion {
                            transactions,
                            seconds,
                        },
                    )
                })
                .collect();
            Some(file)
        }
        Err(_) => None,
    };
    let private: Vec<String> = guest
        .iter()
        .flat_map(Guest::private_values)
        .chain(guest_nullifier)
        .collect();
    finish(ending, clock, summary, spending, private).await
}

/// The two proofs' sizes, smallest–largest, for the report.
fn proof_sizes(summary: &mut RunSummary, timings: &Timings) {
    for (key, kind) in [
        ("permit_proof", Size::PermitProof),
        ("ballot_proof", Size::BallotProof),
    ] {
        if let Some((lo, hi)) = timings.size_range(kind) {
            summary.sizes.insert(key.into(), format!("{lo}–{hi}"));
        }
    }
}

/// What [`finish`] needs of a run besides its summary.
struct Ending<'a> {
    config: &'a Config,
    root: &'a Path,
    scenario: &'a Scenario,
    timings: &'a Timings,
    voters: &'a [Arc<Voter>],
    id: ElectionId,
    started_utc: String,
    git: runinfo::Git,
    memory: runinfo::MemorySampler,
    /// The run folder.
    dir: PathBuf,
}

/// The end of a run, whole or `--voting-only`: closes the timeline, summarizes the timings per stage, looks for
/// voters' values in the metrics and in the public files, and writes the run folder's files. `private` holds
/// the values of the guest, who is not among the fake voters.
async fn finish(
    end: Ending<'_>,
    mut clock: Clock,
    mut summary: RunSummary,
    spending: Option<SpendingFile>,
    private: Vec<String>,
) -> Result<(RunSummary, PathBuf), String> {
    let Ending {
        config,
        root,
        scenario: s,
        timings,
        voters,
        id,
        started_utc,
        git,
        memory,
        dir,
    } = end;
    clock.close();
    summary.phases = clock.spans;
    summary.total_s = clock.start.elapsed().as_secs_f64();
    summary.peak_rss_mib = limits::peak_rss_mib();
    let all = timings.all();
    for stage in Stage::ALL {
        let values: Vec<f64> = all
            .iter()
            .filter(|(s, _)| *s == stage)
            .map(|(_, v)| *v)
            .collect();
        if let Some(sum) = stats::summarize(&values) {
            summary.stages.insert(stage.as_str().into(), sum);
        }
    }
    // Privacy: the four public files must hold no fake voter's value (their secret s, K, N_e and C_e,
    // identity and password) and no address. They are rendered, scanned, and only then written; the
    // check's own row carries counts only.
    // (The repository's path is scanned for too: it names the machine's user.)
    // So are the machine's host name, the user's name and home folder (docs/decisions.md, "Rapor ekleri").
    let mut needles = vec![
        "127.0.0.1".to_owned(),
        "localhost".to_owned(),
        root.display().to_string(),
    ];
    needles.extend(runinfo::private_names());
    // Both profiles' values: every device registered both K.
    for v in voters {
        needles.extend([
            hex::encode(v.secret.expose_bytes()),
            v.secret.registration_key().to_hex(),
            v.secret.nullifier(&id).to_hex(),
            v.secret.commitment(&id).to_hex(),
            v.secret.registration_key_wide().to_hex(),
            v.secret.nullifier_wide(&id).to_hex(),
            v.secret.commitment_wide(&id).to_hex(),
            v.identity.clone(),
            v.password.clone(),
        ]);
    }
    needles.extend(private);
    // The same values must not be in any service's live metrics either (docs/METRICS.md): every
    // configured /metrics listener is read once more, now that the election is over.
    let (scraped, found) = crate::net::scan_metrics(config, &needles).await;
    summary.check(
        "metriklerde seçmen değeri ve adres yok",
        scraped > 0 && found.is_empty(),
        format!(
            "{scraped} metrik ucu okundu, {} değer tarandı; sorun: {}",
            needles.len(),
            if found.is_empty() {
                "yok".to_owned()
            } else {
                found.join(", ")
            }
        ),
    );
    // The worker's steps, before the services stop (every service of a run starts with it, so the metrics are
    // the run's own).
    summary.worker_steps = crate::net::worker_phases(config)
        .await
        .into_iter()
        .map(|([job, step], (jobs, seconds))| WorkerStep {
            job,
            step,
            jobs,
            seconds,
        })
        .collect();
    let run = RunInfo {
        format: runinfo::RUN_FORMAT.into(),
        started_utc,
        git,
        hardware: runinfo::hardware(),
        in_container: runinfo::in_container(),
        eth_profile: summary.eth.clone(),
        arweave_profile: summary.arweave.clone(),
        proof_profile: summary.proof_profile.clone(),
        tree_depth: summary.tree_depth,
        group_size: summary.group_size,
        voters: summary.voters,
        candidates: summary.candidates,
        direct: summary.direct,
        injection_shares: BTreeMap::from([
            ("invalid".to_owned(), s.injections.invalid),
            ("wrong_root".to_owned(), s.injections.wrong_root),
            ("double".to_owned(), s.injections.double),
            ("race".to_owned(), s.injections.race),
            ("unsigned".to_owned(), s.injections.unsigned),
        ]),
        seed: None,
        randomness: runinfo::RANDOMNESS.into(),
        memory: memory.read(),
        // `docker info` blocks: off the async threads.
        postgres: tokio::task::spawn_blocking(runinfo::postgres_host)
            .await
            .ok()
            .flatten(),
        services: Some(runinfo::service_settings(config).await),
    };
    drop(memory);
    let mut inputs = Inputs {
        summary,
        timings: all,
        run: Some(run),
        spending,
        verifier: None,
    };
    let public = crate::report::files(&inputs)?;
    // The device's model may hold the host name when it is a word of the model's name, and only there.
    let leaked =
        crate::report::leaks_outside(&public, &needles, &crate::report::allowed_texts(&inputs));
    inputs.summary.check(
        "açık dosyalarda seçmen değeri ve adres yok",
        leaked.is_empty(),
        format!(
            "{} dosya, {} değer tarandı; bulunan dosya: {}",
            public.len(),
            needles.len(),
            if leaked.is_empty() {
                "yok".to_owned()
            } else {
                leaked.join(", ")
            }
        ),
    );
    crate::report::write_all(&dir, &inputs)?;
    Ok((inputs.summary, dir))
}

/// A whole-number setting (the Argon2 cost); the error names the key, never the value.
fn number(config: &Config, key: &str) -> Result<u32, String> {
    config
        .require(key)
        .map_err(|e| e.message().to_owned())?
        .parse()
        .map_err(|_| format!("{key}: not a number"))
}

/// The profiles of a run: devtool's flags against the configuration the services run with. Ethereum's main
/// network is refused anywhere (usage error); Arweave's is taken only when `--arweave arweave-mainnet` names
/// it, which checks the election too (`args::check_permanent`): a setting left in `.env` is not enough.
pub fn resolve_profiles(
    config_eth: Option<&str>,
    config_arweave: Option<&str>,
    s: &Scenario,
) -> Result<(EthProfile, ArweaveProfile), String> {
    let eth = crate::args::eth_profile(config_eth.unwrap_or("anvil"))
        .map_err(|e| format!("ETH_PROFILE: {e}"))?;
    if eth != s.eth {
        return Err(format!(
            "the services run with ETH_PROFILE={}",
            eth.as_str()
        ));
    }
    let configured = crate::args::arweave_profile(config_arweave.unwrap_or("arlocal"))
        .map_err(|e| format!("ARWEAVE_PROFILE: {e}"))?;
    // Such a run spends on the manifest and shows nothing for it: only where it costs nothing.
    if s.voting_only && (eth, configured) != (EthProfile::Anvil, ArweaveProfile::Arlocal) {
        return Err("--voting-only: anvil and arlocal only".into());
    }
    if configured == ArweaveProfile::ArweaveMainnet && s.arweave.is_none() {
        return Err(
            "ARWEAVE_PROFILE: arweave-mainnet is permanent; only with --arweave arweave-mainnet"
                .into(),
        );
    }
    match s.arweave {
        Some(a) if a != configured => Err(format!(
            "the writer runs with ARWEAVE_PROFILE={}",
            configured.as_str()
        )),
        _ => Ok((eth, configured)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apportion_adds_up_by_largest_remainder() {
        assert_eq!(apportion(7, &[0.5, 0.3, 0.2]), vec![4, 2, 1]);
        assert_eq!(apportion(10, &[1.0 / 3.0; 3]), vec![4, 3, 3]);
        assert_eq!(apportion(0, &[0.5, 0.5]), vec![0, 0]);
        assert_eq!(apportion(5, &[1.0, 0.0]), vec![5, 0]);
    }

    #[test]
    fn assignment_spreads_injections_and_expects_every_voter_once() {
        let inj = Injections {
            invalid: 0.125,
            double: 0.125,
            race: 0.125,
            wrong_root: 0.125,
            unsigned: 0.125,
        };
        let a = assign(8, 3, &[1.0 / 3.0; 3], inj);
        assert_eq!(a.unsigned, vec![7]);
        assert_eq!(a.ballots.len(), 7);
        assert_eq!(a.expected.iter().sum::<u32>(), 7);
        assert_eq!(a.expected, vec![3, 2, 2]);
        // Votes dealt round-robin: 0, 1, 2, 0, 1, 2, 0.
        let plans: Vec<_> = a.ballots.iter().map(|b| b.1).collect();
        assert_eq!(
            plans[0],
            BallotPlan::InvalidProof {
                proved: Vote(0),
                sent: Vote(1)
            }
        );
        assert_eq!(plans[1], BallotPlan::WrongRoot(Vote(1)));
        assert_eq!(
            plans[2],
            BallotPlan::Double {
                first: Vote(2),
                second: Vote(0)
            }
        );
        assert_eq!(
            plans[3],
            BallotPlan::Race {
                a: Vote(0),
                b: Vote(1)
            }
        );
        assert!(
            plans[4..]
                .iter()
                .all(|p| matches!(p, BallotPlan::Honest(_)))
        );
        // The tally counts each voter's counted vote once (a race by its `a` vote).
        let mut tally = [0u32; 3];
        for p in &plans {
            let v = match *p {
                BallotPlan::Honest(v) | BallotPlan::WrongRoot(v) => v,
                BallotPlan::InvalidProof { proved, .. } => proved,
                BallotPlan::Double { first, .. } => first,
                BallotPlan::Race { a, .. } => a,
            };
            tally[v.0 as usize] += 1;
        }
        assert_eq!(tally.to_vec(), a.expected);
        // No injections: everyone honest.
        let a = assign(5, 2, &[0.6, 0.4], Injections::default());
        assert_eq!(a.expected, vec![3, 2]);
        assert!(a.unsigned.is_empty());
    }

    #[test]
    fn depth_leaves_room_and_windows_grow_with_the_work() {
        assert_eq!(tree_depth(8), 4);
        assert_eq!(tree_depth(64), 7);
        assert_eq!(tree_depth(1024), 10);
        assert_eq!(tree_depth(1), 2);
        let (p, v) = windows(8, 0.1, 8, 0.0);
        assert!(p >= 30 && v >= p);
        let (p, _) = windows(1024, 0.1, 8, 0.0);
        assert!(p >= 30 + 38);
    }

    fn scenario(eth: EthProfile, arweave: Option<ArweaveProfile>) -> Scenario {
        match crate::args::parse(&[
            "scenario".into(),
            "full".into(),
            "--voters".into(),
            "8".into(),
        ])
        .unwrap()
        {
            crate::args::Command::Scenario(mut s) => {
                s.eth = eth;
                s.arweave = arweave;
                s
            }
            other => unreachable!("{other:?}"),
        }
    }

    #[test]
    fn a_main_network_in_the_configuration_is_refused_too() {
        let s = scenario(EthProfile::Anvil, None);
        assert!(
            resolve_profiles(Some("mainnet"), Some("arlocal"), &s)
                .unwrap_err()
                .contains("no mainnet")
        );
        // Arweave mainnet has to be named: a setting left over from an earlier run is refused.
        assert!(
            resolve_profiles(Some("anvil"), Some("arweave-mainnet"), &s)
                .unwrap_err()
                .contains("only with --arweave arweave-mainnet")
        );
        let named = scenario(EthProfile::Sepolia, Some(ArweaveProfile::ArweaveMainnet));
        assert_eq!(
            resolve_profiles(Some("sepolia"), Some("arweave-mainnet"), &named).unwrap(),
            (EthProfile::Sepolia, ArweaveProfile::ArweaveMainnet)
        );
        assert!(resolve_profiles(Some("sepolia"), Some("turbo-dev"), &named).is_err());
        assert_eq!(
            resolve_profiles(Some("anvil"), Some("turbo-dev"), &s).unwrap(),
            (EthProfile::Anvil, ArweaveProfile::TurboDev)
        );
        let s = scenario(EthProfile::Anvil, Some(ArweaveProfile::TurboDev));
        assert!(resolve_profiles(Some("anvil"), Some("arlocal"), &s).is_err());
        // A run without a result spends nothing on a live network.
        let mut s = scenario(EthProfile::Anvil, None);
        s.voting_only = true;
        assert!(resolve_profiles(Some("anvil"), Some("arlocal"), &s).is_ok());
        assert!(resolve_profiles(Some("anvil"), Some("turbo-dev"), &s).is_err());
        let mut s = scenario(EthProfile::Sepolia, None);
        s.voting_only = true;
        assert!(resolve_profiles(Some("sepolia"), Some("arlocal"), &s).is_err());
    }
}
