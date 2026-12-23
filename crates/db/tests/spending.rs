// SPDX-License-Identifier: MIT OR Apache-2.0

//! What an election spent (migration 0009, `zk_pqc_voting_db::spending`; docs/decisions.md, "Faz 12",
//! "Harcamaların kaydı"): Ethereum fees and Arweave credits are recorded once, read back exactly (amounts
//! beyond a bigint too), and the database refuses rows that break the rules. And what an election may spend on
//! Sepolia (migration 0010; "Sepolia harcama sınırı"): an approval counts once, for the limit that was shown, and
//! puts the stopped write back into the queue.

mod common;

use common::{
    CHECK_VIOLATION, FOREIGN_KEY_VIOLATION, add_election, assert_sql_state, db_sql_state, digest,
    election_id, test_db,
};
use sqlx::PgPool;
use zk_pqc_voting_db::spending::{
    AT_LIMIT, ChainTx, Limit, Uploads, allow_more, election_spending, limit, limit_or,
    record_chain_tx, wait_at_limit, waiting_at_limit,
};
use zk_pqc_voting_db::{Database, JobKind, enqueue, take};

const GWEI: u128 = 1_000_000_000;

fn tx(n: u8, kind: &str, gas_used: u64, gas_price_wei: u128) -> ChainTx {
    let mut tx_hash = [0u8; 32];
    tx_hash[0] = n;
    ChainTx {
        profile: "anvil".into(),
        kind: kind.into(),
        tx_hash,
        gas_used,
        gas_price_wei,
        fee_wei: u128::from(gas_used) * gas_price_wei,
    }
}

