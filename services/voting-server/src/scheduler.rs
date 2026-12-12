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
//! | close | `voting`, voting ended, no ballot pending | → `counting`; rejected proofs deleted; ballots queued for Arweave |
//!
//! A step that fails (e-Devlet unreachable, a tree that does not verify) is logged once per election
//! and tried again at the next tick. Requests that record a commitment or a ballot hold a share lock on
//! the election row (crate::store::Lock::Share), so a freeze or a close never misses one.
//!
//! The voting tree is the accepted commitments only, sorted (`MerkleTree::build_sorted`). If the
//! administration's signature comes after the manifest's voting start, voting opens late; it still ends
//! at the manifest's voting end.

use std::sync::Arc;
use std::time::Duration;

use zkv_api::edevlet::{EligibilityTree, verify_eligibility_tree};
use zkv_core::ElectionId;
use zkv_core::codec::to_canonical_bytes;
use zkv_core::merkle::MerkleTree;
use zkv_core::statement::VotingRoot;

use crate::AppState;
use crate::arweave::{self, Item};
use crate::error::{AppError, AppResult};
use crate::store::{self, Lock, db_time, digest_bytes, digests, queue_error};

/// Time between two passes.
pub const TICK: Duration = Duration::from_secs(2);

/// What one pass did (elections per step).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pass {
    pub fetched: usize,
    pub frozen: usize,
    pub opened: usize,
    pub closed: usize,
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
    })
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
    let Ok(tree) = serde_json::from_slice::<EligibilityTree>(&body) else {
        state.log_once(id, "the eligibility tree from e-Devlet is malformed");
        return Ok(false);
    };
    if verify_eligibility_tree(&tree, &manifest.keys.e_devlet, id, manifest.tree_depth).is_err() {
        state.log_once(id, "the eligibility tree from e-Devlet does not verify");
        return Ok(false);
    }
    let root = to_canonical_bytes(&tree.root).map_err(|_| AppError::internal())?;
    let leaves: Vec<_> = tree.leaves.iter().map(|l| *l.digest()).collect();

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
    .bind(digest_bytes(&leaves))
    .execute(&mut *tx)
    .await?;
    arweave::enqueue(&mut tx, Item::EligibilityTree, id, None)
        .await
        .map_err(queue_error)?;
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
    let accepted = digests(&rows.concat()).ok_or_else(AppError::internal)?;
    let count = accepted.len();
    let depth = election.manifest().tree_depth;
    let Ok(tree) = MerkleTree::build_sorted(accepted, usize::from(depth)) else {
        state.log_once(id, "the voting tree cannot be built");
        return Ok(false);
    };
    let draft = VotingRoot {
        election_id: *id,
        root: tree.root(),
        leaf_count: u32::try_from(count).map_err(|_| AppError::internal())?,
        tree_depth: depth,
    };
    sqlx::query("INSERT INTO voting_trees (election_id, draft, leaves) VALUES ($1, $2, $3)")
        .bind(&key)
        .bind(to_canonical_bytes(&draft).map_err(|_| AppError::internal())?)
        // The real leaves in tree order, without the padding.
        .bind(digest_bytes(&tree.leaves()[..count]))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    state.log(&format!(
        "election {}: voting tree frozen; waiting for the administration's signature",
        id.to_hex()
    ));
    Ok(true)
}

async fn open_voting(state: &AppState, now: u64) -> AppResult<usize> {
    let opened: Vec<Vec<u8>> = sqlx::query_scalar(
        "UPDATE elections SET phase = 'voting' \
         WHERE phase = 'preparation' AND voting_root IS NOT NULL AND voting_start <= $1 \
         RETURNING election_id",
    )
    .bind(db_time(now))
    .fetch_all(&state.pool)
    .await?;
    for id in &opened {
        if let Ok(id) = ElectionId::from_bytes(id) {
            state.log(&format!("election {}: voting opened", id.to_hex()));
        }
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
/// and the (N_e, vote) list queued for Arweave (S5.2).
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
    if election.phase != zkv_api::voting::ElectionPhase::Voting || pending {
        return Ok(false);
    }
    sqlx::query("UPDATE elections SET phase = 'counting' WHERE election_id = $1")
        .bind(&key)
        .execute(&mut *tx)
        .await?;
    for sql in [
        "UPDATE commitments SET proof = NULL WHERE election_id = $1 AND state = 'rejected'",
        "UPDATE ballots SET proof = NULL WHERE election_id = $1 AND state = 'rejected'",
    ] {
        sqlx::query(sql).bind(&key).execute(&mut *tx).await?;
    }
    let counted: Vec<i64> = sqlx::query_scalar(
        "SELECT seq FROM ballots WHERE election_id = $1 AND state NOT IN ('pending', 'rejected') \
         ORDER BY seq",
    )
    .bind(&key)
    .fetch_all(&mut *tx)
    .await?;
    for seq in &counted {
        arweave::enqueue(&mut tx, Item::BallotProof, id, Some(*seq))
            .await
            .map_err(queue_error)?;
    }
    arweave::enqueue(&mut tx, Item::BallotList, id, None)
        .await
        .map_err(queue_error)?;
    tx.commit().await?;
    state.log(&format!(
        "election {}: closed; {} counted ballots queued for Arweave",
        id.to_hex(),
        counted.len()
    ));
    Ok(true)
}
