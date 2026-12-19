// SPDX-License-Identifier: MIT OR Apache-2.0

//! Moves each election through its schedule. [`run`] calls [`tick`] every [`TICK`]; each step takes the
//! election row's lock (`FOR UPDATE`) and checks its condition again inside the transaction, so several
//! server processes can run it at once.
//!
//! | step | when | what |
//! |---|---|---|
//! | fetch | `registration`, cutoff passed | eligibility tree from e-Devlet, checked, stored → `preparation` |
//! | freeze | `preparation`, preparation ended, no commitment pending | voting tree of the accepted C_e, unsigned draft stored |
//! | open | `preparation`, signed root in, voting started | → `voting` |
//! | close | `voting`, voting ended, no ballot pending | → `counting`; rejected proofs deleted; ballot proofs (N_e order) and the (N_e, vote) list published on Arweave |
//! | aggregate | `counting`, every ballot proof and the list on Arweave, not aggregated, no job yet | `aggregate` job queued (the aggregator) |
//! | finalize | `counting`, result signed and on Ethereum, every item on Arweave | → `final`; ballots `grouped` → `final` |
//!
//! A step that fails (e-Devlet unreachable, a tree that does not verify) is logged once per election
//! and tried again at the next tick. Requests that record a commitment or a ballot hold a share lock on
//! the election row (crate::store::Lock::Share), so a freeze or a close never misses one.
//!
//! The voting tree is the accepted commitments only, sorted (`MerkleTree::build_sorted`). If the
//! administration's signature comes after the manifest's voting start, voting opens late; it still ends
//! at the manifest's voting end. The preparation ends at the announced time, or earlier if the
//! administration signed an earlier one (`elections.preparation_end` holds the time in force); that moves
//! only the freeze, never the opening.

use std::sync::Arc;
use std::time::Duration;

use zkv_api::API_VERSION;
use zkv_api::ProofBytes;
use zkv_api::edevlet::{EligibilityTree, verify_eligibility_tree};
use zkv_api::publication::{BallotEntry, BallotList, BallotProofItem, Kind, Part};
use zkv_api::wide;
use zkv_core::codec::to_canonical_bytes;
use zkv_core::merkle::MerkleTree;
use zkv_core::statement::VotingRoot;
use zkv_core::{Digest, ElectionId, Nullifier, Vote, WideDigest};

use zkv_api::voting::ElectionPhase;
use zkv_db::audit::{self, Action};

use crate::AppState;
use crate::arweave;
use crate::elections::ElectionJob;
use crate::error::{AppError, AppResult};
use crate::store::{self, Lock, db_error, db_time, digest_bytes, digests};

/// Time between two passes.
pub const TICK: Duration = Duration::from_secs(2);

/// What one pass did (elections per step).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pass {
    pub fetched: usize,
    pub frozen: usize,
    pub opened: usize,
    pub closed: usize,
    /// Elections whose `aggregate` job was queued.
    pub aggregating: usize,
    pub finalized: usize,
}

/// Runs [`tick`] every [`TICK`] until the process ends.
pub async fn run(state: Arc<AppState>) {
    let mut ticker = tokio::time::interval(TICK);
    loop {
        ticker.tick().await;
        if tick(&state).await.is_err() {
            state.log("scheduler: a step failed (database); retrying");
        }
    }
}

/// One pass over every step, at the state's current time.
pub async fn tick(state: &AppState) -> AppResult<Pass> {
    let now = state.now();
    Ok(Pass {
        fetched: fetch_eligibility_trees(state, now).await?,
        frozen: freeze_voting_trees(state, now).await?,
        opened: open_voting(state, now).await?,
        closed: close_elections(state, now).await?,
        aggregating: queue_aggregations(state).await?,
        finalized: finalize_elections(state).await?,
    })
}

/// Records that the system moved `id` on to `phase`, in the transaction that does it.
async fn record_phase(
    tx: &mut sqlx::PgConnection,
    id: &ElectionId,
    phase: ElectionPhase,
) -> AppResult<()> {
    audit::record(
        tx,
        None,
        Action::PhaseChange,
        Some(id),
        &[("phase", phase.as_str())],
    )
    .await
    .map_err(db_error)
}

