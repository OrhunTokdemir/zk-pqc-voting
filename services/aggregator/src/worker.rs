// SPDX-License-Identifier: MIT OR Apache-2.0

//! The aggregator's queue loop (`aggregator run`, docs/decisions.md, "Faz 8", "Kuyruk işleri").
//!
//! Two job kinds, one at a time (an aggregation uses the machine's cores and most of its memory):
//!
//! - **`aggregate {"election_id": hex}`**, queued by the voting server's scheduler once the election is
//!   closed and every counted ballot's proof and the (N_e, vote) list are on Arweave. It proves the
//!   groups and merges them ([`zkv_circuits::election::aggregate_election`], on a blocking thread),
//!   writes the result folder (`<AGGREGATOR_RESULTS_PATH>/<election hex>/`: the layout of
//!   [`zkv_circuits::publish`], with the published ballot list, every counted ballot's `ballot-proof` item
//!   for the administration's full recount, and `nullifiers.bin`), records the unsigned result in `results`
//!   and marks the ballots `grouped`. The ballot list must be the one published at closing, byte for byte. If no valid ballot was counted there is nothing to prove: the folder then
//!   holds the empty ballot list and no proof, and the result is all zeros. The administration then checks the folder (verifier-cli) and signs the
//!   result through the voting server. An election of the **BabyBear⁸ profile** is not aggregated: the
//!   same job counts it by verifying every ballot proof on its own ([`crate::recount`]).
//! - **`chain_write {"election_id": hex}`**, queued when the administration's signature arrives. It writes
//!   the signed result as `result.bin` into the folder, sends the folder to Ethereum with exactly the code
//!   of `aggregator chain write` ([`crate::chain_cmd`]: every check, then read back and compare), queues
//!   the proofs below the final one as `layer-proof` Arweave items and the packet as the `aggregate-proof`
//!   item, and sets `results.chain_done`.
//!
//! The loop writes to `anvil` freely and to `sepolia` only within a limit the project owner approved
//! (docs/decisions.md, "Sepolia harcama sınırı"; `spending_limits`, migration 0010): an election starts with
//! nothing allowed, or with one step of `SEPOLIA_BUDGET_ETH` when the run was approved on the terminal
//! (`aggregator run --allow-sepolia`, started by scripts/e2e after its question). At the limit the job stops,
//! what it needs is noted, and the owner allows one more step in the panel or with `aggregator allow-more`.
//! Mainnet is never written from the loop: that is the owner's own command (`aggregator chain write --network
//! mainnet`).
//!
//! **What the panel shows meanwhile** (docs/decisions.md, "Panelde canlı izleme"): both jobs note how far they are in
//! `progress` ([`zkv_db::progress`]): every proven group and merge, every mined transaction, a failed attempt. The
//! notes go through the pool, not through the job's transaction, so they can be seen while the job runs.
//!
//! Both jobs can run again after a crash: the folder is written to a temporary name and renamed, the
//! result row and the Arweave item exist once, and the chain write sends only what the chain lacks.
//! **Known limit:** the `aggregate` job keeps its transaction open while it proves (minutes for 1,024
//! ballots); it locks only its own job row.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use zkv_api::publication::{
    BallotEntry, BallotList, BallotProofItem, Kind, LayerId, LayerProofItem, Part,
};
use zkv_api::{API_VERSION, ProofBytes};
use zkv_chain::guard::NoTerminal;
use zkv_chain::{Policy, Settings};
use zkv_circuits::aggregate::serialize_agg;
use zkv_circuits::ballot::{Ballot, ElectionShape};
use zkv_circuits::election::{
    Event, Options, Plan, Stage, aggregate_election, options_for_budget, parallel_for_budget,
};
use zkv_circuits::merge::{Place, layers};
use zkv_circuits::publish::{load_proof, place_path, save_ballots, save_empty, save_result};
use zkv_core::codec::from_canonical_bytes;
use zkv_core::manifest::SignedManifest;
use zkv_core::profile::EthProfile;
use zkv_core::statement::{EligibilityRoot, Signed, VotingRoot};
use zkv_core::{ChainPacket, ElectionId, Nullifier, Vote};
use zkv_db::progress::{self, Notes, Step, event};
use zkv_db::queue::MAX_ATTEMPTS;
use zkv_db::spending::{self, AT_LIMIT};
use zkv_db::{Job, JobKind, Waiter};

use crate::chain_cmd::{self, NULLIFIERS, Paths, SIGNED_RESULT};
use crate::metrics::{
    AGGREGATION, AGGREGATION_GROUP, AGGREGATION_MERGE, AGGREGATION_PEAK_RSS, JOB_DURATION,
    JOB_RETRIES, group_size_label,
};

