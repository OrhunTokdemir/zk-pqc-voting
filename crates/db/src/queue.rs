// SPDX-License-Identifier: MIT OR Apache-2.0

//! Job queue in the voting database's `jobs` table.
//!
//! Work that must survive a crash and may run on several workers goes through here: verifying
//! commitments and ballots, uploading to Arweave, aggregating an election, writing to the chain.
//!
//! # Protocol
//!
//! The queue is plain SQL, so arweave-writer (Node, `services/arweave-writer/src/queue.mjs`) follows the
//! same steps:
//!
//! 1. **Enqueue**: `INSERT INTO jobs (kind, payload)`, normally inside the transaction that creates the
//!    work (e.g. together with the pending ballot), so a job exists exactly when its row does.
//!    A trigger sends `NOTIFY zkv_jobs_<schema>` with the kind; it is delivered on commit.
//! 2. **Take**: `BEGIN`, then
//!    `SELECT ... FROM jobs WHERE NOT failed AND kind = ANY(...) ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED`,
//!    then `SAVEPOINT job_work`. The row lock is held until the transaction ends, and `SKIP LOCKED` makes
//!    other workers pass over locked rows instead of waiting: **two workers never get the same job.**
//! 3. **Work**: the job's own database writes go through the same transaction ([`Job::conn`]).
//! 4. **Complete**: `DELETE` the job and `COMMIT`. The deletion and the work's writes become visible
//!    together, or not at all.
//! 5. **Retry** (a handled failure): `ROLLBACK TO SAVEPOINT job_work` (undoing the work's writes), increase
//!    `attempts`, store the error kind, and `COMMIT`. After [`MAX_ATTEMPTS`] failures the job is marked
//!    `failed`: it stays in the table for the admin panel and is not taken again.
//!
//! # Crashes
//!
//! If a worker dies (crash, kill, lost connection), PostgreSQL rolls its transaction back: the row lock
//! is released and the job is available again, unchanged. **A job is never lost.** Because nothing is
//! committed when a job is taken, such a crash is not counted in `attempts`: a job that crashes its worker
//! every time would be retried forever. The alternative, a lease ("locked until <time>"), would need a
//! timestamp in a table whose rows follow voter activity, which the privacy rules forbid.
//!
//! # Waiting
//!
//! An idle worker waits on a [`Waiter`]: it wakes on the queue's NOTIFY, and also every poll interval in
//! case a notification was missed (e.g. while the listening connection was being re-established).
//!
//! # Holding a connection
//!
//! A running job holds a pooled connection (and an open transaction) for as long as it runs; size the pool
//! for the number of jobs a process runs at once, plus one for the [`Waiter`].

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde::de::DeserializeOwned;
use sqlx::postgres::{PgConnection, PgListener};
use sqlx::types::Json;
use sqlx::{PgExecutor, PgPool, Postgres, Transaction};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::{Error, Result};

/// Row id of a job; also its place in the queue (older jobs are taken first).
pub type JobId = i64;

/// Failed attempts after which a job is marked `failed` and no longer taken.
pub const MAX_ATTEMPTS: i32 = 5;

/// How long an idle [`Waiter`] sleeps at most before looking for work again.
pub const DEFAULT_POLL: Duration = Duration::from_secs(5);

/// The kinds of job (docs/decisions.md). The names are the values stored in `jobs.kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JobKind {
    /// Check a commitment: e-Devlet's permit signature, the eligibility proof, the root, repeats.
    VerifyCommitment,
    /// Check a ballot proof and apply the sequential decision rule.
    VerifyBallot,
    /// Upload one `arweave_items` row to Arweave (taken by arweave-writer).
    ArweaveUpload,
    /// Aggregate a closed election: every group proof and the merge tree, in one job (taken by the
    /// aggregator once every counted ballot is on Arweave).
    Aggregate,
    /// Write the signed result to Ethereum (taken by the aggregator).
    ChainWrite,
}

impl JobKind {
    pub const ALL: [Self; 5] = [
        Self::VerifyCommitment,
        Self::VerifyBallot,
        Self::ArweaveUpload,
        Self::Aggregate,
        Self::ChainWrite,
    ];

    /// The name stored in the database (snake_case).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::VerifyCommitment => "verify_commitment",
            Self::VerifyBallot => "verify_ballot",
            Self::ArweaveUpload => "arweave_upload",
            Self::Aggregate => "aggregate",
            Self::ChainWrite => "chain_write",
        }
    }

    /// The kind with this database name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == name)
    }
}