/// Election ids returned by `sql` (one `$1`: the time).
async fn due(state: &AppState, sql: &'static str, now: u64) -> AppResult<Vec<ElectionId>> {
    let rows: Vec<Vec<u8>> = sqlx::query_scalar(sql)
        .bind(db_time(now))
        .fetch_all(&state.pool)
        .await?;
    rows.iter()
        .map(|b| ElectionId::from_bytes(b).map_err(|_| AppError::internal()))
        .collect()
}

async fn fetch_eligibility_trees(state: &AppState, now: u64) -> AppResult<usize> {
    let due = due(
        state,
        "SELECT election_id FROM elections WHERE phase = 'registration' AND registration_cutoff <= $1",
        now,
    )
    .await?;
    let mut done = 0;
    for id in due {
        if fetch_eligibility_tree(state, &id).await? {
            done += 1;
        }
    }
    Ok(done)
}

/// Fetches, checks and stores one election's eligibility tree (the work phase 4 handed over).
async fn fetch_eligibility_tree(state: &AppState, id: &ElectionId) -> AppResult<bool> {
    let election = store::require(&state.pool, id, Lock::None).await?;
    let manifest = election.manifest();
    let path = format!("/v1/elections/{}/eligibility", id.to_hex());
    let body = match state.edevlet.get(&path).await {
        Ok((status, body)) if status.is_success() => body,
        // e-Devlet builds the tree a few seconds after the cutoff.
        Ok((status, _)) if status.as_u16() == 404 || status.as_u16() == 409 => {
            state.log_once(id, "waiting for e-Devlet's eligibility tree");
            return Ok(false);
        }
        Ok(_) => {
            state.log_once(
                id,
                "e-Devlet answered the eligibility tree request with an error",
            );
            return Ok(false);
        }
        Err(_) => {
            state.log_once(id, "e-Devlet cannot be reached; retrying");
            return Ok(false);
        }
    };
    // The tree of the election's profile, checked against e-Devlet's key; then e-Devlet's signed root, the
    // leaves as stored, and the tree's bytes, published as received (crates/api publication).
    let malformed = || {
        state.log_once(id, "the eligibility tree from e-Devlet is malformed");
        Ok(false)
    };
    let unverified = || {
        state.log_once(id, "the eligibility tree from e-Devlet does not verify");
        Ok(false)
    };
    let (root, leaves, tree_bytes) = if election.is_wide() {
        let Ok(tree) = serde_json::from_slice::<wide::EligibilityTree>(&body) else {
            return malformed();
        };
        if wide::verify_eligibility_tree(&tree, &manifest.keys.e_devlet, id, manifest.tree_depth)
            .is_err()
        {
            return unverified();
        }
        let leaves: Vec<WideDigest> = tree.leaves.iter().map(|l| *l.digest()).collect();
        (
            to_canonical_bytes(&tree.root),
            digest_bytes(&leaves),
            to_canonical_bytes(&tree),
        )
    } else {
        let Ok(tree) = serde_json::from_slice::<EligibilityTree>(&body) else {
            return malformed();
        };
        if verify_eligibility_tree(&tree, &manifest.keys.e_devlet, id, manifest.tree_depth).is_err()
        {
            return unverified();
        }
        let leaves: Vec<Digest> = tree.leaves.iter().map(|l| *l.digest()).collect();
        (
            to_canonical_bytes(&tree.root),
            digest_bytes(&leaves),
            to_canonical_bytes(&tree),
        )
    };
    let root = root.map_err(|_| AppError::internal())?;
    let tree_bytes = tree_bytes.map_err(|_| AppError::internal())?;

    let mut tx = state.pool.begin().await?;
    let election = store::require(&mut *tx, id, Lock::Update).await?;
    if election.eligibility_root.is_some() {
        return Ok(false); // another process was first
    }
    sqlx::query(
        "UPDATE elections SET eligibility_root = $2, eligibility_leaves = $3, phase = 'preparation' \
         WHERE election_id = $1",
    )
    .bind(election.key())
    .bind(&root)
    .bind(&leaves)
    .execute(&mut *tx)
    .await?;
    arweave::publish(&mut tx, id, Kind::EligibilityTree, Part::Only, &tree_bytes)
        .await
        .map_err(db_error)?;
    record_phase(&mut tx, id, ElectionPhase::Preparation).await?;
    tx.commit().await?;
    state.log(&format!(
        "election {}: eligibility tree fetched and checked",
        id.to_hex()
    ));
    Ok(true)
}