/// The job kinds this loop takes.
pub const KINDS: [JobKind; 2] = [JobKind::Aggregate, JobKind::ChainWrite];

/// The payload of both jobs (the same type the voting server enqueues them with).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElectionJob {
    pub election_id: String,
}

/// The loop's settings from the configuration (`aggregator run`); errors name the key, never a value.
pub struct LoopSettings {
    pub settings: Settings,
    pub eth_profile: EthProfile,
    pub results_dir: PathBuf,
    pub memory_budget_gb: f64,
    pub max_group_depth: usize,
}

impl LoopSettings {
    /// Reads `AGGREGATOR_MEMORY_BUDGET_GB` (a number of GB, at least 1), `AGGREGATOR_GROUP_SIZE` (a power
    /// of two from 2 to 32), `AGGREGATOR_RESULTS_PATH` (a path, relative to the repository root), the
    /// Ethereum profile and the chain settings.
    pub fn from_config(config: &zkv_config::Config) -> Result<Self, String> {
        let msg = |e: zkv_config::ConfigError| e.message().to_owned();
        let memory_budget_gb: f64 = config
            .require("AGGREGATOR_MEMORY_BUDGET_GB")
            .map_err(msg)?
            .parse()
            .ok()
            .filter(|g: &f64| g.is_finite() && *g >= 1.0)
            .ok_or("AGGREGATOR_MEMORY_BUDGET_GB: a number of GB, at least 1")?;
        let group_size: usize = config
            .require("AGGREGATOR_GROUP_SIZE")
            .map_err(msg)?
            .parse()
            .ok()
            .filter(|n: &usize| n.is_power_of_two() && (2..=32).contains(n))
            .ok_or("AGGREGATOR_GROUP_SIZE: a power of two from 2 to 32")?;
        Ok(Self {
            settings: Settings::from_config(config).map_err(|e| e.to_string())?,
            eth_profile: config.eth_profile().map_err(msg)?,
            results_dir: config.path("AGGREGATOR_RESULTS_PATH").map_err(msg)?,
            memory_budget_gb,
            // The group size as a tree depth: 32 → 5.
            max_group_depth: group_size.trailing_zeros() as usize,
        })
    }
}

/// What the loop needs.
pub struct Worker {
    pub pool: PgPool,
    /// Chain settings (crates/chain), for the `chain_write` job.
    pub settings: Settings,
    /// The Ethereum profile of this deployment (`ETH_PROFILE`): `anvil`, or `sepolia` within approved limits.
    pub eth_profile: EthProfile,
    /// The owner approved this run's Sepolia writes on the terminal: an election starts with one step of
    /// `SEPOLIA_BUDGET_ETH` allowed, and the loop ends at the limit so that the terminal can ask. `false`: the
    /// loop goes on with other jobs and the approval comes from the panel.
    pub sepolia_approved: bool,
    /// The wait before a failed Sepolia write is tried again, doubled with every attempt ([`RETRY_WAIT`]).
    pub retry_wait: Duration,
    pub paths: Paths,
    /// `AGGREGATOR_RESULTS_PATH`: one folder per election.
    pub results_dir: PathBuf,
    /// `AGGREGATOR_MEMORY_BUDGET_GB`; the free memory caps it further when a job starts.
    pub memory_budget_gb: f64,
    /// log2 of `AGGREGATOR_GROUP_SIZE`: the largest group the configuration allows (the manifest's
    /// `group_size` caps it further, per election).
    pub max_group_depth: usize,
    /// Where progress lines go (never an N_e, a vote or a proof).
    pub log: Arc<dyn Fn(&str) + Send + Sync>,
}

/// One Sepolia block and a little more: a public node may be a block behind, or refuse for a while.
pub const RETRY_WAIT: Duration = Duration::from_secs(15);

/// Progress lines on stderr, prefixed with the program name.
pub fn stderr_log() -> Arc<dyn Fn(&str) + Send + Sync> {
    Arc::new(|line: &str| eprintln!("aggregator: {line}"))
}

