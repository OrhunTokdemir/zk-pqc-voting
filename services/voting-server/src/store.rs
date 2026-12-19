// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reading an election row and helpers shared by the handlers and the scheduler.
//!
//! Signed values are stored as their canonical postcard bytes (`zkv_core::codec`), written by this
//! service after it checked them; one that does not decode is an internal error, not the client's.
//!
//! The eligibility and voting roots, and the leaves, are of the election's proof profile: the narrow
//! statements and 32-byte digests, or the BabyBear⁸ ones (60 bytes; docs/decisions.md, "Faz 11b"). They are
//! kept as bytes here and decoded where they are used, as the type of the election's profile.

use std::collections::HashMap;

use serde::de::DeserializeOwned;
use sqlx::PgExecutor;
use zkv_api::voting::{ElectionPhase, ListedElection};
use zkv_core::ElectionId;
use zkv_core::codec::from_canonical_bytes;
use zkv_core::manifest::{Manifest, SignedManifest};
use zkv_core::statement::{PreparationEnd, Signed, Statement};
use zkv_core::suite::SuiteDigest;

use crate::error::{AppError, AppResult};

/// An election as stored.
pub struct Election {
    pub id: ElectionId,
    pub signed: SignedManifest,
    pub phase: ElectionPhase,
    /// e-Devlet's signed eligibility root (canonical bytes, of the election's profile), once the tree was
    /// fetched and checked.
    pub eligibility_root: Option<Vec<u8>>,
    /// The administration's signed voting root (canonical bytes, of the election's profile), once it was
    /// handed in.
    pub voting_root: Option<Vec<u8>>,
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

    /// The signed voting root, as `T`: `VotingRoot` or `wide::VotingRoot`, the election's profile.
    pub fn voting_root_as<T: Statement + DeserializeOwned>(&self) -> AppResult<Option<Signed<T>>> {
        decoded(self.voting_root.as_deref())
    }
}

/// Stored canonical bytes of a signed statement, decoded.
pub fn decoded<T: Statement + DeserializeOwned>(
    bytes: Option<&[u8]>,
) -> AppResult<Option<Signed<T>>> {
    bytes
        .map(from_canonical_bytes)
        .transpose()
        .map_err(|_| AppError::internal())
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
        eligibility_root,
        voting_root,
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

/// The digests of a stored leaf list (sorted, no padding), of one profile; `None` if the bytes are not one.
pub fn digests<D: SuiteDigest>(bytes: &[u8]) -> Option<Vec<D>> {
    let size = 4 * D::LEN;
    if !bytes.len().is_multiple_of(size) {
        return None;
    }
    bytes
        .chunks_exact(size)
        .map(|c| {
            let elements = c
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| zkv_core::field::felt_from_canonical(u32::from_le_bytes(*b)))
                .collect::<Option<Vec<_>>>()?;
            Some(D::from_slice(&elements))
        })
        .collect()
}

/// The leaf list as stored: each digest's canonical bytes, in order.
pub fn digest_bytes<D: SuiteDigest>(digests: &[D]) -> Vec<u8> {
    digests.iter().flat_map(SuiteDigest::to_byte_vec).collect()
}

/// The voting tree's leaves with e-Devlet's permit for each: the accepted commitments of the election,
/// in the order of the frozen tree (`stored`, sorted by digest), as (digest, the permit's stored bytes).
/// Accepted commitments that are not in the stored leaves, or the other way round, mean the tables
/// disagree: an internal error. `leaf` makes one leaf of the election's profile.
pub async fn leaves_with_permits<'e, D: SuiteDigest, L>(
    executor: impl PgExecutor<'e>,
    election: &[u8],
    stored: &[u8],
    leaf: impl Fn(D, &[u8]) -> AppResult<L>,
) -> AppResult<Vec<L>> {
    let rows: Vec<(Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT commitment, permit FROM commitments WHERE election_id = $1 AND state = 'accepted'",
    )
    .bind(election)
    .fetch_all(executor)
    .await?;
    // The database orders bytea byte by byte, which is not the digest order of the tree: match by
    // value and keep the stored order.
    let mut permits: HashMap<Vec<u8>, Vec<u8>> = rows.into_iter().collect();
    let leaves: Vec<D> = digests(stored).ok_or_else(AppError::internal)?;
    if leaves.len() != permits.len() {
        return Err(AppError::internal());
    }
    leaves
        .into_iter()
        .map(|d| {
            let permit = permits
                .remove(d.to_byte_vec().as_slice())
                .ok_or_else(AppError::internal)?;
            leaf(d, &permit)
        })
        .collect()
}

/// A narrow voting leaf from its digest and stored permit.
pub fn narrow_leaf(d: zkv_core::Digest, permit: &[u8]) -> AppResult<zkv_api::voting::VotingLeaf> {
    Ok(zkv_api::voting::VotingLeaf {
        commitment: zkv_core::Commitment(d),
        permit: from_canonical_bytes(permit).map_err(|_| AppError::internal())?,
    })
}

/// A BabyBear⁸ voting leaf from its digest and stored permit.
pub fn wide_leaf(d: zkv_core::WideDigest, permit: &[u8]) -> AppResult<zkv_api::wide::VotingLeaf> {
    Ok(zkv_api::wide::VotingLeaf {
        commitment: zkv_core::derive::wide::Commitment(d),
        permit: from_canonical_bytes(permit).map_err(|_| AppError::internal())?,
    })
}