async fn freeze_voting_trees(state: &AppState, now: u64) -> AppResult<usize> {
    let due = due(
        state,
        "SELECT election_id FROM elections e WHERE phase = 'preparation' AND preparation_end <= $1 \
         AND NOT EXISTS (SELECT 1 FROM voting_trees t WHERE t.election_id = e.election_id) \
         AND NOT EXISTS (SELECT 1 FROM commitments c \
                         WHERE c.election_id = e.election_id AND c.state = 'pending')",
        now,
    )
    .await?;
    let mut done = 0;
    for id in due {
        if freeze_voting_tree(state, &id).await? {
            done += 1;
        }
    }
    Ok(done)
}

/// Builds the voting tree from the accepted commitments and stores it with its unsigned root.
async fn freeze_voting_tree(state: &AppState, id: &ElectionId) -> AppResult<bool> {
    let mut tx = state.pool.begin().await?;
    let election = store::require(&mut *tx, id, Lock::Update).await?;
    let key = election.key();
    // Checked again under the lock: requests recording a commitment hold a share lock, so any that
    // got in first is visible now.
    let (frozen, pending): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM voting_trees WHERE election_id = $1), \
                EXISTS (SELECT 1 FROM commitments WHERE election_id = $1 AND state = 'pending')",
    )
    .bind(&key)
    .fetch_one(&mut *tx)
    .await?;
    if frozen || pending {
        return Ok(false);
    }
    let rows: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT commitment FROM commitments WHERE election_id = $1 AND state = 'accepted'",
    )
    .bind(&key)
    .fetch_all(&mut *tx)
    .await?;
    let depth = election.manifest().tree_depth;
    // The tree of the election's profile over the accepted C_e: the unsigned root's bytes and the real
    // leaves in tree order, without the padding. `None`: more commitments than the depth allows.
    let built = if election.is_wide() {
        let accepted: Vec<WideDigest> = digests(&rows.concat()).ok_or_else(AppError::internal)?;
        let count = accepted.len();
        MerkleTree::build_sorted(accepted, usize::from(depth))
            .ok()
            .map(|tree| {
                let draft = zkv_core::statement::wide::VotingRoot {
                    election_id: *id,
                    root: tree.root(),
                    leaf_count: u32::try_from(count).map_err(|_| AppError::internal())?,
                    tree_depth: depth,
                };
                let draft = to_canonical_bytes(&draft).map_err(|_| AppError::internal())?;
                Ok::<_, AppError>((draft, digest_bytes(&tree.leaves()[..count])))
            })
            .transpose()?
    } else {
        let accepted: Vec<Digest> = digests(&rows.concat()).ok_or_else(AppError::internal)?;
        let count = accepted.len();
        MerkleTree::build_sorted(accepted, usize::from(depth))
            .ok()
            .map(|tree| {
                let draft = VotingRoot {
                    election_id: *id,
                    root: tree.root(),
                    leaf_count: u32::try_from(count).map_err(|_| AppError::internal())?,
                    tree_depth: depth,
                };
                let draft = to_canonical_bytes(&draft).map_err(|_| AppError::internal())?;
                Ok::<_, AppError>((draft, digest_bytes(&tree.leaves()[..count])))
            })
            .transpose()?
    };
    let Some((draft, leaves)) = built else {
        state.log_once(id, "the voting tree cannot be built");
        return Ok(false);
    };
    sqlx::query("INSERT INTO voting_trees (election_id, draft, leaves) VALUES ($1, $2, $3)")
        .bind(&key)
        .bind(&draft)
        .bind(&leaves)
        .execute(&mut *tx)
        .await?;
    audit::record(&mut *tx, None, Action::VotingTreeFrozen, Some(id), &[])
        .await
        .map_err(db_error)?;
    tx.commit().await?;
    state.log(&format!(
        "election {}: voting tree frozen; waiting for the administration's signature",
        id.to_hex()
    ));
    Ok(true)
}

