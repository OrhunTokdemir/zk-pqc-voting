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
//! - [`stored_result`] is the aggregated result and the administration's signature on it, once there is
//!   one; [`publication`] tells what of an election is on Arweave and Ethereum.
//! - [`survey_totals`]: how many owners of counted ballots confirmed or disputed them, once the result is
//!   final (the survey opens then).

use std::collections::BTreeMap;

use sqlx::{PgExecutor, PgPool};
use zkv_api::API_VERSION;
use zkv_api::publication::Kind;
use zkv_api::voting::{Publication, PublishedCount, PublishedItem};
use zkv_core::codec::from_canonical_bytes;
use zkv_core::statement::{ElectionResult, Signed};
use zkv_core::{Digest, ElectionId};

use crate::{Error, Result};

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

/// The survey's totals `(confirm, dispute)`; `None` unless the election is final.
pub async fn survey_totals(pool: &PgPool, election_id: &[u8]) -> Result<Option<(i64, i64)>> {
    let phase: Option<String> =
        sqlx::query_scalar("SELECT phase FROM elections WHERE election_id = $1")
            .bind(election_id)
            .fetch_optional(pool)
            .await?;
    if phase.as_deref() != Some("final") {
        return Ok(None);
    }
    let totals = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE answer = 'confirm'), count(*) FILTER (WHERE answer = 'dispute') \
         FROM poll_responses WHERE election_id = $1",
    )
    .bind(election_id)
    .fetch_one(pool)
    .await?;
    Ok(Some(totals))
}

/// A `results` row: tally, eligible, commitments, valid ballots, receipt commitment, signed result.
type ResultRow = (Vec<i32>, i32, i32, i32, Vec<u8>, Option<Vec<u8>>);
const BAD_RESULT: Error = Error::Invalid("a stored result does not decode");

async fn result_row<'e>(
    executor: impl PgExecutor<'e>,
    election: &ElectionId,
) -> Result<Option<ResultRow>> {
    Ok(sqlx::query_as(
        "SELECT tally, eligible, commitments, valid_ballots, receipt_commitment, signed_result \
         FROM results WHERE election_id = $1",
    )
    .bind(election.to_bytes().as_slice())
    .fetch_optional(executor)
    .await?)
}

fn count(n: i32) -> Result<u32> {
    u32::try_from(n).map_err(|_| BAD_RESULT)
}

/// The aggregator's result of `election`, and the same result signed by the administration once it is.
/// `None` until the election is aggregated.
pub async fn stored_result<'e>(
    executor: impl PgExecutor<'e>,
    election: &ElectionId,
) -> Result<Option<(ElectionResult, Option<Signed<ElectionResult>>)>> {
    let Some((tally, eligible, commitments, valid, receipt_commitment, signed)) =
        result_row(executor, election).await?
    else {
        return Ok(None);
    };
    let result = ElectionResult {
        election_id: *election,
        tally: tally.into_iter().map(count).collect::<Result<_>>()?,
        eligible: count(eligible)?,
        commitments: count(commitments)?,
        valid_ballots: count(valid)?,
        receipt_commitment: Digest::from_bytes(&receipt_commitment).map_err(|_| BAD_RESULT)?,
    };
    let signed = signed
        .map(|bytes| from_canonical_bytes(&bytes))
        .transpose()
        .map_err(|_| BAD_RESULT)?;
    Ok(Some((result, signed)))
}

/// [`stored_result`] of a BabyBear⁸ election: the counted result (every ballot proof verified) and its
/// signed form, as BabyBear⁸ statements (docs/decisions.md, "Faz 11b").
pub async fn stored_result_wide<'e>(
    executor: impl PgExecutor<'e>,
    election: &ElectionId,
) -> Result<
    Option<(
        zkv_core::statement::wide::ElectionResult,
        Option<Signed<zkv_core::statement::wide::ElectionResult>>,
    )>,
> {
    let Some((tally, eligible, commitments, valid, receipt_commitment, signed)) =
        result_row(executor, election).await?
    else {
        return Ok(None);
    };
    let result = zkv_core::statement::wide::ElectionResult {
        election_id: *election,
        tally: tally.into_iter().map(count).collect::<Result<_>>()?,
        eligible: count(eligible)?,
        commitments: count(commitments)?,
        valid_ballots: count(valid)?,
        receipt_commitment: zkv_core::field::WideDigest::from_bytes(&receipt_commitment)
            .map_err(|_| BAD_RESULT)?,
    };
    let signed = signed
        .map(|bytes| from_canonical_bytes(&bytes))
        .transpose()
        .map_err(|_| BAD_RESULT)?;
    Ok(Some((result, signed)))
}

/// Which of `election`'s items are on Arweave (and their ids), and whether the result is on Ethereum.
/// Ballot proofs are only counted (their rows are named by N_e), and so are the layer proofs (there can be
/// many).
pub async fn publication(pool: &PgPool, election: &ElectionId) -> Result<Publication> {
    const BAD: Error = Error::Invalid("a stored Arweave item is malformed");
    let key = election.to_bytes().to_vec();
    let on_ethereum: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM results WHERE election_id = $1 AND chain_done)",
    )
    .bind(&key)
    .fetch_one(pool)
    .await?;
    let rows: Vec<(String, Vec<u8>, Option<String>)> = sqlx::query_as(
        "SELECT kind, sha256, index_id FROM arweave_items \
         WHERE election_id = $1 AND proof_id IS NULL AND layer IS NULL",
    )
    .bind(&key)
    .fetch_all(pool)
    .await?;
    let mut items = rows
        .into_iter()
        .map(|(kind, sha256, arweave_id)| {
            Ok(PublishedItem {
                kind: Kind::from_tag(&kind).ok_or(BAD)?,
                sha256: sha256.iter().map(|b| format!("{b:02x}")).collect(),
                arweave_id,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    items.sort_by_key(|i| i.kind);
    let counts: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE proof_id IS NOT NULL), \
                count(index_id) FILTER (WHERE proof_id IS NOT NULL), \
                count(*) FILTER (WHERE layer IS NOT NULL), \
                count(index_id) FILTER (WHERE layer IS NOT NULL) \
         FROM arweave_items WHERE election_id = $1",
    )
    .bind(&key)
    .fetch_one(pool)
    .await?;
    let count = |total: i64, uploaded: i64| {
        Ok::<_, Error>(PublishedCount {
            total: u32::try_from(total).map_err(|_| BAD)?,
            uploaded: u32::try_from(uploaded).map_err(|_| BAD)?,
        })
    };
    Ok(Publication {
        v: API_VERSION,
        on_ethereum,
        items,
        ballot_proofs: count(counts.0, counts.1)?,
        layer_proofs: count(counts.2, counts.3)?,
    })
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
