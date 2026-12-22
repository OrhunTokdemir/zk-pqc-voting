// SPDX-License-Identifier: MIT OR Apache-2.0

//! The worker's metrics (docs/METRICS.md, "Canlı metrikler"):
//!
//! - decisions by result, counted only after the job's transaction committed (a rolled-back job is
//!   decided again later and must not be counted twice);
//! - the time of a proof verification alone (on its blocking thread, by proof profile), and of a whole
//!   job (verification, row reads and writes, locks, commit), so a slow decision can be traced to the
//!   proof or to the rest;
//! - the same job split into [`Phase`]s by a [`Stopwatch`] that charges every moment to exactly one of them:
//!   the phases of a job, without `take`, add up to its `job_duration_seconds`;
//! - the queue, sampled every [`SAMPLE_EVERY`] from the `jobs` table: jobs waiting or running per kind,
//!   failed jobs, and how long the oldest one has been there.
//!
//! The age of the oldest job is measured without storing any time in the database (the `jobs` table has
//! none, on purpose: no per-ballot time is recorded). Job ids only grow, so each sample keeps, in memory,
//! a checkpoint (largest id of the kind, time of the sample): a job existed at the first checkpoint whose
//! largest id reaches its own. The age of the oldest job is the time since that checkpoint: exact to one
//! sample period, and never older than the worker's start.

use std::collections::{HashMap, VecDeque};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use sqlx::PgPool;
use zkv_db::JobKind;
use zkv_metrics::{Counter, Gauge, Histogram, SECONDS};

/// How often the queue is sampled.
pub const SAMPLE_EVERY: Duration = Duration::from_secs(5);

pub(crate) static COMMITMENTS_DECIDED: LazyLock<Counter> = LazyLock::new(|| {
    zkv_metrics::counter(
        "commitments_decided_total",
        "Commitments decided, by result: accepted or the reason of the refusal.",
        &["result"],
    )
});

pub(crate) static BALLOTS_DECIDED: LazyLock<Counter> = LazyLock::new(|| {
    zkv_metrics::counter(
        "ballots_decided_total",
        "Ballots decided, by result: verified (counted) or the reason of the refusal.",
        &["result"],
    )
});

pub(crate) static COMMITMENT_VERIFY: LazyLock<Histogram> = LazyLock::new(|| {
    zkv_metrics::histogram(
        "commitment_verify_seconds",
        "Time to check one commitment (permit signature and permit proof), by proof profile, in seconds.",
        &["profile"],
        SECONDS,
    )
});

pub(crate) static BALLOT_VERIFY: LazyLock<Histogram> = LazyLock::new(|| {
    zkv_metrics::histogram(
        "ballot_verify_seconds",
        "Time to verify one ballot proof, by proof profile, in seconds.",
        &["profile"],
        SECONDS,
    )
});

static JOB_DURATION: LazyLock<Histogram> = LazyLock::new(|| {
    zkv_metrics::histogram(
        "job_duration_seconds",
        "Time from taking a job to finishing it (work, database, locks, commit), by job kind, in seconds.",
        &["job"],
        SECONDS,
    )
});

static JOB_PHASE: LazyLock<Histogram> = LazyLock::new(|| {
    zkv_metrics::histogram(
        "job_phase_seconds",
        "Time a job spent in one phase (take, read, verify, sign, decide, commit), by job kind, in seconds.",
        &["job", "phase"],
        SECONDS,
    )
});

pub(crate) static JOB_RETRIES: LazyLock<Counter> = LazyLock::new(|| {
    zkv_metrics::counter(
        "job_retries_total",
        "Jobs put back into the queue after a failed attempt, by job kind.",
        &["job"],
    )
});

static QUEUE_DEPTH: LazyLock<Gauge> = LazyLock::new(|| {
    zkv_metrics::gauge(
        "queue_depth",
        "Jobs waiting or running, by job kind (sampled).",
        &["job"],
    )
});

static JOBS_FAILED: LazyLock<Gauge> = LazyLock::new(|| {
    zkv_metrics::gauge(
        "jobs_failed",
        "Jobs that failed every allowed attempt and wait for the admin panel, by job kind (sampled).",
        &["job"],
    )
});

static PENDING_AGE: LazyLock<Gauge> = LazyLock::new(|| {
    zkv_metrics::gauge(
        "pending_age_seconds",
        "How long the oldest waiting or running job of a kind has been in the queue, in seconds (sampled; \
         measured from when this worker first saw it).",
        &["job"],
    )
});

