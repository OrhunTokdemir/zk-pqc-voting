// SPDX-License-Identifier: MIT OR Apache-2.0

//! Helpers shared by the database tests. Every test here needs the PostgreSQL of `make db-up` and is
//! `#[ignore]`d so that a plain `cargo test` works without it; `make test-db` runs them.

#![allow(dead_code)] // each test file uses a different subset

use sqlx::PgPool;
use zk_pqc_voting_db::Database;
use zk_pqc_voting_db::testing::TestDb;

/// Message for `expect` when the database cannot be reached.
pub const NEEDS_DB: &str = "PostgreSQL is not reachable: run `make db-up` (or use `make test-db`)";

/// SQLSTATE codes the tests expect (PostgreSQL appendix A).
pub const UNIQUE_VIOLATION: &str = "23505";
pub const FOREIGN_KEY_VIOLATION: &str = "23503";
pub const CHECK_VIOLATION: &str = "23514";
pub const INSUFFICIENT_PRIVILEGE: &str = "42501";

/// A fresh migrated schema in `db`.
pub async fn test_db(db: Database) -> TestDb {
    TestDb::new(db).await.expect(NEEDS_DB)
}

/// The SQLSTATE of a database error, if it is one.
pub fn sql_state(err: &sqlx::Error) -> Option<String> {
    match err {
        sqlx::Error::Database(e) => e.code().map(|c| c.into_owned()),
        _ => None,
    }
}

/// Same, for this crate's error type.
pub fn db_sql_state(err: &zk_pqc_voting_db::Error) -> Option<String> {
    match err {
        zk_pqc_voting_db::Error::Sqlx(e) => sql_state(e),
        _ => None,
    }
}

/// Asserts that `result` failed with SQLSTATE `code`.
#[track_caller]
pub fn assert_sql_state<T: std::fmt::Debug>(result: Result<T, sqlx::Error>, code: &str) {
    match result {
        Ok(v) => panic!("expected SQLSTATE {code}, but the statement succeeded ({v:?})"),
        Err(e) => assert_eq!(
            sql_state(&e).as_deref(),
            Some(code),
            "unexpected error: {e}"
        ),
    }
}

/// A well-formed 28-byte election id; `n` tells test ids apart.
pub fn election_id(n: u8) -> Vec<u8> {
    let mut id = vec![0u8; 28];
    id[0] = n;
    id
}

/// A well-formed 32-byte digest (C_e, N_e, K, ...); `n` tells test values apart.
pub fn digest(n: u8) -> Vec<u8> {
    let mut d = vec![0u8; 32];
    d[0] = n;
    d
}

/// Inserts an election row: binds the id ($1) and the manifest bytes ($2); the schedule is in order
/// (Unix seconds). A constant string: sqlx refuses SQL built at run time.
pub const INSERT_ELECTION: &str = "INSERT INTO elections (election_id, manifest, registration_cutoff, \
     preparation_start, preparation_end, voting_start, voting_end) \
     VALUES ($1, $2, 100, 200, 300, 400, 500)";

/// Inserts an election row (the manifest bytes and the schedule do not matter to these tests).
pub async fn add_election(pool: &PgPool, id: &[u8]) {
    sqlx::query(INSERT_ELECTION)
        .bind(id)
        .bind(&b"manifest"[..])
        .execute(pool)
        .await
        .unwrap();
}
