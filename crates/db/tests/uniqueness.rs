// SPDX-License-Identifier: MIT OR Apache-2.0

//! Uniqueness and validity rules the database enforces on its own, behind the services' checks:
//! a C_e is accepted once per election, an N_e is counted once per election, a voter has one active K,
//! only TEST- identities exist in the mock, an Arweave item exists once.

mod common;

use common::{
    CHECK_VIOLATION, FOREIGN_KEY_VIOLATION, UNIQUE_VIOLATION, add_election, assert_sql_state,
    digest, election_id, test_db,
};
use sqlx::PgPool;
use zk_pqc_voting_db::Database;

/// Inserts a commitment in `state` (with a reason when rejected) and returns its id.
async fn add_commitment(
    pool: &PgPool,
    election: &[u8],
    commitment: &[u8],
    state: &str,
) -> Result<i64, sqlx::Error> {
    let reason = (state == "rejected").then_some("duplicate");
    sqlx::query_scalar(
        "INSERT INTO commitments (election_id, commitment, permit, state, reject_reason) \
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(election)
    .bind(commitment)
    .bind(&b"permit"[..])
    .bind(state)
    .bind(reason)
    .fetch_one(pool)
    .await
}

/// Inserts a ballot in `state` (with a reason when rejected) and returns its sequence number. A counted
/// ballot gets what the schema requires of one: a valid proof and a receipt.
async fn add_ballot(
    pool: &PgPool,
    election: &[u8],
    nullifier: &[u8],
    state: &str,
) -> Result<i64, sqlx::Error> {
    let reason = (state == "rejected").then_some("invalid_proof");
    let counted = !matches!(state, "pending" | "rejected");
    sqlx::query_scalar(
        "INSERT INTO ballots (election_id, nullifier, vote, proof, state, reject_reason, \
                              proof_valid, receipt) \
         VALUES ($1, $2, 1, $3, $4, $5, $6, $7) RETURNING seq",
    )
    .bind(election)
    .bind(nullifier)
    .bind(&b"proof"[..])
    .bind(state)
    .bind(reason)
    .bind(counted.then_some(true))
    .bind(counted.then_some(&b"receipt"[..]))
    .fetch_one(pool)
    .await
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_commitment_is_accepted_once_per_election() {
    let t = test_db(Database::Voting).await;
    let (e1, e2, c) = (election_id(1), election_id(2), digest(7));
    add_election(&t.pool, &e1).await;
    add_election(&t.pool, &e2).await;

    add_commitment(&t.pool, &e1, &c, "accepted").await.unwrap();
    // Repeats that are not accepted can be recorded (record first, decide afterwards).
    let pending = add_commitment(&t.pool, &e1, &c, "pending").await.unwrap();
    add_commitment(&t.pool, &e1, &c, "rejected").await.unwrap();
    // A second accepted copy is refused, whether inserted or promoted from pending.
    assert_sql_state(
        add_commitment(&t.pool, &e1, &c, "accepted").await,
        UNIQUE_VIOLATION,
    );
    assert_sql_state(
        sqlx::query("UPDATE commitments SET state = 'accepted' WHERE id = $1")
            .bind(pending)
            .execute(&t.pool)
            .await,
        UNIQUE_VIOLATION,
    );
    // The same value in another election is a different commitment.
    add_commitment(&t.pool, &e2, &c, "accepted").await.unwrap();
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_nullifier_is_counted_once_per_election() {
    let t = test_db(Database::Voting).await;
    let (e1, e2, n) = (election_id(1), election_id(2), digest(9));
    add_election(&t.pool, &e1).await;
    add_election(&t.pool, &e2).await;

    // Pending and rejected ballots never block: an invalid proof does not use up N_e.
    add_ballot(&t.pool, &e1, &n, "pending").await.unwrap();
    add_ballot(&t.pool, &e1, &n, "rejected").await.unwrap();
    add_ballot(&t.pool, &e1, &n, "verified").await.unwrap();
    let later = add_ballot(&t.pool, &e1, &n, "pending").await.unwrap();

    // Every counted state collides with the counted ballot already there.
    for state in ["verified", "stored", "grouped", "final"] {
        assert_sql_state(add_ballot(&t.pool, &e1, &n, state).await, UNIQUE_VIOLATION);
    }
    assert_sql_state(
        sqlx::query(
            "UPDATE ballots SET state = 'verified', proof_valid = true, receipt = 'r' \
             WHERE seq = $1",
        )
        .bind(later)
        .execute(&t.pool)
        .await,
        UNIQUE_VIOLATION,
    );
    // The later ballot can still be rejected as a duplicate.
    sqlx::query(
        "UPDATE ballots SET state = 'rejected', reject_reason = 'duplicate' WHERE seq = $1",
    )
    .bind(later)
    .execute(&t.pool)
    .await
    .unwrap();
    // Another election has its own nullifiers.
    add_ballot(&t.pool, &e2, &n, "verified").await.unwrap();
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn ballots_are_numbered_in_order_and_checked() {
    let t = test_db(Database::Voting).await;
    let e = election_id(1);
    add_election(&t.pool, &e).await;

    // Sequence numbers come from the identity sequence, increasing in insertion order.
    let a = add_ballot(&t.pool, &e, &digest(1), "pending")
        .await
        .unwrap();
    let b = add_ballot(&t.pool, &e, &digest(2), "pending")
        .await
        .unwrap();
    assert!(b > a);
    // The sequence cannot be overridden by the inserting code (GENERATED ALWAYS: SQLSTATE 428C9).
    assert_sql_state(
        sqlx::query(
            "INSERT INTO ballots (seq, election_id, nullifier, vote) VALUES (1, $1, $2, 0)",
        )
        .bind(&e)
        .bind(digest(3))
        .execute(&t.pool)
        .await,
        "428C9",
    );

    // A reason exactly when rejected.
    assert_sql_state(
        sqlx::query("INSERT INTO ballots (election_id, nullifier, vote, state) VALUES ($1, $2, 0, 'rejected')")
            .bind(&e)
            .bind(digest(4))
            .execute(&t.pool)
            .await,
        CHECK_VIOLATION,
    );
    assert_sql_state(
        sqlx::query(
            "INSERT INTO ballots (election_id, nullifier, vote, reject_reason) \
             VALUES ($1, $2, 0, 'duplicate')",
        )
        .bind(&e)
        .bind(digest(5))
        .execute(&t.pool)
        .await,
        CHECK_VIOLATION,
    );
    // Sizes and ranges.
    assert_sql_state(
        sqlx::query("INSERT INTO ballots (election_id, nullifier, vote) VALUES ($1, $2, 256)")
            .bind(&e)
            .bind(digest(6))
            .execute(&t.pool)
            .await,
        CHECK_VIOLATION,
    );
    assert_sql_state(
        sqlx::query("INSERT INTO ballots (election_id, nullifier, vote) VALUES ($1, $2, 0)")
            .bind(&e)
            .bind(&[0u8; 31][..])
            .execute(&t.pool)
            .await,
        CHECK_VIOLATION,
    );
    // A ballot for an unknown election.
    assert_sql_state(
        add_ballot(&t.pool, &election_id(99), &digest(7), "pending").await,
        FOREIGN_KEY_VIOLATION,
    );
    t.cleanup().await.unwrap();
}

/// A syntactically valid Argon2id PHC string (the database only checks the prefix).
const HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$c2FsdHNhbHQ$aGFzaGhhc2hoYXNoaGFzaA";

async fn add_credential(pool: &PgPool, identity: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO credentials (identity, password_hash, birth_date, province) \
         VALUES ($1, $2, DATE '1990-01-01', 6)",
    )
    .bind(identity)
    .bind(HASH)
    .execute(pool)
    .await
    .map(|_| ())
}

async fn register(pool: &PgPool, identity: &str, key: &[u8]) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO registrations (identity, registration_key) VALUES ($1, $2) RETURNING id",
    )
    .bind(identity)
    .bind(key)
    .fetch_one(pool)
    .await
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn only_test_identities_exist() {
    let t = test_db(Database::Edevlet).await;
    add_credential(&t.pool, "TEST-0001").await.unwrap();
    // An 11-digit national id number, or anything without the TEST- prefix, is refused.
    for identity in [
        "12345678901",
        "TEST-",
        "test-0001",
        "TEST-00 01",
        "X-TEST-0001",
    ] {
        assert_sql_state(add_credential(&t.pool, identity).await, CHECK_VIOLATION);
    }
    // Passwords are stored as Argon2id hashes only.
    assert_sql_state(
        sqlx::query(
            "INSERT INTO credentials (identity, password_hash, birth_date, province) \
             VALUES ('TEST-0002', 'plain-password', DATE '1990-01-01', 6)",
        )
        .execute(&t.pool)
        .await,
        CHECK_VIOLATION,
    );
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn one_active_registration_per_identity() {
    let t = test_db(Database::Edevlet).await;
    add_credential(&t.pool, "TEST-0001").await.unwrap();
    add_credential(&t.pool, "TEST-0002").await.unwrap();
    let (k1, k2) = (digest(1), digest(2));

    let first = register(&t.pool, "TEST-0001", &k1).await.unwrap();
    // A second active K for the same identity is refused...
    assert_sql_state(register(&t.pool, "TEST-0001", &k2).await, UNIQUE_VIOLATION);
    // ...until the old one is revoked (what re-registration does, in one transaction).
    sqlx::query("UPDATE registrations SET revoked = true WHERE id = $1")
        .bind(first)
        .execute(&t.pool)
        .await
        .unwrap();
    register(&t.pool, "TEST-0001", &k2).await.unwrap();
    // A K is never registered twice, not even after revocation or for someone else.
    assert_sql_state(register(&t.pool, "TEST-0002", &k1).await, UNIQUE_VIOLATION);
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_permit_is_stored_once_per_commitment() {
    let t = test_db(Database::Edevlet).await;
    let (e, c) = (election_id(1), digest(5));
    let add_permit = || {
        sqlx::query("INSERT INTO approvals (election_id, commitment, permit) VALUES ($1, $2, $3)")
            .bind(&e)
            .bind(&c)
            .bind(&b"signed permit"[..])
            .execute(&t.pool)
    };
    // No permit before the election's eligibility tree exists.
    assert_sql_state(add_permit().await, FOREIGN_KEY_VIOLATION);

    // No tree for an election e-Devlet was never asked about.
    let add_tree = || {
        sqlx::query(
            "INSERT INTO eligibility_trees (election_id, signed_root, leaf_count, tree_depth, leaves) \
             VALUES ($1, $2, 1, 10, $3)",
        )
        .bind(&e)
        .bind(&b"root"[..])
        .bind(digest(1))
        .execute(&t.pool)
    };
    assert_sql_state(add_tree().await, FOREIGN_KEY_VIOLATION);
    sqlx::query(
        "INSERT INTO elections (election_id, signed_manifest, registration_cutoff) VALUES ($1, $2, 0)",
    )
    .bind(&e)
    .bind(&b"signed manifest"[..])
    .execute(&t.pool)
    .await
    .unwrap();

    // The tree's leaf bytes must match its leaf count (here: one leaf of 32 bytes, not two).
    assert_sql_state(
        sqlx::query(
            "INSERT INTO eligibility_trees (election_id, signed_root, leaf_count, tree_depth, leaves) \
             VALUES ($1, $2, 2, 10, $3)",
        )
        .bind(&e)
        .bind(&b"root"[..])
        .bind(digest(1))
        .execute(&t.pool)
        .await,
        CHECK_VIOLATION,
    );
    add_tree().await.unwrap();

    add_permit().await.unwrap();
    // The same C_e gets the stored permit back; it is never stored twice.
    assert_sql_state(add_permit().await, UNIQUE_VIOLATION);
    t.cleanup().await.unwrap();
}

/// Inserts an `arweave_items` row (not uploaded yet) and returns its id.
async fn add_item(
    pool: &PgPool,
    election: &[u8],
    kind: &str,
    proof_id: Option<&[u8]>,
) -> Result<i64, sqlx::Error> {
    add_item_at(pool, election, kind, proof_id, None).await
}

/// [`add_item`] with a layer proof's place.
async fn add_item_at(
    pool: &PgPool,
    election: &[u8],
    kind: &str,
    proof_id: Option<&[u8]>,
    layer: Option<&str>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO arweave_items (election_id, kind, proof_id, layer, payload, sha256) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(election)
    .bind(kind)
    .bind(proof_id)
    .bind(layer)
    .bind(&b"bytes"[..])
    .bind(digest(9))
    .fetch_one(pool)
    .await
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn an_arweave_item_exists_once() {
    let t = test_db(Database::Voting).await;
    let (e1, e2) = (election_id(1), election_id(2));
    add_election(&t.pool, &e1).await;
    add_election(&t.pool, &e2).await;

    // One manifest (or list, tree, aggregate proof) per election; another election has its own.
    add_item(&t.pool, &e1, "manifest", None).await.unwrap();
    add_item(&t.pool, &e2, "manifest", None).await.unwrap();
    assert_sql_state(
        add_item(&t.pool, &e1, "manifest", None).await,
        UNIQUE_VIOLATION,
    );
    // One ballot proof per N_e; a ballot proof needs its N_e, nothing else has one.
    let (n1, n2) = (digest(1), digest(2));
    add_item(&t.pool, &e1, "ballot-proof", Some(&n1))
        .await
        .unwrap();
    add_item(&t.pool, &e1, "ballot-proof", Some(&n2))
        .await
        .unwrap();
    assert_sql_state(
        add_item(&t.pool, &e1, "ballot-proof", Some(&n1)).await,
        UNIQUE_VIOLATION,
    );
    assert_sql_state(
        add_item(&t.pool, &e1, "ballot-proof", None).await,
        CHECK_VIOLATION,
    );
    assert_sql_state(
        add_item(&t.pool, &e1, "ballot-list", Some(&n1)).await,
        CHECK_VIOLATION,
    );
    // One layer proof per place, named as the tag is written; a layer proof needs its place, nothing else
    // has one.
    let layer = async |election: &[u8], kind: &'static str, layer: Option<&'static str>| {
        add_item_at(&t.pool, election, kind, None, layer).await
    };
    for place in ["0-0", "0-1", "1-0", "10-31"] {
        layer(&e1, "layer-proof", Some(place)).await.unwrap();
    }
    layer(&e2, "layer-proof", Some("0-0")).await.unwrap();
    assert_sql_state(
        layer(&e1, "layer-proof", Some("0-1")).await,
        UNIQUE_VIOLATION,
    );
    for (kind, place) in [
        ("layer-proof", None),
        ("aggregate-proof", Some("0-0")),
        ("layer-proof", Some("0-01")),
        ("layer-proof", Some("0")),
        ("layer-proof", Some("-1-0")),
    ] {
        assert_sql_state(layer(&e1, kind, place).await, CHECK_VIOLATION);
    }
    // Unknown kinds and items of unknown elections are refused.
    assert_sql_state(
        add_item(&t.pool, &e1, "receipt", None).await,
        CHECK_VIOLATION,
    );
    assert_sql_state(
        add_item(&t.pool, &election_id(3), "manifest", None).await,
        FOREIGN_KEY_VIOLATION,
    );
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn an_uploaded_item_records_its_ids_together_and_may_drop_its_bytes() {
    let t = test_db(Database::Voting).await;
    let e = election_id(1);
    add_election(&t.pool, &e).await;
    let id = add_item(&t.pool, &e, "ballot-list", None).await.unwrap();
    let upload = |index: Option<String>, chunks: Option<Vec<String>>, payload: bool| {
        let pool = t.pool.clone();
        async move {
            sqlx::query(
                "UPDATE arweave_items SET index_id = $2, chunk_ids = $3, \
                 payload = CASE WHEN $4 THEN payload END WHERE id = $1",
            )
            .bind(id)
            .bind(index)
            .bind(chunks)
            .bind(payload)
            .execute(&pool)
            .await
        }
    };
    let good = "A".repeat(43);
    // The bytes cannot go before the item is on Arweave.
    assert_sql_state(upload(None, None, false).await, CHECK_VIOLATION);
    // The index id and the chunk ids come together, well formed.
    assert_sql_state(
        upload(Some("x".into()), Some(vec![good.clone()]), true).await,
        CHECK_VIOLATION,
    );
    assert_sql_state(
        upload(Some(good.clone()), None, true).await,
        CHECK_VIOLATION,
    );
    assert_sql_state(
        upload(Some(good.clone()), Some(vec![]), true).await,
        CHECK_VIOLATION,
    );
    upload(Some(good.clone()), Some(vec![good.clone()]), true)
        .await
        .unwrap();
    // Once uploaded, the bytes may be cleared (the digest stays).
    upload(Some(good.clone()), Some(vec![good]), false)
        .await
        .unwrap();
    t.cleanup().await.unwrap();
}
