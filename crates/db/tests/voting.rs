// SPDX-License-Identifier: MIT OR Apache-2.0

//! Phase 5 schema rules (migration 0002) and the shared aggregate queries: a counted ballot always has a
//! valid proof and a receipt, the schedule is in order, a decision notifies the waiting request, and the
//! per-candidate tally is not available before the election closes (docs/decisions.md, "Faz 5", S5.2).

mod common;

use common::{CHECK_VIOLATION, add_election, assert_sql_state, digest, election_id, test_db};
use sqlx::PgPool;
use sqlx::postgres::PgListener;
use zk_pqc_voting_db::Database;
use zk_pqc_voting_db::voting::{turnout, unofficial_tally};

/// Inserts a ballot for `vote` in `state` (counted ones with a valid proof and a receipt).
async fn ballot(pool: &PgPool, e: &[u8], n: u8, vote: i32, state: &str, reason: Option<&str>) {
    let counted = !matches!(state, "pending" | "rejected");
    sqlx::query(
        "INSERT INTO ballots (election_id, nullifier, vote, state, reject_reason, proof_valid, receipt) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(e)
    .bind(digest(n))
    .bind(vote)
    .bind(state)
    .bind(reason)
    .bind(counted.then_some(true))
    .bind(counted.then_some(&b"receipt"[..]))
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn counted_ballots_carry_a_valid_proof_and_a_receipt() {
    let t = test_db(Database::Voting).await;
    let e = election_id(1);
    add_election(&t.pool, &e).await;
    let insert = |state: &'static str, valid: Option<bool>, receipt: Option<&'static [u8]>| {
        sqlx::query(
            "INSERT INTO ballots (election_id, nullifier, vote, state, proof_valid, receipt) \
             VALUES ($1, $2, 0, $3, $4, $5)",
        )
        .bind(e.clone())
        .bind(digest(1))
        .bind(state)
        .bind(valid)
        .bind(receipt)
    };
    // Counted without a receipt, or with a proof not (yet) known valid: refused.
    assert_sql_state(
        insert("verified", Some(true), None).execute(&t.pool).await,
        CHECK_VIOLATION,
    );
    assert_sql_state(
        insert("verified", Some(false), Some(b"r"))
            .execute(&t.pool)
            .await,
        CHECK_VIOLATION,
    );
    assert_sql_state(
        insert("verified", None, Some(b"r")).execute(&t.pool).await,
        CHECK_VIOLATION,
    );
    // A pending ballot never has a receipt.
    assert_sql_state(
        insert("pending", Some(true), Some(b"r"))
            .execute(&t.pool)
            .await,
        CHECK_VIOLATION,
    );
    // The well-formed cases.
    insert("pending", Some(true), None)
        .execute(&t.pool)
        .await
        .unwrap();
    insert("verified", Some(true), Some(b"r"))
        .execute(&t.pool)
        .await
        .unwrap();
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_schedule_is_in_order_and_the_eligibility_tree_comes_whole() {
    let t = test_db(Database::Voting).await;
    // Voting ends before it starts.
    assert_sql_state(
        sqlx::query(
            "INSERT INTO elections (election_id, manifest, registration_cutoff, preparation_start, \
             preparation_end, voting_start, voting_end) VALUES ($1, 'm', 100, 200, 300, 400, 400)",
        )
        .bind(election_id(1))
        .execute(&t.pool)
        .await,
        CHECK_VIOLATION,
    );
    let e = election_id(2);
    add_election(&t.pool, &e).await;
    // A root without its leaves (or leaves of a partial digest) is refused.
    assert_sql_state(
        sqlx::query("UPDATE elections SET eligibility_root = 'r' WHERE election_id = $1")
            .bind(&e)
            .execute(&t.pool)
            .await,
        CHECK_VIOLATION,
    );
    assert_sql_state(
        sqlx::query(
            "UPDATE elections SET eligibility_root = 'r', eligibility_leaves = $2 \
             WHERE election_id = $1",
        )
        .bind(&e)
        .bind(&[0u8; 33][..])
        .execute(&t.pool)
        .await,
        CHECK_VIOLATION,
    );
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_decision_notifies_on_commit() {
    let t = test_db(Database::Voting).await;
    let e = election_id(1);
    add_election(&t.pool, &e).await;
    let mut listener = PgListener::connect_with(&t.pool).await.unwrap();
    listener
        .listen(&format!("zkv_decided_{}", t.schema()))
        .await
        .unwrap();

    let seq: i64 = sqlx::query_scalar(
        "INSERT INTO ballots (election_id, nullifier, vote) VALUES ($1, $2, 0) RETURNING seq",
    )
    .bind(&e)
    .bind(digest(1))
    .fetch_one(&t.pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE ballots SET state = 'rejected', reject_reason = 'invalid_proof', \
         proof_valid = false WHERE seq = $1",
    )
    .bind(seq)
    .execute(&t.pool)
    .await
    .unwrap();
    let n = tokio::time::timeout(std::time::Duration::from_secs(5), listener.recv())
        .await
        .expect("a notification")
        .unwrap();
    assert_eq!(n.payload(), format!("ballots:{seq}"));
    // The listener's connection came from the pool; closing the pool waits for it.
    drop(listener);
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn turnout_any_time_tally_only_after_closing() {
    let t = test_db(Database::Voting).await;
    let e = election_id(1);
    add_election(&t.pool, &e).await;
    sqlx::query(
        "INSERT INTO commitments (election_id, commitment, permit, state) \
         VALUES ($1, $2, 'p', 'accepted'), ($1, $3, 'p', 'pending')",
    )
    .bind(&e)
    .bind(digest(1))
    .bind(digest(2))
    .execute(&t.pool)
    .await
    .unwrap();
    ballot(&t.pool, &e, 1, 0, "verified", None).await;
    ballot(&t.pool, &e, 2, 1, "stored", None).await;
    ballot(&t.pool, &e, 3, 1, "verified", None).await;
    ballot(&t.pool, &e, 4, 0, "pending", None).await;
    ballot(&t.pool, &e, 5, 0, "rejected", Some("invalid_proof")).await;
    ballot(&t.pool, &e, 3, 0, "rejected", Some("duplicate")).await;

    let turnout = turnout(&t.pool, &e).await.unwrap();
    assert_eq!(
        (turnout.commitments.accepted, turnout.commitments.pending),
        (1, 1)
    );
    assert_eq!((turnout.ballots.accepted, turnout.ballots.pending), (3, 1));
    assert_eq!(turnout.ballots.rejected["invalid_proof"], 1);
    assert_eq!(turnout.ballots.rejected["duplicate"], 1);

    // While the election is open there is no per-candidate count.
    for phase in ["registration", "preparation", "voting"] {
        sqlx::query("UPDATE elections SET phase = $2 WHERE election_id = $1")
            .bind(&e)
            .bind(phase)
            .execute(&t.pool)
            .await
            .unwrap();
        assert_eq!(unofficial_tally(&t.pool, &e, 3).await.unwrap(), None);
    }
    sqlx::query("UPDATE elections SET phase = 'counting' WHERE election_id = $1")
        .bind(&e)
        .execute(&t.pool)
        .await
        .unwrap();
    // Only counted ballots: the pending, invalid and duplicate ones are left out.
    assert_eq!(
        unofficial_tally(&t.pool, &e, 3).await.unwrap(),
        Some(vec![1, 2, 0])
    );
    assert_eq!(
        unofficial_tally(&t.pool, &election_id(9), 3).await.unwrap(),
        None
    );
    t.cleanup().await.unwrap();
}
