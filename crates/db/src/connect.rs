// SPDX-License-Identifier: MIT OR Apache-2.0

//! Connecting to the two databases.
//!
//! Everything comes from the configuration (`crates/config`): the port, the database names and the PATH
//! of each role's password file. The password is read from that file (which must be `chmod 600`) and
//! handed straight to the driver; it never appears in a log, an error or a command line.
//!
//! PostgreSQL listens on 127.0.0.1 only, so connections are plain TCP on the loopback interface (no TLS);
//! the password is checked with SCRAM-SHA-256, so it never crosses the socket either.
//!
//! Schemas: the services work in the schema named by `VOTING_DB_SCHEMA` / `EDEVLET_DB_SCHEMA`
//! (`public` by default). The end-to-end test (`.env.e2e`) sets both to `e2e`, so a full test election
//! never touches the development data in `public`, and resetting it ([`reset_schema`]) drops only its
//! own schema.

use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgSslMode};
use sqlx::{Connection, PgConnection, PgPool};
use zkv_config::Config;

use crate::{Error, Result};

/// The two databases, and the role that owns each.
///
/// The role names are fixed: `deploy/postgres/init/01-init.sh` creates exactly these two roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Database {
    /// Voting services (voting server, verifier worker, aggregator, admin API, arweave-writer).
    Voting,
    /// The e-Devlet mock only.
    Edevlet,
}

impl Database {
    /// PostgreSQL role (user name) that owns this database.
    pub const fn role(self) -> &'static str {
        match self {
            Self::Voting => "voting",
            Self::Edevlet => "edevlet",
        }
    }

    /// Configuration key holding the database's name.
    const fn name_key(self) -> &'static str {
        match self {
            Self::Voting => "VOTING_DB_NAME",
            Self::Edevlet => "EDEVLET_DB_NAME",
        }
    }

    /// Configuration key holding the path of the role's password file.
    const fn password_key(self) -> &'static str {
        match self {
            Self::Voting => "VOTING_DB_PASSWORD_FILE",
            Self::Edevlet => "EDEVLET_DB_PASSWORD_FILE",
        }
    }

    /// Configuration key holding the schema the services work in.
    const fn schema_key(self) -> &'static str {
        match self {
            Self::Voting => "VOTING_DB_SCHEMA",
            Self::Edevlet => "EDEVLET_DB_SCHEMA",
        }
    }
}

/// The schema the services use in `db`: `public` when the key is unset.
///
/// A schema name is pasted into SQL (there are no bind parameters for names), so only plain identifiers
/// are accepted: 1 to 63 characters of `a-z`, `0-9`, `_`.
pub fn configured_schema(config: &Config, db: Database) -> Result<String> {
    let name = config.get(db.schema_key()).unwrap_or("public");
    if !is_plain_identifier(name) {
        return Err(Error::Invalid(
            "database schema name is not a plain identifier (a-z, 0-9, _)",
        ));
    }
    Ok(name.to_owned())
}