/// What a job's time is spent on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    /// Taking the job from the queue: a pooled connection, `BEGIN`, the row lock, the savepoint. Before the
    /// job starts, so not part of `job_duration_seconds`; the idle wait for a job is in neither.
    Take,
    /// Reading the row (the proof included) and decoding what stands beside the proof.
    Read,
    /// The proof check, with the wait for a thread to run on (`*_verify_seconds` is the check alone).
    Verify,
    /// Signing the receipt.
    Sign,
    /// The lock on the N_e or C_e, the queries of the rule and the decision's update.
    Decide,
    /// Removing the job from the queue and the commit: the decision is on disk after it.
    Commit,
}

impl Phase {
    pub(crate) const ALL: [Self; 6] = [
        Self::Take,
        Self::Read,
        Self::Verify,
        Self::Sign,
        Self::Decide,
        Self::Commit,
    ];

    /// The metric label.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Take => "take",
            Self::Read => "read",
            Self::Verify => "verify",
            Self::Sign => "sign",
            Self::Decide => "decide",
            Self::Commit => "commit",
        }
    }
}

/// Splits a job's time into [`Phase`]s: each [`Stopwatch::lap`] charges the time since the previous one to a
/// phase, so nothing falls between two phases and nothing is counted twice.
pub(crate) struct Stopwatch {
    since: Instant,
    /// Per phase, in the order of [`Phase::ALL`]; `None` for a phase this job did not go through.
    spent: [Option<Duration>; Phase::ALL.len()],
}

impl Stopwatch {
    /// Starts now, for a job that took `take` to get from the queue.
    pub(crate) fn start(take: Duration) -> Self {
        let mut watch = Self {
            since: Instant::now(),
            spent: [None; Phase::ALL.len()],
        };
        watch.charge(Phase::Take, take);
        watch
    }

    fn charge(&mut self, phase: Phase, time: Duration) {
        let spent = &mut self.spent[phase as usize];
        *spent = Some(spent.unwrap_or_default() + time);
    }

    /// Everything since the last lap (or the start) was `phase`.
    pub(crate) fn lap(&mut self, phase: Phase) {
        let now = Instant::now();
        self.charge(phase, now.duration_since(self.since));
        self.since = now;
    }

    /// The job's own time so far: every phase but [`Phase::Take`].
    fn job_time(&self) -> Duration {
        self.spent.iter().skip(1).flatten().sum()
    }

    /// Observes the finished job: its phases and their sum, the job's duration.
    pub(crate) fn observe(&self, job: &'static str) {
        for phase in Phase::ALL {
            if let Some(time) = self.spent[phase as usize] {
                JOB_PHASE.observe(&[job, phase.as_str()], time.as_secs_f64());
            }
        }
        JOB_DURATION.observe(&[job], self.job_time().as_secs_f64());
    }
}

/// A decision of one job, recorded once the job committed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    Commitment(&'static str),
    Ballot(&'static str),
}

/// Counts the decisions of a committed job.
pub(crate) fn record(decisions: &[Decision]) {
    for d in decisions {
        match d {
            Decision::Commitment(result) => COMMITMENTS_DECIDED.inc(&[result]),
            Decision::Ballot(result) => BALLOTS_DECIDED.inc(&[result]),
        }
    }
}

/// The label of a proof profile.
pub(crate) fn profile_label(wide: bool) -> &'static str {
    if wide { "babybear8" } else { "babybear4" }
}

/// Registers the families (so the label-less ones show their zero) and starts the queue sampler. Only
/// this worker samples the queue, for every job kind, so the gauges exist once in Prometheus.
pub fn register(pool: PgPool) {
    LazyLock::force(&COMMITMENTS_DECIDED);
    LazyLock::force(&BALLOTS_DECIDED);
    LazyLock::force(&COMMITMENT_VERIFY);
    LazyLock::force(&BALLOT_VERIFY);
    LazyLock::force(&JOB_DURATION);
    LazyLock::force(&JOB_PHASE);
    LazyLock::force(&JOB_RETRIES);
    tokio::spawn(async move {
        let mut checkpoints = Checkpoints::new();
        loop {
            // A failed sample leaves the gauges at their last value; the next one tries again.
            let _ = sample(&pool, &mut checkpoints).await;
            tokio::time::sleep(SAMPLE_EVERY).await;
        }
    });
}

