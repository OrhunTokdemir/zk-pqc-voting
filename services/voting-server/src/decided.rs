// SPDX-License-Identifier: MIT OR Apache-2.0

//! Waiting for the worker's decision on a commitment or a ballot.
//!
//! When the worker moves a row out of `pending`, a trigger (migration 0002) sends
//! `NOTIFY zkv_decided_<schema>` with `commitments:<id>` or `ballots:<seq>`, delivered when the worker's
//! transaction commits. One background task here listens on that channel and wakes the request waiting
//! for that row, if any. A request registers ([`Decisions::register`]) **before** it commits its row,
//! so a decision cannot arrive before anyone listens for it.
//!
//! The payload is an internal row number: it never leaves the system and says nothing about a voter.
//! If the listening connection drops, notifications sent meanwhile are lost, so every waiting request
//! is woken; each then reads its row anyway.
//!
//! Two histograms split a submission's time (docs/METRICS.md, phase 12): [`RECORD_SECONDS`], from the
//! handler's start to the commit of the row and its job (checks, queries, insert), and
//! [`DECISION_WAIT_SECONDS`], the wait that follows, by whether the decision came or the wait ran out.
//! Their labels are fixed words: no row, election or voter value.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use sqlx::PgPool;
use sqlx::postgres::PgListener;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use zkv_metrics::{Histogram, SECONDS};

/// From the start of a submission's handler to the commit of its row and job, by `kind`
/// (`commitment`, `ballot`). Only submissions that were recorded: refusals before that are not timed.
pub static RECORD_SECONDS: LazyLock<Histogram> = LazyLock::new(|| {
    zkv_metrics::histogram(
        "submission_record_seconds",
        "Time from the start of a submission to the commit of its row and job, by kind, in seconds.",
        &["kind"],
        SECONDS,
    )
});

/// A recorded submission's wait for the worker's decision, by `kind` and `result` (`decided`: woken by
/// the decision or a lost connection; `timeout`: the wait ran out and the device asks again later).
pub static DECISION_WAIT_SECONDS: LazyLock<Histogram> = LazyLock::new(|| {
    zkv_metrics::histogram(
        "decision_wait_seconds",
        "Time a recorded submission waited for the worker's decision, by kind and result, in seconds.",
        &["kind", "result"],
        SECONDS,
    )
});

/// The metric label of a table's submissions.
fn kind_label(table: &str) -> &'static str {
    match table {
        "commitments" => "commitment",
        "ballots" => "ballot",
        _ => "other",
    }
}

type Waiting = Arc<Mutex<HashMap<String, Arc<Notify>>>>;

/// The listener task and the requests waiting on it. Dropping it stops the task (and returns its
/// connection to the pool).
pub struct Decisions {
    waiting: Waiting,
    task: JoinHandle<()>,
}

impl Decisions {
    /// Starts listening on the channel of the pool's schema.
    pub async fn start(pool: &PgPool) -> Result<Self, sqlx::Error> {
        let channel: String = sqlx::query_scalar("SELECT 'zkv_decided_' || current_schema()")
            .fetch_one(pool)
            .await?;
        let mut listener = PgListener::connect_with(pool).await?;
        listener.listen(&channel).await?;
        let waiting: Waiting = Arc::default();
        let task = tokio::spawn(listen(listener, waiting.clone()));
        Ok(Self { waiting, task })
    }

    /// Starts waiting for the decision on `table`'s row `id` (`"commitments"` or `"ballots"`).
    pub fn register(&self, table: &str, id: i64) -> Ticket {
        let key = format!("{table}:{id}");
        let notify = Arc::new(Notify::new());
        lock(&self.waiting).insert(key.clone(), notify.clone());
        Ticket {
            key,
            kind: kind_label(table),
            notify,
            waiting: self.waiting.clone(),
        }
    }
}

impl Drop for Decisions {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// One request's wait. Unregisters itself when dropped.
pub struct Ticket {
    key: String,
    /// The metric label (`commitment`, `ballot`).
    kind: &'static str,
    notify: Arc<Notify>,
    waiting: Waiting,
}

impl Ticket {
    /// Returns `true` when the decision (or a lost connection) was signalled, `false` after `timeout`.
    /// A signal that came before this call is kept and makes it return at once.
    /// The wait is observed in [`DECISION_WAIT_SECONDS`].
    pub async fn wait(&self, timeout: Duration) -> bool {
        let started = Instant::now();
        let decided = tokio::time::timeout(timeout, self.notify.notified())
            .await
            .is_ok();
        let result = if decided { "decided" } else { "timeout" };
        DECISION_WAIT_SECONDS.observe(&[self.kind, result], started.elapsed().as_secs_f64());
        decided
    }

    /// Notes that the submission's row and job were committed, `started` being the handler's start.
    pub fn recorded(&self, started: Instant) {
        RECORD_SECONDS.observe(&[self.kind], started.elapsed().as_secs_f64());
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        lock(&self.waiting).remove(&self.key);
    }
}

fn lock(waiting: &Waiting) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Notify>>> {
    // A panic while holding the lock leaves a valid map: keep using it.
    waiting.lock().unwrap_or_else(|e| e.into_inner())
}

fn wake_all(waiting: &Waiting) {
    for notify in lock(waiting).values() {
        notify.notify_one();
    }
}

async fn listen(mut listener: PgListener, waiting: Waiting) {
    loop {
        match listener.try_recv().await {
            Ok(Some(n)) => {
                if let Some(notify) = lock(&waiting).get(n.payload()) {
                    // `notify_one` stores the signal if the request is not waiting yet.
                    notify.notify_one();
                }
            }
            // The connection was lost and will be re-established: notifications may be lost.
            Ok(None) => wake_all(&waiting),
            Err(sqlx::Error::PoolClosed) => {
                wake_all(&waiting);
                return;
            }
            Err(_) => {
                wake_all(&waiting);
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
}