/// Why a job did not finish: a fixed word for `jobs.last_error`.
#[derive(Debug)]
pub(crate) struct Failure(pub(crate) &'static str);

impl From<sqlx::Error> for Failure {
    fn from(_: sqlx::Error) -> Self {
        Self("db_error")
    }
}

impl From<zkv_db::Error> for Failure {
    fn from(_: zkv_db::Error) -> Self {
        Self("db_error")
    }
}

/// Reports the public address this deployment writes results from, for the admin API (`wallets` table) and
/// for the manifests it prepares. Nothing to report for a key that is opened only for a write (mainnet).
pub async fn report_wallet(
    pool: &PgPool,
    settings: &Settings,
    profile: EthProfile,
) -> Result<(), String> {
    if profile == EthProfile::AnvilFork {
        return Ok(()); // a preview on a local copy; nothing is written from it
    }
    let target = settings.target(profile).map_err(|e| e.to_string())?;
    if let Some(address) = target.key_address().map_err(|e| e.to_string())? {
        zkv_db::wallets::report(
            pool,
            zkv_db::wallets::CHAIN_WRITER,
            "ethereum",
            profile.as_str(),
            &address.to_checksum(None),
        )
        .await
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Takes jobs one at a time until the process ends. Returns `Ok` only with [`Worker::sepolia_approved`], when a
/// write stopped at its spending limit.
pub async fn run(worker: Arc<Worker>) -> Result<(), zkv_db::Error> {
    let waiter = Waiter::new(&worker.pool).await?;
    loop {
        match zkv_db::next_job(&worker.pool, &waiter, &KINDS).await {
            Ok(job) => {
                if handle(&worker, job).await == Ended::AtLimit && worker.sepolia_approved {
                    return Ok(());
                }
            }
            Err(_) => {
                (worker.log)("taking a job failed (database); retrying");
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
}

/// Takes one job if there is one and finishes it; `Ok(false)` when the queue has none. For tests.
pub async fn process_one(worker: &Worker) -> Result<bool, zkv_db::Error> {
    match zkv_db::take(&worker.pool, &KINDS).await? {
        Some(job) => {
            handle(worker, job).await;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// How [`handle`] left a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Done,
    /// Put back into the queue, or marked `failed` after the last attempt.
    Retried,
    /// A chain write that waits for the owner at its spending limit.
    AtLimit,
}

/// Finishes `job`: completes it, puts it back with an error kind, or stops it at the spending limit.
pub async fn handle(worker: &Worker, mut job: Job) -> Ended {
    let started = Instant::now();
    let kind = job.kind();
    let election = job
        .payload::<ElectionJob>()
        .ok()
        .and_then(|p| ElectionId::from_hex(&p.election_id).ok());
    let result = match (&election, kind) {
        (Some(id), JobKind::Aggregate) => aggregate(worker, job.conn(), id).await,
        (Some(id), JobKind::ChainWrite) => chain_write(worker, job.conn(), id).await,
        (Some(_), _) => Err(Failure("wrong_kind")),
        (None, _) => Err(Failure("bad_payload")),
    };
    let (ended, finished) = match result {
        Ok(()) => (Ended::Done, job.complete().await),
        // Trying again changes nothing: the owner has to allow more first.
        Err(Failure(AT_LIMIT)) => (Ended::AtLimit, job.stop(AT_LIMIT).await),
        Err(Failure(why)) => {
            (worker.log)(&format!("{kind}: {why}; the job is retried"));
            JOB_RETRIES.inc(&[kind.as_str()]);
            if let Some(id) = &election {
                let step = match kind {
                    JobKind::ChainWrite => Step::Ethereum,
                    _ => Step::Count,
                };
                let last = job.attempts() + 1 >= MAX_ATTEMPTS;
                let event = if last { event::FAILED } else { event::RETRY };
                let count = None;
                // Only a note: the job goes its way without it.
                let _ =
                    progress::add(&worker.pool, id, progress::Note { step, event, count }).await;
            }
            if why == CHAIN_WRITE_FAILED && worker.eth_profile == EthProfile::Sepolia {
                // A public node that lags or refuses for a while must not use up the attempts at once.
                tokio::time::sleep(worker.retry_wait * (1 << job.attempts().clamp(0, 4))).await;
            }
            (Ended::Retried, job.retry(why).await.map(drop))
        }
    };
    JOB_DURATION.observe(&[kind.as_str()], started.elapsed().as_secs_f64());
    if finished.is_err() {
        // The transaction is rolled back with the connection: the job is taken again later.
        (worker.log)(&format!("{kind}: finishing the job failed (database)"));
        return Ended::Retried;
    }
    ended
}

/// The error word of a chain write that failed for another reason than the limit.
const CHAIN_WRITE_FAILED: &str = "chain_write_failed";

/// The memory budget for one aggregation: the configured budget, capped by what the system has free
/// now (`MemAvailable`, Linux), so a busy machine is not pushed into swap.
pub fn memory_budget_gb(configured: f64) -> f64 {
    match available_memory_gb() {
        Some(free) => configured.min(free),
        None => configured,
    }
}

fn available_memory_gb() -> Option<f64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kib: f64 = info
        .lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    Some(kib / (1024.0 * 1024.0))
}

/// The aggregation options for `turnout` ballots: group size, groups proven at once and merging, from
/// the memory budget, the cores and the configured largest group. More than one group needs a merge
/// (the chain holds one final proof), so a budget too small to merge is an error.
pub fn plan_options(
    budget_gb: f64,
    turnout: usize,
    cores: usize,
    max_group_depth: usize,
) -> Result<(Plan, Options), &'static str> {
    let (depth, _, can_merge) = options_for_budget(budget_gb, turnout, cores);
    let max_group_depth = depth.min(max_group_depth);
    let plan = Plan::new(turnout, max_group_depth).map_err(|_| "no_ballots")?;
    if plan.groups > 1 && !can_merge {
        return Err("memory_budget");
    }
    let options = Options {
        max_group_depth,
        parallel: parallel_for_budget(budget_gb, &plan, cores),
        merge: plan.groups > 1,
        skip_prechecks: false,
    };
    Ok((plan, options))
}

pub(crate) fn hex_dir(worker: &Worker, id: &ElectionId) -> PathBuf {
    worker.results_dir.join(id.to_hex())
}

/// Replaces `dir` by a folder that `fill` writes under a temporary name first: a crash leaves either
/// the old folder or the new one, never half of one.
pub(crate) fn write_folder(
    dir: &Path,
    fill: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let parent = dir.parent().ok_or("results folder has no parent")?;
    let name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("results folder name")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let tmp = parent.join(format!(".{name}.tmp"));
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp).map_err(|e| e.to_string())?;
    }
    fill(&tmp)?;
    if dir.exists() {
        std::fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, dir).map_err(|e| e.to_string())
}

/// Writes `bytes` to `path` through a temporary file and a rename.
pub(crate) fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

type ElectionRow = (String, Vec<u8>, Option<Vec<u8>>, Option<Vec<u8>>);

/// The `aggregate` job (module docs).
async fn aggregate(
    worker: &Worker,
    conn: &mut PgConnection,
    id: &ElectionId,
) -> Result<(), Failure> {
    let key = id.to_bytes().to_vec();
    let already: Option<i32> = sqlx::query_scalar("SELECT 1 FROM results WHERE election_id = $1")
        .bind(&key)
        .fetch_optional(&mut *conn)
        .await?;
    if already.is_some() {
        return Ok(()); // aggregated before (a repeated job)
    }
    let row: Option<ElectionRow> = sqlx::query_as(
        "SELECT phase, manifest, eligibility_root, voting_root FROM elections WHERE election_id = $1",
    )
    .bind(&key)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((phase, manifest_bytes, Some(eligibility_bytes), Some(voting_root_bytes))) = row
    else {
        return Err(Failure("no_election"));
    };
    if phase != "counting" {
        return Err(Failure("wrong_phase"));
    }
    let manifest = SignedManifest::from_canonical_bytes(&manifest_bytes)
        .map_err(|_| Failure("bad_row"))?
        .manifest;

    // Every counted ballot must be on Arweave (the scheduler queues this job only then).
    let pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ballots WHERE election_id = $1 AND state = 'verified'",
    )
    .bind(&key)
    .fetch_one(&mut *conn)
    .await?;
    if pending > 0 {
        return Err(Failure("not_uploaded"));
    }
    // A BabyBear⁸ election is counted, not aggregated (docs/decisions.md, "Faz 11b").
    if manifest.proof_profile == zkv_core::manifest::ProofProfile::BabyBear8 {
        return crate::recount::recount(
            worker,
            conn,
            crate::recount::Election {
                id,
                manifest: &manifest,
                manifest_bytes: &manifest_bytes,
                eligibility_bytes: &eligibility_bytes,
                voting_root_bytes: &voting_root_bytes,
            },
        )
        .await;
    }
    let eligibility: Signed<EligibilityRoot> =
        from_canonical_bytes(&eligibility_bytes).map_err(|_| Failure("bad_row"))?;
    let voting_root: Signed<VotingRoot> =
        from_canonical_bytes(&voting_root_bytes).map_err(|_| Failure("bad_row"))?;
    let rows: Vec<(Vec<u8>, i32, Option<Vec<u8>>)> = sqlx::query_as(
        "SELECT nullifier, vote, proof FROM ballots WHERE election_id = $1 AND state = 'stored'",
    )
    .bind(&key)
    .fetch_all(&mut *conn)
    .await?;
    let mut ballots = Vec::with_capacity(rows.len());
    for (nullifier, vote, proof) in rows {
        ballots.push(Ballot {
            nullifier: Nullifier(
                zkv_core::Digest::from_bytes(&nullifier).map_err(|_| Failure("bad_row"))?,
            ),
            vote: Vote(u32::try_from(vote).map_err(|_| Failure("bad_row"))?),
            proof: proof.ok_or(Failure("bad_row"))?,
        });
    }
    let turnout = ballots.len();
    if turnout == 0 {
        // Nothing to prove: a result without a proof (docs/decisions.md, "Faz 10", "Sıfır oylu sonuç").
        write_empty_result(worker, conn, id, &manifest_bytes, &voting_root_bytes).await?;
        insert_result(
            conn,
            &key,
            &vec![0; manifest.choice_count() as usize],
            [
                &eligibility.statement.leaf_count,
                &voting_root.statement.leaf_count,
                &0,
            ],
            &zkv_core::Digest::ZERO.to_bytes(),
        )
        .await?;
        let notes = Notes::new(&worker.pool, *id, Step::Count);
        notes.add(event::FINISHED, None);
        notes.finish().await;
        (worker.log)(&format!(
            "aggregate {}: no valid ballot was counted; a result without a proof",
            id.to_hex()
        ));
        return Ok(());
    }
    // Groups never exceed the manifest's group size (verifier-cli checks it) nor this deployment's. An
    // election of the BabyBear⁸ profile is not aggregated: its count is the recount of every ballot proof.
    let Some(group_size) = manifest.group_size() else {
        return Err(Failure("profile_not_aggregated"));
    };
    let manifest_depth = group_size.trailing_zeros() as usize;
    if manifest_depth == 0 {
        return Err(Failure("group_size_unsupported")); // groups have at least 2 slots
    }
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let budget = memory_budget_gb(worker.memory_budget_gb);
    let (plan, options) = plan_options(
        budget,
        turnout,
        cores,
        worker.max_group_depth.min(manifest_depth),
    )
    .map_err(Failure)?;
    (worker.log)(&format!(
        "aggregate {}: {turnout} ballots, {} group(s) of {} slots, {} at once{}, budget {budget:.1} GB",
        id.to_hex(),
        plan.groups,
        plan.slots(),
        options.parallel,
        if options.merge { ", merged" } else { "" },
    ));

    let shape = ElectionShape {
        voting_root: voting_root.statement.root,
        election_id: *id,
        tree_depth: usize::from(manifest.tree_depth),
        choices: manifest.choice_count(),
    };
    // The N_e in ascending order, for nullifiers.bin (the chain sorts them anyway).
    let mut nullifiers: Vec<Nullifier> = ballots.iter().map(|b| b.nullifier).collect();
    nullifiers.sort();
    // The ballot list as published at closing, byte for byte, and every ballot's published item in its order:
    // the administration's full recount before it signs (docs/decisions.md, "Faz 11b").
    ballots.sort_by_key(|b| b.nullifier);
    let entries = ballots
        .iter()
        .map(|b| BallotEntry {
            nullifier: b.nullifier,
            vote: b.vote,
        })
        .collect();
    let list = BallotList::new(*id, entries)
        .map_err(|_| Failure("ballot_list"))?
        .to_bytes();
    if published_list(conn, &key).await?.as_deref()
        != Some(zkv_pq_crypto::hash::sha256(&list).as_slice())
    {
        return Err(Failure("ballot_list"));
    }
    let items: Vec<Vec<u8>> = ballots
        .iter()
        .map(|b| {
            BallotProofItem {
                v: API_VERSION,
                election_id: *id,
                nullifier: b.nullifier,
                vote: b.vote,
                proof: ProofBytes(b.proof.clone()),
            }
            .to_bytes()
        })
        .collect();
    let started = Instant::now();
    let size = group_size_label(plan.slots());
    // For the panel every group and every merge is one part: `g` groups take `g - 1` merges.
    let groups = u32::try_from(plan.groups).map_err(|_| Failure("bad_count"))?;
    let parts = 2 * groups - 1;
    let notes = Notes::new(&worker.pool, *id, Step::Count);
    notes.add(event::STARTED, Some((0, parts)));
    let noter = notes.noter();
    let agg = tokio::task::spawn_blocking(move || {
        let done = AtomicU32::new(0);
        let part = |event| noter.part(event, done.fetch_add(1, Ordering::SeqCst) + 1, parts);
        // Each group's proving time comes with its event; merges run from the first merge event to the end.
        let first_merge = std::sync::OnceLock::new();
        let agg = aggregate_election(&ballots, &shape, &options, &|event| match event {
            Event::GroupDone { ms, .. } => {
                AGGREGATION_GROUP.observe(&[size], ms / 1000.0);
                part(event::GROUP);
            }
            Event::Merge { .. } => {
                // The event comes before its merge: from the second one on, the merge before it is done.
                if first_merge.set(Instant::now()).is_err() {
                    part(event::MERGING);
                }
            }
            Event::Stage(stage) => {
                let word = match stage {
                    Stage::Checking => event::CHECKING,
                    Stage::Preparing => event::PREPARING,
                    Stage::Proving => event::PROVING,
                    Stage::Merging => event::MERGING,
                };
                noter.add(word, Some((done.load(Ordering::SeqCst), parts)));
            }
        });
        if let Some(t) = first_merge.get() {
            AGGREGATION_MERGE.observe(&[size], t.elapsed().as_secs_f64());
        }
        agg
    })
    .await
    .map_err(|_| Failure("aggregation_panicked"))?
    .map_err(|_| Failure("aggregation_failed"))?;
    AGGREGATION.observe(&[size], started.elapsed().as_secs_f64());
    if let Some((_, peak)) = zkv_metrics::memory() {
        AGGREGATION_PEAK_RSS.set(&[size], peak);
    }

    let dir = hex_dir(worker, id);
    write_folder(&dir, |tmp| {
        save_result(tmp, &manifest_bytes, &voting_root_bytes, &agg)?;
        save_ballots(tmp, &list, &items)?;
        let record: Vec<u8> = nullifiers.iter().flat_map(|n| n.0.to_bytes()).collect();
        std::fs::write(tmp.join(NULLIFIERS), record).map_err(|e| e.to_string())
    })
    .map_err(|e| {
        (worker.log)(&format!("result folder: {e}"));
        Failure("result_folder")
    })?;

    insert_result(
        conn,
        &key,
        &agg.statement.tally(),
        [
            &eligibility.statement.leaf_count,
            &voting_root.statement.leaf_count,
            &u32::try_from(turnout).map_err(|_| Failure("bad_count"))?,
        ],
        &agg.statement.receipt_commitment().to_bytes(),
    )
    .await?;
    sqlx::query("UPDATE ballots SET state = 'grouped' WHERE election_id = $1 AND state = 'stored'")
        .bind(&key)
        .execute(&mut *conn)
        .await?;
    notes.add(event::FINISHED, Some((parts, parts)));
    notes.finish().await;
    (worker.log)(&format!(
        "aggregate {}: done in {:.1} s, folder {}",
        id.to_hex(),
        started.elapsed().as_secs_f64(),
        dir.display()
    ));
    Ok(())
}

/// Stores the unsigned result. `counts`: eligible voters, commitments, valid ballots. `receipt_commitment`:
/// its canonical bytes (32, or 60 in a BabyBear⁸ election).
pub(crate) async fn insert_result(
    conn: &mut PgConnection,
    election: &[u8],
    tally: &[u32],
    counts: [&u32; 3],
    receipt_commitment: &[u8],
) -> Result<(), Failure> {
    let int = |n: &u32| i32::try_from(*n).map_err(|_| Failure("bad_count"));
    let tally: Vec<i32> = tally.iter().map(int).collect::<Result<_, _>>()?;
    let [eligible, commitments, valid] = counts;
    sqlx::query(
        "INSERT INTO results (election_id, tally, eligible, commitments, valid_ballots, \
                              receipt_commitment) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(election)
    .bind(&tally)
    .bind(int(eligible)?)
    .bind(int(commitments)?)
    .bind(int(valid)?)
    .bind(receipt_commitment)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// SHA-256 of the ballot list published at closing (its Arweave item), if there is one.
pub(crate) async fn published_list(
    conn: &mut PgConnection,
    election: &[u8],
) -> Result<Option<Vec<u8>>, Failure> {
    Ok(sqlx::query_scalar(
        "SELECT sha256 FROM arweave_items WHERE election_id = $1 AND kind = 'ballot-list'",
    )
    .bind(election)
    .fetch_optional(&mut *conn)
    .await?)
}

/// The result folder of an election without a counted ballot: the signed manifest and voting root, and
/// the empty ballot list. Refused unless every ballot of the election was rejected and the list published
/// at closing is the empty one, byte for byte.
async fn write_empty_result(
    worker: &Worker,
    conn: &mut PgConnection,
    id: &ElectionId,
    manifest: &[u8],
    voting_root: &[u8],
) -> Result<(), Failure> {
    let key = id.to_bytes().to_vec();
    let left: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ballots WHERE election_id = $1 AND state <> 'rejected')",
    )
    .bind(&key)
    .fetch_one(&mut *conn)
    .await?;
    if left {
        return Err(Failure("ballots_left"));
    }
    let list = BallotList::new(*id, Vec::new())
        .map_err(|_| Failure("ballot_list"))?
        .to_bytes();
    if published_list(conn, &key).await?.as_deref()
        != Some(zkv_pq_crypto::hash::sha256(&list).as_slice())
    {
        return Err(Failure("ballot_list"));
    }
    write_folder(&hex_dir(worker, id), |tmp| {
        save_empty(tmp, manifest, voting_root, &list)
    })
    .map_err(|e| {
        (worker.log)(&format!("result folder: {e}"));
        Failure("result_folder")
    })
}

/// The `chain_write` job (module docs).
async fn chain_write(
    worker: &Worker,
    conn: &mut PgConnection,
    id: &ElectionId,
) -> Result<(), Failure> {
    let key = id.to_bytes().to_vec();
    let row: Option<(Option<Vec<u8>>, bool)> =
        sqlx::query_as("SELECT signed_result, chain_done FROM results WHERE election_id = $1")
            .bind(&key)
            .fetch_optional(&mut *conn)
            .await?;
    let Some((signed, done)) = row else {
        return Err(Failure("not_aggregated"));
    };
    if done {
        return Ok(()); // written before (a repeated job)
    }
    let signed = signed.ok_or(Failure("not_signed"))?;
    // What this write may spend. Mainnet: the owner's own command, never this loop.
    let policy = match worker.eth_profile {
        EthProfile::Anvil => Policy::unlimited(EthProfile::Anvil),
        EthProfile::Sepolia => {
            let first = if worker.sepolia_approved {
                worker.settings.sepolia_budget_wei
            } else {
                0
            };
            let limit = spending::limit_or(&worker.pool, &key, first).await?;
            Policy::sepolia_with_limit(&worker.settings, limit.remaining_wei()).map_err(|e| {
                (worker.log)(&format!("chain_write {}: {e}", id.to_hex()));
                Failure("network_not_allowed")
            })?
        }
        EthProfile::Mainnet | EthProfile::AnvilFork => {
            return Err(Failure("network_not_allowed"));
        }
    };
    let dir = hex_dir(worker, id);
    if !dir.is_dir() {
        return Err(Failure("no_result_folder"));
    }
    write_file(&dir.join(SIGNED_RESULT), &signed).map_err(|e| {
        (worker.log)(&format!("result.bin: {e}"));
        Failure("result_folder")
    })?;

    // The code of `aggregator chain write --network <profile> <folder>`: the same checks, the same read-back.
    let notes = Notes::new(&worker.pool, *id, Step::Ethereum);
    let mut out = Vec::new();
    // Its transactions go into chain_transactions at once, through the pool: committed even when this
    // job's own transaction is rolled back, since they were paid for.
    let written = chain_cmd::write(
        &policy,
        &dir,
        &worker.settings,
        &worker.paths,
        Some(&worker.pool),
        Some(notes.noter()),
        &mut NoTerminal,
        &mut out,
    )
    .await;
    for line in String::from_utf8_lossy(&out).lines() {
        (worker.log)(&format!("chain_write {}: {line}", id.to_hex()));
    }
    if let Err(e) = written {
        (worker.log)(&format!("chain_write {}: {e}", id.to_hex()));
        let Some(needed) = e.over_limit else {
            return Err(Failure(CHAIN_WRITE_FAILED));
        };
        // Through the pool, like the transactions: this job's own transaction is rolled back.
        spending::wait_at_limit(&worker.pool, &key, needed).await?;
        notes.add(event::AT_LIMIT, None);
        notes.finish().await;
        (worker.log)(&format!(
            "chain_write {}: waiting at the spending limit; allow more in the panel or with aggregator allow-more",
            id.to_hex()
        ));
        return Err(Failure(AT_LIMIT));
    }

    // The packet the chain now holds is the aggregate-proof item on Arweave. The proofs below it go there
    // too, for whoever checks it: too large for the chain (docs/decisions.md, "Faz 11"). A BabyBear⁸
    // election's packet is the signed result alone: no proof below it.
    let folder = chain_cmd::load_folder(&dir).map_err(|_| Failure("result_folder"))?;
    let groups = if folder.manifest.proof_profile == zkv_core::manifest::ProofProfile::BabyBear8 {
        0
    } else {
        ChainPacket::from_bytes(&folder.packet)
            .map_err(|_| Failure("result_folder"))?
            .groups as usize
    };
    if groups > 1 {
        for place in layers(groups) {
            // One proof at a time: an election's layers together can be large.
            let item = layer_item(&dir, id, place).map_err(|e| {
                (worker.log)(&format!("layer proof {}-{}: {e}", place.0, place.1));
                Failure("result_folder")
            })?;
            let part = Part::Layer(item.layer);
            zkv_db::arweave::publish(conn, id, Kind::LayerProof, part, &item.to_bytes()).await?;
        }
    }
    zkv_db::arweave::publish(conn, id, Kind::AggregateProof, Part::Only, &folder.packet).await?;
    sqlx::query("UPDATE results SET chain_done = true WHERE election_id = $1")
        .bind(&key)
        .execute(&mut *conn)
        .await?;
    notes.add(event::FINISHED, None);
    notes.finish().await;
    Ok(())
}

/// The published form of the folder's proof at `place`.
pub fn layer_item(dir: &Path, id: &ElectionId, place: Place) -> Result<LayerProofItem, String> {
    let (proof, statement) = load_proof(&place_path(dir, place))?;
    let (level, index) = place;
    Ok(LayerProofItem {
        v: API_VERSION,
        election_id: *id,
        layer: LayerId {
            level: u8::try_from(level).map_err(|_| "level")?,
            index: u32::try_from(index).map_err(|_| "index")?,
        },
        statement: statement.to_u32s(),
        proof: ProofBytes(serialize_agg(&proof)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The committed, public layers (`.env.ci`, `.env.e2e`) give the loop usable settings; `make e2e`
    /// starts `aggregator run` with the second. (A key the loader does not take as a path would stop
    /// the service at start, which no other test reaches.)
    #[test]
    fn the_loop_reads_its_settings_from_the_committed_layers() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for layer in [zkv_config::Layer::Ci, zkv_config::Layer::E2e] {
            let config = zkv_config::load_layer(&root, layer).unwrap();
            let s = LoopSettings::from_config(&config).unwrap_or_else(|e| panic!("{layer:?}: {e}"));
            assert_eq!(s.eth_profile, EthProfile::Anvil);
            assert!(s.results_dir.is_absolute(), "{layer:?}");
            assert!(s.memory_budget_gb >= 1.0 && (1..=5).contains(&s.max_group_depth));
        }
    }

    #[test]
    fn options_merge_whenever_there_are_several_groups() {
        // 8 ballots fit one group: no merge.
        let (plan, o) = plan_options(12.0, 8, 8, 5).unwrap();
        assert_eq!((plan.groups, o.merge), (1, false));
        // 1,024 ballots in groups of 32: merged, several at once.
        let (plan, o) = plan_options(12.0, 1024, 8, 5).unwrap();
        assert_eq!((plan.groups, plan.slots(), o.merge), (32, 32, true));
        assert!(o.parallel >= 1);
        // The configured group size caps the plan.
        let (plan, _) = plan_options(64.0, 1024, 8, 3).unwrap();
        assert_eq!(plan.slots(), 8);
        // No ballots, or no memory to merge several groups: errors with fixed words.
        assert_eq!(plan_options(12.0, 0, 8, 5).unwrap_err(), "no_ballots");
        assert_eq!(plan_options(2.0, 1024, 8, 5).unwrap_err(), "memory_budget");
    }

    #[test]
    fn the_folder_is_replaced_whole() {
        let root = std::env::temp_dir().join(format!("zkv-agg-folder-{}", std::process::id()));
        let dir = root.join("e");
        write_folder(&dir, |t| {
            std::fs::create_dir_all(t).unwrap();
            std::fs::write(t.join("a"), b"1").map_err(|e| e.to_string())
        })
        .unwrap();
        // A failing second write leaves the first folder as it was.
        assert!(write_folder(&dir, |_| Err("boom".into())).is_err());
        assert_eq!(std::fs::read(dir.join("a")).unwrap(), b"1");
        write_folder(&dir, |t| {
            std::fs::create_dir_all(t).unwrap();
            std::fs::write(t.join("b"), b"2").map_err(|e| e.to_string())
        })
        .unwrap();
        assert!(!dir.join("a").exists() && dir.join("b").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn payload_is_the_election_id_in_hex() {
        let id = ElectionId::from_bytes(&[1; 28]).unwrap();
        let p = ElectionJob {
            election_id: id.to_hex(),
        };
        assert_eq!(
            serde_json::to_value(&p).unwrap(),
            serde_json::json!({"election_id": "01".repeat(28)})
        );
    }
}