/// Per job kind: (largest id seen, time of that sample), oldest first.
type Checkpoints = HashMap<&'static str, VecDeque<(i64, Instant)>>;

/// (kind, waiting or running, failed, smallest waiting id, largest waiting id).
type QueueRow = (String, i64, i64, Option<i64>, Option<i64>);

/// The age of the job `min_id`, given the checkpoints of its kind: the time since the first checkpoint
/// whose largest id reaches it. Older checkpoints (every job then is gone) are dropped.
fn oldest_age(points: &mut VecDeque<(i64, Instant)>, min_id: i64, now: Instant) -> f64 {
    while points.len() > 1 && points.front().is_some_and(|p| p.0 < min_id) {
        points.pop_front();
    }
    // The front now reached min_id (the last checkpoint, just added, always does).
    match points.iter().find(|p| p.0 >= min_id) {
        Some((_, at)) => now.duration_since(*at).as_secs_f64(),
        None => 0.0,
    }
}

/// One queue sample (module docs).
async fn sample(pool: &PgPool, checkpoints: &mut Checkpoints) -> Result<(), sqlx::Error> {
    let rows: Vec<QueueRow> = sqlx::query_as(
        "SELECT kind, count(*) FILTER (WHERE NOT failed), count(*) FILTER (WHERE failed), \
                min(id) FILTER (WHERE NOT failed), max(id) FILTER (WHERE NOT failed) \
         FROM jobs GROUP BY kind",
    )
    .fetch_all(pool)
    .await?;
    let now = Instant::now();
    for kind in JobKind::ALL {
        let name = kind.as_str();
        let row = rows.iter().find(|r| r.0 == name);
        let (waiting, failed, min_id, max_id) =
            row.map_or((0, 0, None, None), |r| (r.1, r.2, r.3, r.4));
        QUEUE_DEPTH.set(&[name], waiting as f64);
        JOBS_FAILED.set(&[name], failed as f64);
        let points = checkpoints.entry(name).or_default();
        let age = match (min_id, max_id) {
            (Some(min_id), Some(max_id)) => {
                points.push_back((max_id, now));
                oldest_age(points, min_id, now)
            }
            _ => {
                points.clear();
                0.0
            }
        };
        PENDING_AGE.set(&[name], age);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_moment_of_a_job_belongs_to_one_phase() {
        let ms = Duration::from_millis;
        // The labels follow the order the times are kept in.
        for (i, phase) in Phase::ALL.into_iter().enumerate() {
            assert_eq!(phase as usize, i, "{}", phase.as_str());
        }
        let started = Instant::now();
        let mut watch = Stopwatch::start(ms(40));
        std::thread::sleep(ms(5));
        watch.lap(Phase::Read);
        std::thread::sleep(ms(5));
        watch.lap(Phase::Decide);
        // Two laps of one phase add up.
        std::thread::sleep(ms(5));
        watch.lap(Phase::Decide);
        let elapsed = started.elapsed();
        assert_eq!(watch.spent[Phase::Take as usize], Some(ms(40)));
        assert!(watch.spent[Phase::Read as usize].unwrap() >= ms(5));
        assert!(watch.spent[Phase::Decide as usize].unwrap() >= ms(10));
        // A phase the job did not go through is not observed as zero.
        assert_eq!(watch.spent[Phase::Sign as usize], None);
        // The job's time is the time that passed since the start, without the taking.
        assert!(watch.job_time() >= ms(15) && watch.job_time() <= elapsed);
    }

    #[test]
    fn the_age_is_counted_from_the_first_sample_that_saw_the_job() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut points = VecDeque::new();
        // t=0: jobs 1..=10; t=5: jobs up to 20; t=10: jobs up to 30.
        points.push_back((10, at(0)));
        assert_eq!(oldest_age(&mut points, 1, at(0)), 0.0);
        points.push_back((20, at(5)));
        assert_eq!(oldest_age(&mut points, 1, at(5)), 5.0);
        points.push_back((30, at(10)));
        // Jobs 1..=12 are done; the oldest (13) was first seen at t=5.
        assert_eq!(oldest_age(&mut points, 13, at(10)), 5.0);
        assert_eq!(
            points.front().unwrap().0,
            20,
            "the t=0 checkpoint is dropped"
        );
        // Everything up to 25 done: job 26 was first seen at t=10.
        assert_eq!(oldest_age(&mut points, 26, at(12)), 2.0);
    }
}
