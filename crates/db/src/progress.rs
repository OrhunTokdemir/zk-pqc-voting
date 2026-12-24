// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the services are doing with an election right now (`progress`, migration 0011; docs/decisions.md, "Panelde
//! canlı izleme"): the rows behind the panel's live view. The aggregator notes the count and the Ethereum write,
//! arweave-writer (Node, `services/arweave-writer/src/progress.mjs`) the uploads.
//!
//! The rows are notes for a person who watches. No service reads them back to decide anything, and a note that could
//! not be written never stops the work it describes ([`Notes`]). They have times, so they hold totals and fixed words
//! only, never anything of one voter.

use sqlx::{PgExecutor, PgPool};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use zkv_core::ElectionId;

use crate::Result;

/// The most notes one step makes for its parts ([`Noter::part`]).
const PARTS_NOTED: u32 = 40;

/// Which work a note is about. The names are the values stored in `progress.step`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    /// Uploads to Arweave (arweave-writer).
    Arweave,
    /// The count: the aggregation of the ballot proofs, or the recount of a BabyBear⁸ election (the aggregator).
    Count,
    /// Writing the signed result to Ethereum (the aggregator).
    Ethereum,
}

impl Step {
    pub const ALL: [Self; 3] = [Self::Arweave, Self::Count, Self::Ethereum];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Arweave => "arweave",
            Self::Count => "count",
            Self::Ethereum => "ethereum",
        }
    }
}

/// Every word a note's `event` can be. The panel has a text for each (its tests compare the two lists).
pub mod event {
    /// The step began (again, after a failed attempt); `total` says how much there is to do.
    pub const STARTED: &str = "started";
    /// The step failed and is tried again by itself.
    pub const RETRY: &str = "retry";
    /// The step failed for good: it waits on the panel's list of failed jobs.
    pub const FAILED: &str = "failed";
    /// The step is complete.
    pub const FINISHED: &str = "finished";

    /// Count: every ballot proof is checked once more before it is used.
    pub const CHECKING: &str = "checking";
    /// Count: the circuit that proves one group is built.
    pub const PREPARING: &str = "preparing";
    /// Count: the groups are being proven.
    pub const PROVING: &str = "proving";
    /// Count: one more group is proven.
    pub const GROUP: &str = "group";
    /// Count: the group proofs are being merged into one, or one more merge is done.
    pub const MERGING: &str = "merging";
    /// Count of a BabyBear⁸ election: so many of its ballots are verified again.
    pub const VERIFIED: &str = "verified";

    /// Ethereum: one more transaction is mined.
    pub const TRANSACTION: &str = "transaction";
    /// Ethereum: everything is sent and is now read back and compared.
    pub const READING_BACK: &str = "reading_back";
    /// Ethereum: the write waits for more spending to be allowed.
    pub const AT_LIMIT: &str = "at_limit";

    /// Arweave: one item (`item` names its kind), or a further part of the ballot or layer proofs, is uploaded.
    pub const UPLOADED: &str = "uploaded";
    /// Arweave: the service took an upload and gave no answer; it is sent again.
    pub const SILENT: &str = "silent";

    pub const ALL: [&str; 15] = [
        STARTED,
        RETRY,
        FAILED,
        FINISHED,
        CHECKING,
        PREPARING,
        PROVING,
        GROUP,
        MERGING,
        VERIFIED,
        TRANSACTION,
        READING_BACK,
        AT_LIMIT,
        UPLOADED,
        SILENT,
    ];
}

/// One note, as it is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    pub step: Step,
    /// One of [`event`]'s words.
    pub event: &'static str,
    /// `(done, total)`; dropped when there is nothing to count (`total` 0). An aggregation of `g` groups has `2g - 1`
    /// parts, the groups and then the `g - 1` merges that make one proof of them.
    pub count: Option<(u32, u32)>,
}

/// One stored note.
#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct Entry {
    pub id: i64,
    /// Unix seconds.
    pub at: i64,
    pub step: String,
    pub event: String,
    /// The kind of Arweave item, for the uploads.
    pub item: Option<String>,
    pub done: Option<i32>,
    pub total: Option<i32>,
}

