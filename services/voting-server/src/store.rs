// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reading an election row and helpers shared by the handlers and the scheduler.
//!
//! Signed values are stored as their canonical postcard bytes (`zkv_core::codec`), written by this
//! service after it checked them; one that does not decode is an internal error, not the client's.

use std::collections::HashMap;

use sqlx::PgExecutor;
use zkv_api::voting::{ElectionPhase, ListedElection, VotingLeaf};
use zkv_core::codec::from_canonical_bytes;
use zkv_core::field::Digest;
use zkv_core::manifest::{Manifest, SignedManifest};
use zkv_core::statement::{EligibilityRoot, Permit, PreparationEnd, Signed, VotingRoot};
use zkv_core::{Commitment, ElectionId};

use crate::error::{AppError, AppResult};

/// An election as stored.
pub struct Election {
    pub id: ElectionId,
    pub signed: SignedManifest,
    pub phase: ElectionPhase,
    /// e-Devlet's signed eligibility root, once the tree was fetched and checked.
    pub eligibility_root: Option<Signed<EligibilityRoot>>,
    /// The administration's signed voting root, once it was handed in.
    pub voting_root: Option<Signed<VotingRoot>>,
    /// The administration's order to end the preparation early, if it gave one.
    pub preparation_end: Option<Signed<PreparationEnd>>,
}

impl Election {
    /// Whether the election is of the BabyBear⁸ profile (wide values, BabyBear⁸ proofs and statements).
    pub fn is_wide(&self) -> bool {
        self.manifest().proof_profile == zkv_core::manifest::ProofProfile::BabyBear8
    }

    pub fn manifest(&self) -> &Manifest {
        &self.signed.manifest
    }

    /// When the preparation ends: the administration's earlier time if it gave one, else the announced.
    pub fn preparation_ends_at(&self) -> u64 {
        match &self.preparation_end {
            Some(order) => order.statement.ends_at,
            None => self.manifest().schedule.preparation_end,
        }
    }

    /// The election's database key.
    pub fn key(&self) -> Vec<u8> {
        self.id.to_bytes().to_vec()
    }
}

/// `manifest, phase, eligibility_root, voting_root, preparation_end_signed` of an `elections` row.
type ElectionRow = (
    Vec<u8>,
    String,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
);

/// Row lock taken while loading (inside a transaction).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    None,
    /// `FOR SHARE`: requests that record a commitment or a ballot. The scheduler's `FOR UPDATE` (freezing
    /// the tree, closing the election) waits until they commit, and they see the phase it left.
    Share,
    /// `FOR UPDATE`: changes to the election row itself.
    Update,
}

/// Loads `id`'s election, `None` if unknown.
pub async fn load<'e>(
    executor: impl PgExecutor<'e>,
    id: &ElectionId,
    lock: Lock,
) -> AppResult<Option<Election>> {
    let sql = match lock {
        Lock::None => {
            "SELECT manifest, phase, eligibility_root, voting_root, preparation_end_signed \
             FROM elections WHERE election_id = $1"
        }
        Lock::Share => {
            "SELECT manifest, phase, eligibility_root, voting_root, preparation_end_signed \
             FROM elections WHERE election_id = $1 FOR SHARE"
        }
        Lock::Update => {
            "SELECT manifest, phase, eligibility_root, voting_root, preparation_end_signed \
             FROM elections WHERE election_id = $1 FOR UPDATE"
        }
    };
    let row: Option<ElectionRow> = sqlx::query_as(sql)
        .bind(id.to_bytes().as_slice())
        .fetch_optional(executor)
        .await?;
    let Some((manifest, phase, eligibility_root, voting_root, preparation_end)) = row else {
        return Ok(None);
    };
    Ok(Some(Election {
        id: *id,
        signed: SignedManifest::from_canonical_bytes(&manifest)
            .map_err(|_| AppError::internal())?,
        phase: ElectionPhase::from_name(&phase).ok_or_else(AppError::internal)?,
        eligibility_root: eligibility_root
            .map(|b| from_canonical_bytes(&b))
            .transpose()
            .map_err(|_| AppError::internal())?,
        voting_root: voting_root
            .map(|b| from_canonical_bytes(&b))
            .transpose()
            .map_err(|_| AppError::internal())?,
        preparation_end: preparation_end
            .map(|b| from_canonical_bytes(&b))
            .transpose()
            .map_err(|_| AppError::internal())?,
    }))
}