/// 1 to 63 characters (PostgreSQL's name limit) of `a-z`, `0-9`, `_`.
pub(crate) fn is_plain_identifier(name: &str) -> bool {
    (1..=63).contains(&name.len())
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

/// `<verb> "<schema>" <rest>` for a checked identifier. sqlx refuses a dynamic string unless it is
/// wrapped in `AssertSqlSafe`, which records that it was checked.
pub(crate) fn schema_statement(
    verb: &str,
    schema: &str,
    rest: &str,
) -> Result<sqlx::AssertSqlSafe<String>> {
    if !is_plain_identifier(schema) {
        return Err(Error::Invalid("schema name is not a plain identifier"));
    }
    Ok(sqlx::AssertSqlSafe(format!("{verb} \"{schema}\" {rest}")))
}

/// Connection options for logging in as `role` to the database `target`.
///
/// Services always use `role == target` ([`connect`]); the access tests use a different `target` to show
/// that the login is refused.
///
/// Note: `PgConnectOptions`'s `Debug` output includes the password, so these options are never printed
/// and are not part of the public API.
pub(crate) fn connect_options(
    config: &Config,
    role: Database,
    target: Database,
) -> Result<PgConnectOptions> {
    // Read the role's password file (the config loader refuses files readable by group or others).
    let key = role.password_key();
    let bytes = config.read_secret_file(key)?;
    let password = std::str::from_utf8(&bytes)
        .map_err(|_| Error::Invalid("database password file is not UTF-8"))?;
    // `make keys-dev` writes no newline, but a file edited by hand usually ends with one.
    let password = password.trim_end_matches(['\n', '\r']);
    if password.is_empty() {
        return Err(Error::Invalid("database password file is empty"));
    }

    // `new_without_pgpass` skips ~/.pgpass, so only the configured password file is ever used.
    Ok(PgConnectOptions::new_without_pgpass()
        .host("127.0.0.1")
        .port(config.port("POSTGRES_PORT")?)
        .username(role.role())
        .password(password)
        .database(config.require(target.name_key())?)
        // Loopback only (see the module comment); the driver is built without TLS support.
        .ssl_mode(PgSslMode::Disable)
        // Shown in pg_stat_activity: which program holds a connection.
        .application_name("zk-pqc-voting"))
}

/// Opens a connection pool to `db`, logged in as its owner role, working in the configured schema
/// ([`configured_schema`]).
///
/// A schema other than `public` is created first when missing (the owner role may create schemas in
/// its own database), and every pooled connection's `search_path` is set to it: unqualified table
/// names (all of ours) resolve there, and the migrations create their tables there.
///
/// `max_connections` should cover the jobs a process runs at once: a running job holds one connection
/// for its whole duration (see [`crate::queue`]), and a [`crate::Waiter`] holds one more.
pub async fn connect(config: &Config, db: Database, max_connections: u32) -> Result<PgPool> {
    let schema = configured_schema(config, db)?;
    let mut options = connect_options(config, db, db)?;
    if schema != "public" {
        let mut conn = PgConnection::connect_with(&options).await?;
        sqlx::query(schema_statement(
            "CREATE SCHEMA IF NOT EXISTS",
            &schema,
            "",
        )?)
        .execute(&mut conn)
        .await?;
        conn.close().await?;
        options = options.options([("search_path", schema.as_str())]);
    }
    Ok(PgPoolOptions::new()
        .max_connections(max_connections)
        .connect_with(options)
        .await?)
}

/// Drops the configured schema of `db` with everything in it, creates it again and applies the
/// migrations: a clean database for the end-to-end test.
///
/// Refused for `public` (the development data) and unless `APP_ENV=dev`.
pub async fn reset_schema(config: &Config, db: Database) -> Result<()> {
    if config.get("APP_ENV") != Some("dev") {
        return Err(Error::Invalid("reset-schema runs only with APP_ENV=dev"));
    }
    let schema = configured_schema(config, db)?;
    if schema == "public" {
        return Err(Error::Invalid(
            "reset-schema refuses the public schema; set VOTING_DB_SCHEMA / EDEVLET_DB_SCHEMA (ZKV_CONFIG=e2e)",
        ));
    }
    let mut conn = PgConnection::connect_with(&connect_options(config, db, db)?).await?;
    sqlx::query(schema_statement(
        "DROP SCHEMA IF EXISTS",
        &schema,
        "CASCADE",
    )?)
    .execute(&mut conn)
    .await?;
    conn.close().await?;
    let pool = connect(config, db, 2).await?;
    crate::migrate(&pool, db).await?;
    pool.close().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A configuration read from a temporary `.env.example` holding `text` (no `.env` beside it).
    fn config(tag: &str, text: &str) -> Config {
        let dir = std::env::temp_dir().join(format!("zkv-db-schema-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".env.example"), text).unwrap();
        let cfg = zkv_config::load_with(&dir, false).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        cfg
    }

    #[test]
    fn schema_defaults_to_public_and_must_be_a_plain_identifier() {
        let cfg = config("default", "APP_ENV=dev\n");
        assert_eq!(configured_schema(&cfg, Database::Voting).unwrap(), "public");
        let cfg = config("e2e", "VOTING_DB_SCHEMA=e2e\nEDEVLET_DB_SCHEMA=e2e\n");
        assert_eq!(configured_schema(&cfg, Database::Voting).unwrap(), "e2e");
        assert_eq!(configured_schema(&cfg, Database::Edevlet).unwrap(), "e2e");
        // Quotes, upper case, separators and over-long names would need quoting rules: refused.
        for bad in ["e2e\"; DROP", "E2E", "e2e-x", "a.b", &"a".repeat(64)] {
            let cfg = config("bad", &format!("VOTING_DB_SCHEMA='{bad}'\n"));
            assert!(configured_schema(&cfg, Database::Voting).is_err(), "{bad}");
        }
    }

    // The refusals come before any connection: no database is needed.
    #[tokio::test]
    async fn reset_refuses_public_and_non_dev() {
        let cfg = config("public", "APP_ENV=dev\nVOTING_DB_SCHEMA=public\n");
        let e = reset_schema(&cfg, Database::Voting).await.unwrap_err();
        assert!(e.to_string().contains("refuses the public schema"), "{e}");
        let cfg = config("unset", "APP_ENV=dev\n");
        assert!(reset_schema(&cfg, Database::Voting).await.is_err());
        let cfg = config("ci", "APP_ENV=ci\nVOTING_DB_SCHEMA=e2e\n");
        let e = reset_schema(&cfg, Database::Voting).await.unwrap_err();
        assert!(e.to_string().contains("APP_ENV=dev"), "{e}");
    }
}
