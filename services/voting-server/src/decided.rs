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

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgListener;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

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
    notify: Arc<Notify>,
    waiting: Waiting,
}

impl Ticket {
    /// Returns `true` when the decision (or a lost connection) was signalled, `false` after `timeout`.
    /// A signal that came before this call is kept and makes it return at once.
    pub async fn wait(&self, timeout: Duration) -> bool {
        tokio::time::timeout(timeout, self.notify.notified())
            .await
            .is_ok()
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