/// The `limit` elections whose voting ends last, latest first (ties by election id, so the order is the
/// same on every request), as devices get them.
pub async fn newest<'e>(
    executor: impl PgExecutor<'e>,
    limit: usize,
) -> AppResult<Vec<ListedElection>> {
    let rows: Vec<(Vec<u8>, String, Option<Vec<u8>>)> = sqlx::query_as(
        "SELECT manifest, phase, preparation_end_signed FROM elections \
         ORDER BY voting_end DESC, election_id LIMIT $1",
    )
    .bind(i64::try_from(limit).map_err(|_| AppError::internal())?)
    .fetch_all(executor)
    .await?;
    rows.into_iter()
        .map(|(manifest, phase, preparation_end)| {
            Ok(ListedElection {
                manifest: SignedManifest::from_canonical_bytes(&manifest)
                    .map_err(|_| AppError::internal())?,
                phase: ElectionPhase::from_name(&phase).ok_or_else(AppError::internal)?,
                preparation_end: preparation_end
                    .map(|b| from_canonical_bytes(&b))
                    .transpose()
                    .map_err(|_| AppError::internal())?,
            })
        })
        .collect()
}

/// [`load`], answering 404 for an unknown election.
pub async fn require<'e>(
    executor: impl PgExecutor<'e>,
    id: &ElectionId,
    lock: Lock,
) -> AppResult<Election> {
    load(executor, id, lock)
        .await?
        .ok_or_else(AppError::not_found)
}

/// Parses an election id from a URL path (lowercase hex).
pub fn parse_election_id(text: &str) -> AppResult<ElectionId> {
    ElectionId::from_hex(text).map_err(|_| AppError::bad_request("invalid election id"))
}

/// A database time (bigint Unix seconds) from a manifest time.
pub fn db_time(t: u64) -> i64 {
    i64::try_from(t).unwrap_or(i64::MAX)
}

/// Any error of crates/db: the cause stays on the server.
pub fn db_error(_: zkv_db::Error) -> AppError {
    AppError::internal()
}

/// The 32-byte digests of a stored leaf list (sorted, no padding); `None` if the bytes are not one.
pub fn digests(bytes: &[u8]) -> Option<Vec<Digest>> {
    let (chunks, rest) = bytes.as_chunks::<32>();
    if !rest.is_empty() {
        return None;
    }
    chunks.iter().map(|c| Digest::from_bytes(c).ok()).collect()
}

/// The leaf list as stored: each digest's 32 bytes, in order.
pub fn digest_bytes(digests: &[Digest]) -> Vec<u8> {
    digests.iter().flat_map(|d| d.to_bytes()).collect()
}

/// The voting tree's leaves with e-Devlet's permit for each: the accepted commitments of the election,
/// in the order of the frozen tree (`stored`, sorted by digest). Accepted commitments that are not in
/// the stored leaves, or the other way round, mean the tables disagree: an internal error.
pub async fn leaves_with_permits<'e>(
    executor: impl PgExecutor<'e>,
    election: &[u8],
    stored: &[u8],
) -> AppResult<Vec<VotingLeaf>> {
    let rows: Vec<(Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT commitment, permit FROM commitments WHERE election_id = $1 AND state = 'accepted'",
    )
    .bind(election)
    .fetch_all(executor)
    .await?;
    // The database orders bytea byte by byte, which is not the digest order of the tree: match by
    // value and keep the stored order.
    let mut permits: HashMap<Vec<u8>, Vec<u8>> = rows.into_iter().collect();
    let leaves = digests(stored).ok_or_else(AppError::internal)?;
    if leaves.len() != permits.len() {
        return Err(AppError::internal());
    }
    leaves
        .into_iter()
        .map(|d| {
            let permit = permits
                .remove(d.to_bytes().as_slice())
                .ok_or_else(AppError::internal)?;
            Ok(VotingLeaf {
                commitment: Commitment(d),
                permit: from_canonical_bytes::<Signed<Permit>>(&permit)
                    .map_err(|_| AppError::internal())?,
            })
        })
        .collect()
}