/// An `arweave_items` row of `kind`; uploaded with `cost` = (bytes, winc) when given, or uploaded before
/// costs were recorded when `uploaded` and no cost, or still waiting.
async fn item(
    pool: &PgPool,
    e: &[u8],
    kind: &str,
    n: u8,
    uploaded: bool,
    cost: Option<(i64, &str)>,
) {
    let proof_id = (kind == "ballot-proof").then(|| digest(n));
    let index = uploaded.then(|| format!("{}{}", "a".repeat(42), n % 10));
    sqlx::query(
        "INSERT INTO arweave_items (election_id, kind, proof_id, payload, sha256, index_id, chunk_ids, \
                                    uploaded_bytes, credits_winc) \
         VALUES ($1, $2, $3, '\\x01', $4, $5, CASE WHEN $5 IS NULL THEN NULL ELSE ARRAY[$5] END, $6, $7::numeric)",
    )
    .bind(e)
    .bind(kind)
    .bind(proof_id)
    .bind(digest(n))
    .bind(index)
    .bind(cost.map(|c| c.0))
    .bind(cost.map(|c| c.1))
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn chain_transactions_are_recorded_once_and_read_back_exactly() {
    let t = test_db(Database::Voting).await;
    let e = election_id(1);
    add_election(&t.pool, &e).await;

    let register = tx(1, "register", 120_000, 3 * GWEI);
    // 10 ETH in one fee: more than a bigint holds (9.2 ETH).
    let big = tx(2, "sstore2_write", 5_000_000, 2_000 * GWEI);
    assert!(big.fee_wei > i64::MAX as u128);
    assert!(record_chain_tx(&t.pool, &e, &register).await.unwrap());
    assert!(record_chain_tx(&t.pool, &e, &big).await.unwrap());
    // The same receipt again: nothing new.
    assert!(!record_chain_tx(&t.pool, &e, &register).await.unwrap());

    let s = election_spending(&t.pool, &e).await.unwrap();
    assert_eq!(s.transactions, vec![register.clone(), big.clone()]);
    assert_eq!(s.gas(), 5_120_000);
    assert_eq!(s.fee_wei(), register.fee_wei + big.fee_wei);
    // Another election's spending is its own.
    let other = election_id(2);
    add_election(&t.pool, &other).await;
    assert_eq!(
        election_spending(&t.pool, &other).await.unwrap().fee_wei(),
        0
    );
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn chain_transactions_that_break_the_rules_are_refused() {
    let t = test_db(Database::Voting).await;
    let e = election_id(1);
    add_election(&t.pool, &e).await;

    // A fee that is not gas × price: refused before the database.
    let mut wrong = tx(1, "register", 21_000, GWEI);
    wrong.fee_wei += 1;
    assert!(record_chain_tx(&t.pool, &e, &wrong).await.is_err());
    // An election this database does not have (the owner's command against another database).
    let err = record_chain_tx(&t.pool, &election_id(9), &tx(2, "register", 21_000, GWEI))
        .await
        .unwrap_err();
    assert_eq!(db_sql_state(&err).as_deref(), Some(FOREIGN_KEY_VIOLATION));
    // A profile that is not a chain (the preview's local fork is never recorded).
    let mut fork = tx(3, "register", 21_000, GWEI);
    fork.profile = "anvil-fork".into();
    let err = record_chain_tx(&t.pool, &e, &fork).await.unwrap_err();
    assert_eq!(db_sql_state(&err).as_deref(), Some(CHECK_VIOLATION));
    // The database checks the fee itself too.
    assert_sql_state(
        sqlx::query(
            "INSERT INTO chain_transactions (election_id, profile, kind, tx_hash, gas_used, gas_price_wei, fee_wei) \
             VALUES ($1, 'anvil', 'register', $2, 21000, 1, 1)",
        )
        .bind(&e)
        .bind(digest(4))
        .execute(&t.pool)
        .await,
        CHECK_VIOLATION,
    );
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn arweave_costs_are_summed_by_kind() {
    let t = test_db(Database::Voting).await;
    let e = election_id(1);
    add_election(&t.pool, &e).await;

    item(&t.pool, &e, "manifest", 1, true, Some((2_000, "0"))).await;
    // 2 × 10¹⁹ winc: beyond a bigint as well.
    item(
        &t.pool,
        &e,
        "ballot-proof",
        2,
        true,
        Some((150_000, "20000000000000000000")),
    )
    .await;
    item(&t.pool, &e, "ballot-proof", 3, true, Some((150_000, "30"))).await;
    item(&t.pool, &e, "ballot-proof", 4, true, None).await; // before migration 0009
    item(&t.pool, &e, "ballot-proof", 5, false, None).await; // waiting

    let s = election_spending(&t.pool, &e).await.unwrap();
    assert_eq!(
        s.uploads["manifest"],
        Uploads {
            items: 1,
            uploaded: 1,
            unrecorded: 0,
            bytes: 2_000,
            winc: 0
        }
    );
    assert_eq!(
        s.uploads["ballot-proof"],
        Uploads {
            items: 4,
            uploaded: 3,
            unrecorded: 1,
            bytes: 300_000,
            winc: 20_000_000_000_000_000_030
        }
    );
    assert_eq!(s.upload_bytes(), 302_000);
    assert_eq!(s.winc(), 20_000_000_000_000_000_030);

    // A cost without an upload, or bytes without credits, are refused.
    for (index, bytes, winc) in [
        (None, Some(1_i64), Some("1")),
        (Some("b".repeat(43)), Some(1), None),
    ] {
        assert_sql_state(
            sqlx::query(
                "INSERT INTO arweave_items (election_id, kind, payload, sha256, index_id, chunk_ids, \
                                            uploaded_bytes, credits_winc) \
                 VALUES ($1, 'voting-tree', '\\x01', $2, $3, CASE WHEN $3 IS NULL THEN NULL ELSE ARRAY[$3] END, \
                         $4, $5::numeric)",
            )
            .bind(&e)
            .bind(digest(9))
            .bind(index)
            .bind(bytes)
            .bind(winc)
            .execute(&t.pool)
            .await,
            CHECK_VIOLATION,
        );
    }
    t.cleanup().await.unwrap();
}

/// The stopped write of an election at its limit, as the aggregator leaves it.
async fn stopped_write(pool: &PgPool, e: &[u8], needed: u128) {
    let hex: String = e.iter().map(|b| format!("{b:02x}")).collect();
    enqueue(
        pool,
        JobKind::ChainWrite,
        &serde_json::json!({ "election_id": hex }),
    )
    .await
    .unwrap();
    let job = take(pool, &[JobKind::ChainWrite]).await.unwrap().unwrap();
    wait_at_limit(pool, e, needed).await.unwrap();
    job.stop(AT_LIMIT).await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn an_approval_raises_the_limit_once_and_requeues_the_write() {
    const STEP: u128 = 100_000_000 * GWEI; // 0.1 ETH
    let t = test_db(Database::Voting).await;
    let (e, other) = (election_id(1), election_id(2));
    add_election(&t.pool, &e).await;
    add_election(&t.pool, &other).await;
    assert_eq!(limit(&t.pool, &e).await.unwrap(), None);

    // The first write makes the row; a later one keeps the limit it finds.
    let first = limit_or(&t.pool, &e, 0).await.unwrap();
    assert_eq!(first, Limit::default());
    assert_eq!(limit_or(&t.pool, &e, STEP).await.unwrap(), first);
    limit_or(&t.pool, &other, STEP).await.unwrap();

    // Not waiting: there is nothing to approve.
    let mut conn = t.pool.acquire().await.unwrap();
    assert_eq!(allow_more(&mut conn, &e, 0, STEP).await.unwrap(), None);

    stopped_write(&t.pool, &e, 3 * STEP).await;
    stopped_write(&t.pool, &other, STEP).await;
    assert!(take(&t.pool, &JobKind::ALL).await.unwrap().is_none());
    assert_eq!(waiting_at_limit(&t.pool).await.unwrap().len(), 2);

    // Another limit than the one shown: refused, nothing changes.
    assert_eq!(allow_more(&mut conn, &e, STEP, STEP).await.unwrap(), None);
    // The right one counts; pressing the button twice does not count twice.
    assert_eq!(
        allow_more(&mut conn, &e, 0, STEP).await.unwrap(),
        Some(STEP)
    );
    assert_eq!(allow_more(&mut conn, &e, 0, STEP).await.unwrap(), None);
    assert_eq!(allow_more(&mut conn, &e, STEP, STEP).await.unwrap(), None);
    // Only this election's write runs again; the other one still waits.
    let job = take(&t.pool, &JobKind::ALL).await.unwrap().unwrap();
    assert_eq!(job.attempts(), 0);
    job.complete().await.unwrap();
    assert!(take(&t.pool, &JobKind::ALL).await.unwrap().is_none());
    assert_eq!(waiting_at_limit(&t.pool).await.unwrap(), vec![other]);

    // Only Sepolia fees count as spent.
    let mut fee = tx(1, "register", 100_000, 3 * GWEI);
    record_chain_tx(&t.pool, &e, &fee).await.unwrap();
    fee.profile = "sepolia".into();
    fee.tx_hash[0] = 2;
    record_chain_tx(&t.pool, &e, &fee).await.unwrap();
    let now = limit(&t.pool, &e).await.unwrap().unwrap();
    assert_eq!(
        now,
        Limit {
            limit_wei: STEP,
            spent_wei: fee.fee_wei,
            needed_wei: None
        }
    );
    assert_eq!(now.remaining_wei(), STEP - fee.fee_wei);
    drop(conn);
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn limits_that_break_the_rules_are_refused() {
    let t = test_db(Database::Voting).await;
    let e = election_id(1);
    add_election(&t.pool, &e).await;
    for (election, wei, state) in [
        (&e, "-1", CHECK_VIOLATION),
        (&e, "0.5", CHECK_VIOLATION),
        (&election_id(9), "1", FOREIGN_KEY_VIOLATION),
    ] {
        let refused = sqlx::query(
            "INSERT INTO spending_limits (election_id, limit_wei) VALUES ($1, $2::numeric)",
        )
        .bind(election)
        .bind(wei)
        .execute(&t.pool)
        .await;
        assert_sql_state(refused, state);
    }
    t.cleanup().await.unwrap();
}

/// The copy an item was uploaded from: only once it is uploaded, and only the one that was asked for.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn an_uploaded_item_is_read_back_by_its_name() {
    use zk_pqc_voting_db::arweave::{publish, uploaded};
    use zkv_api::publication::{Kind, Part};

    let db = test_db(Database::Voting).await;
    let e = election_id(1);
    add_election(&db.pool, &e).await;
    let id = zkv_core::ElectionId::from_bytes(&e).unwrap();
    let ballot = |n: u8| Part::Ballot(zkv_core::Secret::from_bytes([n; 32]).nullifier(&id));
    let mut conn = db.pool.acquire().await.unwrap();
    for (kind, part, bytes) in [
        (Kind::BallotList, Part::Only, b"list".as_slice()),
        (Kind::BallotProof, ballot(1), b"one"),
        (Kind::BallotProof, ballot(2), b"two"),
    ] {
        publish(&mut conn, &id, kind, part, bytes).await.unwrap();
    }
    let read = |kind, part| uploaded(&db.pool, &id, kind, part);
    assert_eq!(read(Kind::BallotList, Part::Only).await.unwrap(), None);
    sqlx::query("UPDATE arweave_items SET index_id = $1, chunk_ids = ARRAY[$1]")
        .bind("a".repeat(43))
        .execute(&db.pool)
        .await
        .unwrap();
    let list = read(Kind::BallotList, Part::Only).await.unwrap();
    assert_eq!(list.as_deref(), Some(b"list".as_slice()));
    let two = read(Kind::BallotProof, ballot(2)).await.unwrap();
    assert_eq!(two.as_deref(), Some(b"two".as_slice()));
    assert_eq!(read(Kind::BallotProof, ballot(3)).await.unwrap(), None);
}
