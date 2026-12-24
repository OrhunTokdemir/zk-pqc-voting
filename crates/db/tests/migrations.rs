// SPDX-License-Identifier: MIT OR Apache-2.0

//! The migrations apply cleanly, are idempotent, and the voting schema keeps the privacy rules:
//! timestamps only in the administration's tables, no network address columns anywhere.

mod common;

use std::collections::BTreeSet;

use common::test_db;
use sqlx::PgPool;
use zk_pqc_voting_db::{Database, migrate};

/// Tables of the current (test) schema, without sqlx's bookkeeping table.
async fn tables(pool: &PgPool) -> BTreeSet<String> {
    sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables \
         WHERE table_schema = current_schema() AND table_name <> '_sqlx_migrations'",
    )
    .fetch_all(pool)
    .await
    .unwrap()
    .into_iter()
    .collect()
}

/// `table.column` for every column of the current schema whose type is one of `types`
/// (`information_schema.columns.data_type` spelling), sqlx's bookkeeping table excluded.
async fn columns_of_type(pool: &PgPool, types: &[&str]) -> BTreeSet<String> {
    sqlx::query_scalar(
        "SELECT table_name::text || '.' || column_name::text FROM information_schema.columns \
         WHERE table_schema = current_schema() AND table_name <> '_sqlx_migrations' \
           AND data_type = ANY($1)",
    )
    .bind(types)
    .fetch_all(pool)
    .await
    .unwrap()
    .into_iter()
    .collect()
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn migrations_apply_and_running_them_again_changes_nothing() {
    for db in [Database::Voting, Database::Edevlet] {
        let t = test_db(db).await;
        let count = || async {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM _sqlx_migrations WHERE success")
                .fetch_one(&t.pool)
                .await
                .unwrap()
        };
        let expected = zk_pqc_voting_db::migrate::migrator(db).iter().count() as i64;
        assert_eq!(count().await, expected, "{db:?}: every migration recorded");

        // A second run (e.g. a service restarting) applies nothing new and does not fail.
        migrate(&t.pool, db).await.unwrap();
        assert_eq!(count().await, expected, "{db:?}: nothing applied twice");
        t.cleanup().await.unwrap();
    }
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_expected_tables_exist() {
    let t = test_db(Database::Voting).await;
    assert_eq!(
        tables(&t.pool).await,
        set(&[
            "admin_login_links",
            "admin_sessions",
            "arweave_items",
            "audit_log",
            "ballots",
            "candidates",
            "chain_transactions",
            "commitments",
            "election_draft_images",
            "election_drafts",
            "elections",
            "jobs",
            "poll_responses",
            "progress",
            "results",
            "spending_limits",
            "voting_trees",
            "wallets",
        ])
    );
    t.cleanup().await.unwrap();

    let t = test_db(Database::Edevlet).await;
    assert_eq!(
        tables(&t.pool).await,
        set(&[
            "approvals",
            "credentials",
            "elections",
            "eligibility_trees",
            "registrations",
        ])
    );
    t.cleanup().await.unwrap();
}

/// Elections whose manifest has an older format cannot be read any more: migration 0004 stops on them.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn elections_of_an_older_manifest_format_stop_the_migration() {
    let t = test_db(Database::Voting).await;
    let sql = include_str!("../migrations/voting/0004_candidate_images.sql");
    let check = sql.split("-- 2.").next().unwrap();
    for (id, format, stops) in [(1u8, 2u8, false), (2, 1, true)] {
        sqlx::query(
            "INSERT INTO elections (election_id, manifest, registration_cutoff, preparation_start, \
                                    preparation_end, voting_start, voting_end) \
             VALUES ($1, $2, 1, 1, 2, 2, 3)",
        )
        .bind([id; 28].as_slice())
        .bind([format, 7].as_slice())
        .execute(&t.pool)
        .await
        .unwrap();
        let outcome = sqlx::raw_sql(check).execute(&t.pool).await;
        match outcome {
            Err(e) if stops => assert!(e.to_string().contains("make db-reset"), "{e}"),
            other => assert!(!stops && other.is_ok(), "format {format}: {other:?}"),
        }
    }
    t.cleanup().await.unwrap();
}

/// Privacy rule: nothing in the voting database records when a voter did something. Only the
/// administration's login, draft, audit and wallet tables, and the services' own progress after closing (no voter
/// data in any of them) may have time columns.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn voting_times_only_in_admin_tables() {
    let t = test_db(Database::Voting).await;
    let time_types = [
        "timestamp with time zone",
        "timestamp without time zone",
        "date",
        "time with time zone",
        "time without time zone",
        "interval",
    ];
    assert_eq!(
        columns_of_type(&t.pool, &time_types).await,
        set(&[
            "admin_login_links.expires_at",
            "admin_sessions.created_at",
            "admin_sessions.expires_at",
            "admin_sessions.last_used_at",
            "audit_log.at",
            "election_drafts.created_at",
            "progress.at",
            "wallets.updated_at",
        ])
    );
    t.cleanup().await.unwrap();
}

/// No IP or MAC address column in either database.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn no_network_address_columns() {
    for db in [Database::Voting, Database::Edevlet] {
        let t = test_db(db).await;
        assert!(
            columns_of_type(&t.pool, &["inet", "cidr", "macaddr", "macaddr8"])
                .await
                .is_empty(),
            "{db:?}"
        );
        t.cleanup().await.unwrap();
    }
}