impl fmt::Display for JobKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Adds a job and returns its id.
///
/// `executor` is normally the caller's open transaction, so the job is committed (and announced) together
/// with the rows it refers to. `payload` should only reference rows (e.g. `{"seq": 42}`), never carry
/// request data.
pub async fn enqueue<'e, E>(executor: E, kind: JobKind, payload: &impl Serialize) -> Result<JobId>
where
    E: PgExecutor<'e>,
{
    let payload = serde_json::to_value(payload)?;
    let id = sqlx::query_scalar("INSERT INTO jobs (kind, payload) VALUES ($1, $2) RETURNING id")
        .bind(kind.as_str())
        .bind(Json(payload))
        .fetch_one(executor)
        .await?;
    Ok(id)
}

/// Takes the oldest ready job of one of `kinds`, or returns `None` if there is none right now.
///
/// The returned [`Job`] holds a transaction (and so a pooled connection) and the job row's lock until it
/// is completed, retried or dropped. Dropping it without either rolls back: the job becomes available
/// again with its attempt count unchanged, exactly as after a crash.
pub async fn take(pool: &PgPool, kinds: &[JobKind]) -> Result<Option<Job>> {
    let started = Instant::now();
    let names: Vec<&'static str> = kinds.iter().map(|k| k.as_str()).collect();
    let mut tx = pool.begin().await?;

    // FOR UPDATE locks the row for this transaction; SKIP LOCKED skips rows other workers hold, so
    // concurrent workers spread over different jobs instead of queueing behind one.
    let row: Option<(JobId, String, Json<serde_json::Value>, i32)> = sqlx::query_as(
        "SELECT id, kind, payload, attempts FROM jobs \
         WHERE NOT failed AND kind = ANY($1) \
         ORDER BY id LIMIT 1 \
         FOR UPDATE SKIP LOCKED",
    )
    .bind(&names[..])
    .fetch_optional(&mut *tx)
    .await?;

    let Some((id, kind, Json(payload), attempts)) = row else {
        tx.rollback().await?;
        return Ok(None);
    };
    let kind = JobKind::from_name(&kind).ok_or(Error::Invalid("unknown kind in the jobs table"))?;

    // Everything the job writes from here on can be undone on its own by `retry`, while the row lock
    // (taken above, before the savepoint) is kept.
    sqlx::query("SAVEPOINT job_work").execute(&mut *tx).await?;

    Ok(Some(Job {
        id,
        kind,
        payload,
        attempts,
        take_time: started.elapsed(),
        tx,
    }))
}

/// A job that failed [`MAX_ATTEMPTS`] times, for the admin panel. Its payload stays in the database: a
/// ballot's row number tells the order of voting.
#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct FailedJob {
    pub id: JobId,
    pub kind: String,
    /// The election the job belongs to, if its row still exists.
    pub election_id: Option<Vec<u8>>,
    pub attempts: i32,
    pub last_error: Option<String>,
}

/// `SELECT` of [`FailedJob`] from the failed rows of `jobs`, continued by the caller. The election is found
/// through the row the payload names.
macro_rules! select_failed {
    ($rest:literal) => {
        concat!(
            "SELECT j.id, j.kind, j.attempts, j.last_error, \
             CASE j.kind \
               WHEN 'verify_commitment' THEN \
                 (SELECT c.election_id FROM commitments c WHERE c.id = (j.payload->>'id')::bigint) \
               WHEN 'verify_ballot' THEN \
                 (SELECT b.election_id FROM ballots b WHERE b.seq = (j.payload->>'seq')::bigint) \
               WHEN 'arweave_upload' THEN \
                 (SELECT a.election_id FROM arweave_items a WHERE a.id = (j.payload->>'item')::bigint) \
               ELSE decode(j.payload->>'election_id', 'hex') END AS election_id \
             FROM jobs j WHERE j.failed ",
            $rest
        )
    };
}

/// The `limit` oldest failed jobs.
pub async fn failed_jobs<'e>(executor: impl PgExecutor<'e>, limit: i64) -> Result<Vec<FailedJob>> {
    Ok(sqlx::query_as(select_failed!("ORDER BY j.id LIMIT $1"))
        .bind(limit)
        .fetch_all(executor)
        .await?)
}

