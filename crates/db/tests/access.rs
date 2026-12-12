// SPDX-License-Identifier: MIT OR Apache-2.0

//! Access separation: each role reaches only its own database. In particular the voting services can
//! never read the e-Devlet mock's identity <-> K table.

mod common;

use common::{INSUFFICIENT_PRIVILEGE, NEEDS_DB, db_sql_state};
use zk_pqc_voting_db::Database;
use zk_pqc_voting_db::testing::{config, connect_as};

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn each_role_reaches_only_its_own_database() {
    let config = config().unwrap();

    // Positive control: each role logs in to its own database.
    for db in [Database::Voting, Database::Edevlet] {
        let mut conn = connect_as(&config, db, db).await.expect(NEEDS_DB);
        let one: i32 = sqlx::query_scalar("SELECT 1")
            .fetch_one(&mut conn)
            .await
            .unwrap();
        assert_eq!(one, 1);
    }

    // The password is right, but the role has no CONNECT privilege on the other database:
    // PostgreSQL refuses the login with "permission denied for database" (42501).
    for (role, target) in [
        (Database::Voting, Database::Edevlet),
        (Database::Edevlet, Database::Voting),
    ] {
        let err = connect_as(&config, role, target)
            .await
            .expect_err("a role must not reach the other database");
        assert_eq!(
            db_sql_state(&err).as_deref(),
            Some(INSUFFICIENT_PRIVILEGE),
            "{role:?} -> {target:?}: {err}"
        );
    }
}

/// The same rule seen from the catalog, plus: neither role can create roles or databases, or bypass
/// privileges, so neither can grant itself access to the other database.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn roles_cannot_grant_themselves_access() {
    let config = config().unwrap();
    for (db, other) in [
        (Database::Voting, Database::Edevlet),
        (Database::Edevlet, Database::Voting),
    ] {
        let other_name = config
            .require(match other {
                Database::Voting => "VOTING_DB_NAME",
                Database::Edevlet => "EDEVLET_DB_NAME",
            })
            .unwrap()
            .to_owned();
        let mut conn = connect_as(&config, db, db).await.expect(NEEDS_DB);

        let can_connect: bool =
            sqlx::query_scalar("SELECT has_database_privilege(current_user, $1, 'CONNECT')")
                .bind(&other_name)
                .fetch_one(&mut conn)
                .await
                .unwrap();
        assert!(!can_connect, "{db:?} has CONNECT on {other:?}");

        let (superuser, create_role, create_db, bypass_rls): (bool, bool, bool, bool) =
            sqlx::query_as(
                "SELECT rolsuper, rolcreaterole, rolcreatedb, rolbypassrls \
                 FROM pg_roles WHERE rolname = current_user",
            )
            .fetch_one(&mut conn)
            .await
            .unwrap();
        assert!(
            !(superuser || create_role || create_db || bypass_rls),
            "{db:?} role has an administrative attribute"
        );
    }
}