/// Adds one note. Give it the pool, not a job's transaction: what is written there is invisible until the job ends.
pub async fn add<'e>(
    executor: impl PgExecutor<'e>,
    election: &ElectionId,
    note: Note,
) -> Result<()> {
    let int = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
    let count = note
        .count
        .filter(|&(done, total)| total > 0 && done <= total);
    sqlx::query(
        "INSERT INTO progress (election_id, step, event, done, total) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(election.to_bytes().as_slice())
    .bind(note.step.as_str())
    .bind(note.event)
    .bind(count.map(|c| int(c.0)))
    .bind(count.map(|c| int(c.1)))
    .execute(executor)
    .await?;
    Ok(())
}

/// The election's `limit` newest notes, newest first, and the database's time now (Unix seconds): who shows how long
/// something has been going on needs both from the same clock.
pub async fn page(pool: &PgPool, election: &ElectionId, limit: i64) -> Result<(i64, Vec<Entry>)> {
    let now: i64 = sqlx::query_scalar("SELECT extract(epoch FROM now())::bigint")
        .fetch_one(pool)
        .await?;
    let entries = sqlx::query_as(
        "SELECT id, extract(epoch FROM at)::bigint AS at, step, event, item, done, total \
         FROM progress WHERE election_id = $1 ORDER BY id DESC LIMIT $2",
    )
    .bind(election.to_bytes().as_slice())
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok((now, entries))
}

/// Writes one step's notes of one election in the order they are given, without holding up the work: [`Notes::add`]
/// only hands the note over, so that a proving thread can call it too. A note that the database refuses is lost.
pub struct Notes {
    sender: mpsc::UnboundedSender<Note>,
    writer: JoinHandle<()>,
    step: Step,
}

/// The part of [`Notes`] that adds; it can be cloned into threads and callbacks.
#[derive(Clone)]
pub struct Noter {
    sender: mpsc::UnboundedSender<Note>,
    step: Step,
}

impl Noter {
    /// Notes that `done` of `total` parts are through. Of a step with many parts only every so many are noted, so that
    /// a large election does not fill the list; the last one always is.
    pub fn part(&self, event: &'static str, done: u32, total: u32) {
        if done.is_multiple_of(total.div_ceil(PARTS_NOTED).max(1)) || done == total {
            self.add(event, Some((done, total)));
        }
    }

    pub fn add(&self, event: &'static str, count: Option<(u32, u32)>) {
        // Fails only when the notes were finished already: then nobody waits for them.
        let _ = self.sender.send(Note {
            step: self.step,
            event,
            count,
        });
    }
}

impl Notes {
    pub fn new(pool: &PgPool, election: ElectionId, step: Step) -> Self {
        let (sender, mut notes) = mpsc::unbounded_channel();
        let pool = pool.clone();
        let writer = tokio::spawn(async move {
            while let Some(note) = notes.recv().await {
                let _ = add(&pool, &election, note).await;
            }
        });
        Self {
            sender,
            writer,
            step,
        }
    }

    pub fn noter(&self) -> Noter {
        Noter {
            sender: self.sender.clone(),
            step: self.step,
        }
    }

    pub fn add(&self, event: &'static str, count: Option<(u32, u32)>) {
        self.noter().add(event, count);
    }

    /// Waits until every note given so far is written. Every [`Noter`] must be dropped by then.
    pub async fn finish(self) {
        drop(self.sender);
        let _ = self.writer.await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn many_parts_make_a_bounded_list_that_ends_with_the_last() {
        for (total, noted) in [(1, 1), (9, 9), (40, 40), (41, 21), (255, 37), (100_000, 40)] {
            let (sender, mut notes) = mpsc::unbounded_channel();
            let step = Step::Count;
            let noter = Noter { sender, step };
            for done in 1..=total {
                noter.part(event::GROUP, done, total);
            }
            drop(noter);
            let mut seen = Vec::new();
            while let Some(note) = notes.recv().await {
                seen.push(note.count.unwrap());
            }
            assert_eq!(seen.len(), noted, "{total} parts");
            assert_eq!(seen.last(), Some(&(total, total)));
        }
    }

    #[test]
    fn words_are_distinct_and_fit_their_columns() {
        let words: std::collections::HashSet<_> = event::ALL.into_iter().collect();
        assert_eq!(words.len(), event::ALL.len());
        // The CHECK of the column.
        assert!(words.iter().all(|w| {
            w.len() <= 32
                && w.starts_with(|c: char| c.is_ascii_lowercase())
                && w.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        }));
        let steps: std::collections::HashSet<_> = Step::ALL.iter().map(|s| s.as_str()).collect();
        assert_eq!(steps.len(), Step::ALL.len());
    }
}