/// Puts a failed job back into the queue with its attempts counted from 0 again, and wakes the workers.
/// Returns the job as it was; `None` if there is no failed job with this id.
pub async fn requeue(conn: &mut PgConnection, id: JobId) -> Result<Option<FailedJob>> {
    let job: Option<FailedJob> = sqlx::query_as(select_failed!("AND j.id = $1 FOR UPDATE OF j"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?;
    if job.is_some() {
        // The update of `attempts` fires `jobs_notify_retry`.
        sqlx::query(
            "UPDATE jobs SET failed = false, attempts = 0, last_error = NULL WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *conn)
        .await?;
    }
    Ok(job)
}

/// Waits for the next job of one of `kinds`: takes one if there is one, otherwise sleeps on `waiter`
/// and tries again.
///
/// Create the [`Waiter`] before the first call (not inside a loop around this), so a job enqueued
/// between a failed `take` and the start of waiting still wakes the worker.
pub async fn next_job(pool: &PgPool, waiter: &Waiter, kinds: &[JobKind]) -> Result<Job> {
    loop {
        if let Some(job) = take(pool, kinds).await? {
            return Ok(job);
        }
        waiter.wait().await;
    }
}

/// A taken job. See the module documentation for its life cycle.
pub struct Job {
    id: JobId,
    kind: JobKind,
    payload: serde_json::Value,
    attempts: i32,
    /// How long the successful [`take`] took.
    take_time: Duration,
    /// Open transaction holding the job row's lock, with the `job_work` savepoint set.
    tx: Transaction<'static, Postgres>,
}

impl fmt::Debug for Job {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Job")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("attempts", &self.attempts)
            .finish_non_exhaustive()
    }
}

/// What [`Job::retry`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retry {
    /// The job is back in the queue; `attempts` failed attempts so far.
    Later { attempts: i32 },
    /// That was the last allowed attempt: the job is marked `failed` and will not be taken again.
    Failed,
}

impl Job {
    pub fn id(&self) -> JobId {
        self.id
    }

    pub fn kind(&self) -> JobKind {
        self.kind
    }

    /// Failed attempts before this one.
    pub fn attempts(&self) -> i32 {
        self.attempts
    }

    /// How long taking this job took: a pooled connection, `BEGIN`, the row lock and the savepoint. The time
    /// the worker slept before it, with nothing to do, is not part of it. For metrics.
    pub fn take_time(&self) -> Duration {
        self.take_time
    }

    /// The payload, decoded as `T`.
    pub fn payload<T: DeserializeOwned>(&self) -> Result<T> {
        Ok(T::deserialize(&self.payload)?)
    }

    /// The connection of the job's transaction. Writes made through it are committed by
    /// [`Job::complete`] and undone by [`Job::retry`] (or by a crash).
    ///
    /// If a statement sent here fails, PostgreSQL marks the whole transaction as aborted: call
    /// [`Job::retry`] then (it rolls back to the savepoint, which clears that state), not
    /// [`Job::complete`], which would fail and leave the attempt uncounted.
    pub fn conn(&mut self) -> &mut PgConnection {
        &mut self.tx
    }

    /// The job is done: deletes it and commits its transaction, with everything written through
    /// [`Job::conn`].
    pub async fn complete(mut self) -> Result<()> {
        sqlx::query("DELETE FROM jobs WHERE id = $1")
            .bind(self.id)
            .execute(&mut *self.tx)
            .await?;
        self.tx.commit().await?;
        Ok(())
    }

    /// The attempt failed: undoes the job's writes, counts the failure under `error_kind` and puts the
    /// job back in the queue (or marks it `failed` after [`MAX_ATTEMPTS`]).
    ///
    /// `error_kind` is a fixed lowercase word such as `invalid_proof` or `rpc_timeout` (at most 64 of
    /// `a-z`, `0-9`, `_`, starting with a letter): never a message that could carry request data.
    ///
    /// Waiting before the next attempt (back-off) is the worker's choice; the queue has no timestamps.
    pub async fn retry(self, error_kind: &'static str) -> Result<Retry> {
        self.end_attempt(error_kind, MAX_ATTEMPTS).await
    }

    /// Like [`Job::retry`], but without another attempt: the job is marked `failed` at once and waits for the
    /// administration ([`requeue`]). For a stop that trying again cannot change (a spending limit).
    pub async fn stop(self, error_kind: &'static str) -> Result<()> {
        self.end_attempt(error_kind, 0).await.map(drop)
    }

    /// Ends a failed attempt; the job is `failed` once `max_attempts` have failed.
    async fn end_attempt(mut self, error_kind: &'static str, max_attempts: i32) -> Result<Retry> {
        if !is_error_kind(error_kind) {
            return Err(Error::Invalid(
                "job error kind must be a lowercase word (a-z, 0-9, _)",
            ));
        }
        sqlx::query("ROLLBACK TO SAVEPOINT job_work")
            .execute(&mut *self.tx)
            .await?;
        // In an UPDATE every right-hand side sees the row as it was, so `attempts + 1` in the `failed`
        // expression is the new count.
        let failed: bool = sqlx::query_scalar(
            "UPDATE jobs \
             SET attempts = attempts + 1, last_error = $2, failed = (attempts + 1 >= $3) \
             WHERE id = $1 \
             RETURNING failed",
        )
        .bind(self.id)
        .bind(error_kind)
        .bind(max_attempts)
        .fetch_one(&mut *self.tx)
        .await?;
        // Releases the row lock. If the job is not failed, the `jobs_notify_retry` trigger has queued a
        // NOTIFY, delivered now, so an idle worker can pick the job up again.
        self.tx.commit().await?;
        Ok(if failed {
            Retry::Failed
        } else {
            Retry::Later {
                attempts: self.attempts + 1,
            }
        })
    }
}

/// Same rule as the `last_error` CHECK in the migration.
fn is_error_kind(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=64).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

/// Lets an idle worker sleep until a job may be ready.
///
/// A background task holds a dedicated connection that `LISTEN`s on the queue's channel and turns every
/// notification into a wake-up. [`Waiter::wait`] returns on a wake-up or after the poll interval, which
/// covers notifications missed while that connection was being re-established. The task stops when the
/// `Waiter` is dropped or the pool is closed (the listening connection is taken from the pool).
pub struct Waiter {
    wake: Arc<Notify>,
    poll: Duration,
    task: JoinHandle<()>,
}

impl Waiter {
    /// A waiter with the default poll interval ([`DEFAULT_POLL`]).
    pub async fn new(pool: &PgPool) -> Result<Self> {
        Self::with_poll(pool, DEFAULT_POLL).await
    }

    /// A waiter that looks for work at least every `poll`, even without a notification.
    pub async fn with_poll(pool: &PgPool, poll: Duration) -> Result<Self> {
        // The channel the trigger notifies: `zkv_jobs_` + the schema the `jobs` table is in, which is the
        // connection's current schema (`public` in production, a private one in tests).
        let channel: String = sqlx::query_scalar("SELECT 'zkv_jobs_' || current_schema()")
            .fetch_one(pool)
            .await?;
        let mut listener = PgListener::connect_with(pool).await?;
        listener.listen(&channel).await?;

        let wake = Arc::new(Notify::new());
        let task = tokio::spawn(listen(listener, Arc::clone(&wake), poll));
        Ok(Self { wake, poll, task })
    }

    /// Returns when a job may be ready: `true` after a notification, `false` when the poll interval
    /// passed without one. Either way the caller should try [`take`] next.
    pub async fn wait(&self) -> bool {
        // `notified()` is cancel-safe, so the timeout cannot lose a wake-up: a notification that comes
        // while nobody waits is stored and makes the next `wait` return at once.
        tokio::time::timeout(self.poll, self.wake.notified())
            .await
            .is_ok()
    }
}

impl Drop for Waiter {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Background loop of a [`Waiter`]: forwards notifications as wake-ups.
async fn listen(mut listener: PgListener, wake: Arc<Notify>, poll: Duration) {
    loop {
        match listener.try_recv().await {
            // A job was added or released on our channel.
            Ok(Some(_)) => wake.notify_one(),
            // The connection was lost (and is re-established, listening again, on the next call).
            // Notifications sent meanwhile are gone, so wake the worker to look for work now.
            Ok(None) => wake.notify_one(),
            // The pool is shutting down. The listener's connection came from the pool, and closing the
            // pool waits until every connection is back: stop, so dropping the listener returns it.
            Err(sqlx::Error::PoolClosed) => {
                wake.notify_one();
                return;
            }
            // Reconnecting failed for now (e.g. the database restarts). Wake the worker, which keeps
            // polling, and try again after one poll interval.
            Err(_) => {
                wake.notify_one();
                tokio::time::sleep(poll).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_names_round_trip() {
        for k in JobKind::ALL {
            assert_eq!(JobKind::from_name(k.as_str()), Some(k));
        }
        assert_eq!(JobKind::from_name("VerifyBallot"), None);
    }

    #[test]
    fn error_kinds_are_plain_words() {
        assert!(is_error_kind("invalid_proof"));
        assert!(is_error_kind("rpc_timeout2"));
        assert!(!is_error_kind(""));
        assert!(!is_error_kind("Invalid"));
        assert!(!is_error_kind("2fast"));
        assert!(!is_error_kind("bad proof"));
        assert!(!is_error_kind(&"a".repeat(65)));
    }
}