async fn open_voting(state: &AppState, now: u64) -> AppResult<usize> {
    let mut tx = state.pool.begin().await?;
    let opened: Vec<Vec<u8>> = sqlx::query_scalar(
        "UPDATE elections SET phase = 'voting' \
         WHERE phase = 'preparation' AND voting_root IS NOT NULL AND voting_start <= $1 \
         RETURNING election_id",
    )
    .bind(db_time(now))
    .fetch_all(&mut *tx)
    .await?;
    let opened = opened
        .iter()
        .map(|id| ElectionId::from_bytes(id).map_err(|_| AppError::internal()))
        .collect::<AppResult<Vec<_>>>()?;
    for id in &opened {
        record_phase(&mut tx, id, ElectionPhase::Voting).await?;
    }
    tx.commit().await?;
    for id in &opened {
        state.log(&format!("election {}: voting opened", id.to_hex()));
    }
    Ok(opened.len())
}

async fn close_elections(state: &AppState, now: u64) -> AppResult<usize> {
    let due = due(
        state,
        "SELECT election_id FROM elections e WHERE phase = 'voting' AND voting_end <= $1 \
         AND NOT EXISTS (SELECT 1 FROM ballots b \
                         WHERE b.election_id = e.election_id AND b.state = 'pending')",
        now,
    )
    .await?;
    let mut done = 0;
    for id in due {
        if close_election(state, &id).await? {
            done += 1;
        }
    }
    Ok(done)
}

