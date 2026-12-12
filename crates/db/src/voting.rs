// SPDX-License-Identifier: MIT OR Apache-2.0

//! Read-only queries on the voting database shared by the voting server, the verifier worker and the
//! admin API (phase 10). They return aggregate numbers only, never a row (docs/decisions.md, "Faz 5",
//! S5.2):
//!
//! - [`turnout`] may be shown while voting runs: how many commitments and ballots are pending,
//!   accepted/counted, and rejected by reason.
//! - [`unofficial_tally`] (votes per choice) is available only once the election is closed: the
//!   administration sees no per-candidate numbers while people still vote. It is "unofficial" until the
//!   aggregate proof is done and the result is signed.

use std::collections::BTreeMap;

use sqlx::PgPool;

use crate::Result;

/// Counts of one kind of submission (commitments or ballots) in one election.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Recorded, not decided yet.
    pub pending: i64,
    /// Commitments: accepted. Ballots: counted (verified or any later state).
    pub accepted: i64,
    /// Rejected, by reason (the database names, e.g. `invalid_proof`).
    pub rejected: BTreeMap<String, i64>,
}

/// [`turnout`]'s answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Turnout {
    pub commitments: Counts,
    pub ballots: Counts,
}

/// Groups `(state, reason, count)` rows into [`Counts`].
fn counts(rows: Vec<(String, Option<String>, i64)>) -> Counts {
    let mut c = Counts::default();
    for (state, reason, n) in rows {
        match (state.as_str(), reason) {
            ("pending", _) => c.pending += n,
            ("rejected", Some(reason)) => *c.rejected.entry(reason).or_default() += n,
            // Every other state counts: accepted commitments; verified, stored, grouped, final ballots.
            _ => c.accepted += n,
        }
    }
    c
}

/// Commitments and ballots of `election_id` by state (and rejection reason). Zero everywhere for an
/// unknown election.
pub async fn turnout(pool: &PgPool, election_id: &[u8]) -> Result<Turnout> {
    let commitments: Vec<(String, Option<String>, i64)> = sqlx::query_as(
        "SELECT state, reject_reason, count(*) FROM commitments WHERE election_id = $1 \
         GROUP BY state, reject_reason",
    )
    .bind(election_id)
    .fetch_all(pool)
    .await?;
    let ballots: Vec<(String, Option<String>, i64)> = sqlx::query_as(
        "SELECT state, reject_reason, count(*) FROM ballots WHERE election_id = $1 \
         GROUP BY state, reject_reason",
    )
    .bind(election_id)
    .fetch_all(pool)
    .await?;
    Ok(Turnout {
        commitments: counts(commitments),
        ballots: counts(ballots),
    })
}

/// Counted votes per choice (`choices` entries, in manifest order), once the election is closed
/// (phase `counting` or `final`). `None` for an unknown election or while it is not closed yet.
pub async fn unofficial_tally(
    pool: &PgPool,
    election_id: &[u8],
    choices: usize,
) -> Result<Option<Vec<i64>>> {
    let phase: Option<String> =
        sqlx::query_scalar("SELECT phase FROM elections WHERE election_id = $1")
            .bind(election_id)
            .fetch_optional(pool)
            .await?;
    if !matches!(phase.as_deref(), Some("counting" | "final")) {
        return Ok(None);
    }
    let rows: Vec<(i32, i64)> = sqlx::query_as(
        "SELECT vote, count(*) FROM ballots \
         WHERE election_id = $1 AND state NOT IN ('pending', 'rejected') GROUP BY vote",
    )
    .bind(election_id)
    .fetch_all(pool)
    .await?;
    let mut tally = vec![0; choices];
    for (vote, n) in rows {
        // A counted ballot's vote was checked against the manifest's choices; a vote outside them
        // would be a broken invariant, not something to hide.
        let slot = usize::try_from(vote)
            .ok()
            .and_then(|v| tally.get_mut(v))
            .ok_or(crate::Error::Invalid(
                "a counted vote is outside the choices",
            ))?;
        *slot += n;
    }
    Ok(Some(tally))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_group_into_counts() {
        let rows = vec![
            ("pending".to_owned(), None, 2),
            ("verified".to_owned(), None, 3),
            ("stored".to_owned(), None, 1),
            ("rejected".to_owned(), Some("invalid_proof".to_owned()), 4),
            ("rejected".to_owned(), Some("duplicate".to_owned()), 1),
        ];
        let c = counts(rows);
        assert_eq!(c.pending, 2);
        assert_eq!(c.accepted, 4);
        assert_eq!(c.rejected["invalid_proof"], 4);
        assert_eq!(c.rejected["duplicate"], 1);
    }
}