/// Closes one election: phase `counting`, rejected proofs deleted (S5.1), every counted ballot's proof
/// and the (N_e, vote) list published on Arweave (S5.2).
///
/// The ballot proofs are inserted in N_e order, never in the order they were cast (`seq`): the rows'
/// ids and the upload order must not tell when someone voted (docs/decisions.md, "Faz 8").
async fn close_election(state: &AppState, id: &ElectionId) -> AppResult<bool> {
    let mut tx = state.pool.begin().await?;
    let election = store::require(&mut *tx, id, Lock::Update).await?;
    let key = election.key();
    let pending: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ballots WHERE election_id = $1 AND state = 'pending')",
    )
    .bind(&key)
    .fetch_one(&mut *tx)
    .await?;
    if election.phase != ElectionPhase::Voting || pending {
        return Ok(false);
    }
    sqlx::query("UPDATE elections SET phase = 'counting' WHERE election_id = $1")
        .bind(&key)
        .execute(&mut *tx)
        .await?;
    record_phase(&mut tx, id, ElectionPhase::Counting).await?;
    for sql in [
        "UPDATE commitments SET proof = NULL WHERE election_id = $1 AND state = 'rejected'",
        "UPDATE ballots SET proof = NULL WHERE election_id = $1 AND state = 'rejected'",
    ] {
        sqlx::query(sql).bind(&key).execute(&mut *tx).await?;
    }
    // (N_e, vote, row) of every counted ballot, sorted by N_e in Rust: the database orders bytea byte by
    // byte, which is not the digest order of the list.
    let rows: Vec<(Vec<u8>, i32, i64)> = sqlx::query_as(
        "SELECT nullifier, vote, seq FROM ballots \
         WHERE election_id = $1 AND state NOT IN ('pending', 'rejected')",
    )
    .bind(&key)
    .fetch_all(&mut *tx)
    .await?;
    if election.is_wide() {
        let count = publish_counted_wide(&mut tx, id, rows).await?;
        tx.commit().await?;
        state.log(&format!(
            "election {}: closed; {count} counted ballots queued for Arweave",
            id.to_hex()
        ));
        return Ok(true);
    }
    let mut counted = rows
        .into_iter()
        .map(|(n, vote, seq)| {
            let nullifier = Digest::from_bytes(&n).map(Nullifier).ok()?;
            Some((nullifier, Vote(u32::try_from(vote).ok()?), seq))
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(AppError::internal)?;
    counted.sort_by_key(|c| c.0);
    for (nullifier, vote, seq) in &counted {
        // One proof at a time: an election's proofs together can be large.
        let proof: Vec<u8> = sqlx::query_scalar("SELECT proof FROM ballots WHERE seq = $1")
            .bind(seq)
            .fetch_one(&mut *tx)
            .await?;
        let item = BallotProofItem {
            v: API_VERSION,
            election_id: *id,
            nullifier: *nullifier,
            vote: *vote,
            proof: ProofBytes(proof),
        };
        arweave::publish(
            &mut tx,
            id,
            Kind::BallotProof,
            Part::Ballot(*nullifier),
            &item.to_bytes(),
        )
        .await
        .map_err(db_error)?;
    }
    let entries = counted
        .iter()
        .map(|(nullifier, vote, _)| BallotEntry {
            nullifier: *nullifier,
            vote: *vote,
        })
        .collect();
    let list = BallotList::new(*id, entries).map_err(|_| AppError::internal())?;
    arweave::publish(&mut tx, id, Kind::BallotList, Part::Only, &list.to_bytes())
        .await
        .map_err(db_error)?;
    tx.commit().await?;
    state.log(&format!(
        "election {}: closed; {} counted ballots queued for Arweave",
        id.to_hex(),
        counted.len()
    ));
    Ok(true)
}

/// The closing of a BabyBear⁸ election, as for the other profile: every counted ballot's proof (wide N_e,
/// BabyBear⁸ proof) and the ballot list, sorted by N_e, queued for Arweave in the closing transaction.
/// Returns how many ballots were counted.
async fn publish_counted_wide(
    tx: &mut sqlx::PgConnection,
    id: &ElectionId,
    rows: Vec<(Vec<u8>, i32, i64)>,
) -> AppResult<usize> {
    use zkv_core::derive::wide::Nullifier as WideNullifier;
    let mut counted = rows
        .into_iter()
        .map(|(n, vote, seq)| {
            let nullifier = WideDigest::from_bytes(&n).map(WideNullifier).ok()?;
            Some((nullifier, Vote(u32::try_from(vote).ok()?), seq))
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(AppError::internal)?;
    counted.sort_by_key(|c| c.0);
    for (nullifier, vote, seq) in &counted {
        // One proof at a time: an election's proofs together can be large.
        let proof: Vec<u8> = sqlx::query_scalar("SELECT proof FROM ballots WHERE seq = $1")
            .bind(seq)
            .fetch_one(&mut *tx)
            .await?;
        let item = wide::BallotProofItem {
            v: API_VERSION,
            election_id: *id,
            nullifier: *nullifier,
            vote: *vote,
            proof: ProofBytes(proof),
        };
        arweave::publish(
            tx,
            id,
            Kind::BallotProof,
            Part::BallotWide(*nullifier),
            &item.to_bytes(),
        )
        .await
        .map_err(db_error)?;
    }
    let entries = counted
        .iter()
        .map(|(nullifier, vote, _)| wide::BallotEntry {
            nullifier: *nullifier,
            vote: *vote,
        })
        .collect();
    let list = wide::BallotList::new(*id, entries).map_err(|_| AppError::internal())?;
    arweave::publish(tx, id, Kind::BallotList, Part::Only, &list.to_bytes())
        .await
        .map_err(db_error)?;
    Ok(counted.len())
}

/// Elections ready for aggregation: counting, every ballot proof and the list on Arweave (so a full
/// recount is possible before the result is signed), no result yet and no `aggregate` job (a job that
/// failed for good stays in the table for the admin panel and is not queued again). `$1`: one election,
/// or NULL for all.
const AGGREGATION_DUE: &str = "SELECT election_id FROM elections e WHERE phase = 'counting' \
     AND ($1::bytea IS NULL OR e.election_id = $1) \
     AND NOT EXISTS (SELECT 1 FROM results r WHERE r.election_id = e.election_id) \
     AND EXISTS (SELECT 1 FROM arweave_items a \
                 WHERE a.election_id = e.election_id AND a.kind = 'ballot-list') \
     AND NOT EXISTS (SELECT 1 FROM arweave_items a WHERE a.election_id = e.election_id \
                     AND a.kind IN ('ballot-proof', 'ballot-list') AND a.index_id IS NULL) \
     AND NOT EXISTS (SELECT 1 FROM jobs j WHERE j.kind = 'aggregate' \
                     AND j.payload->>'election_id' = encode(e.election_id, 'hex'))";

async fn queue_aggregations(state: &AppState) -> AppResult<usize> {
    let due: Vec<Vec<u8>> = sqlx::query_scalar(AGGREGATION_DUE)
        .bind(None::<Vec<u8>>)
        .fetch_all(&state.pool)
        .await?;
    let mut done = 0;
    for key in due {
        let id = ElectionId::from_bytes(&key).map_err(|_| AppError::internal())?;
        let mut tx = state.pool.begin().await?;
        store::require(&mut *tx, &id, Lock::Update).await?;
        // Checked again under the lock, so two server processes queue one job.
        let still_due: Option<Vec<u8>> = sqlx::query_scalar(AGGREGATION_DUE)
            .bind(&key)
            .fetch_optional(&mut *tx)
            .await?;
        if still_due.is_none() {
            continue;
        }
        zkv_db::enqueue(
            &mut *tx,
            zkv_db::JobKind::Aggregate,
            &ElectionJob {
                election_id: id.to_hex(),
            },
        )
        .await
        .map_err(db_error)?;
        tx.commit().await?;
        state.log(&format!(
            "election {}: every ballot is on Arweave; aggregation queued",
            id.to_hex()
        ));
        done += 1;
    }
    Ok(done)
}

/// Elections that are done: the administration signed the result, the `chain_write` job recorded it on
/// Ethereum and published the aggregate proof, and every item of the election is on Arweave. `$1`: one
/// election, or NULL for all.
const FINAL_DUE: &str = "SELECT election_id FROM elections e WHERE phase = 'counting' \
     AND ($1::bytea IS NULL OR e.election_id = $1) \
     AND EXISTS (SELECT 1 FROM results r WHERE r.election_id = e.election_id \
                 AND r.signed_result IS NOT NULL AND r.chain_done) \
     AND EXISTS (SELECT 1 FROM arweave_items a \
                 WHERE a.election_id = e.election_id AND a.kind = 'aggregate-proof') \
     AND NOT EXISTS (SELECT 1 FROM arweave_items a \
                     WHERE a.election_id = e.election_id AND a.index_id IS NULL)";

async fn finalize_elections(state: &AppState) -> AppResult<usize> {
    let due: Vec<Vec<u8>> = sqlx::query_scalar(FINAL_DUE)
        .bind(None::<Vec<u8>>)
        .fetch_all(&state.pool)
        .await?;
    let mut done = 0;
    for key in due {
        let id = ElectionId::from_bytes(&key).map_err(|_| AppError::internal())?;
        let mut tx = state.pool.begin().await?;
        store::require(&mut *tx, &id, Lock::Update).await?;
        let still_due: Option<Vec<u8>> = sqlx::query_scalar(FINAL_DUE)
            .bind(&key)
            .fetch_optional(&mut *tx)
            .await?;
        if still_due.is_none() {
            continue;
        }
        sqlx::query("UPDATE elections SET phase = 'final' WHERE election_id = $1")
            .bind(&key)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE ballots SET state = 'final' WHERE election_id = $1 AND state = 'grouped'",
        )
        .bind(&key)
        .execute(&mut *tx)
        .await?;
        record_phase(&mut tx, &id, ElectionPhase::Final).await?;
        tx.commit().await?;
        state.log(&format!(
            "election {}: final (result on Ethereum and Arweave)",
            id.to_hex()
        ));
        done += 1;
    }
    Ok(done)
}
