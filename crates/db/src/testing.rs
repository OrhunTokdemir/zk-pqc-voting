// SPDX-License-Identifier: MIT OR Apache-2.0

//! Test support (not for production code): every test gets its own schema in the development database.
//!
//! Tests run against the PostgreSQL that `make db-up` starts (`make test-db` does that first). A
//! [`TestDb`] creates a fresh schema named `zkv_test_<pid>_<n>`, points its connections' `search_path`
//! at it and applies the migrations there. Tests running in parallel therefore never see each other's
//! rows, and the development data in `public` is never touched. [`TestDb::cleanup`] drops the schema;
//! schemas left behind by a test that panicked are removed by the next test process (see
//! [`sweep_stale_schemas`]).
//!
//! Settings and the role passwords come from the same configuration the services use
//! (`crates/config`: `.env.ci` in CI, otherwise `.env` over `.env.example`); nothing is printed.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Connection, PgConnection, PgPool};
use tokio::sync::OnceCell;
use zkv_config::Config;

use crate::connect::connect_options;
use crate::{Database, Result, migrate};

/// Every test schema's name starts with this.
pub const SCHEMA_PREFIX: &str = "zkv_test_";

/// The repository root (where `.env.example` is), found from this crate's location.
pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The configuration, loaded as the services load it.
pub fn config() -> Result<Config> {
    Ok(zkv_config::load(repo_root())?)
}

/// Opens one connection logged in as `role` to the database `target`, outside any test schema. With
/// `role != target` this is what the access tests expect to be refused.
pub async fn connect_as(config: &Config, role: Database, target: Database) -> Result<PgConnection> {
    let options = connect_options(config, role, target)?;
    Ok(PgConnection::connect_with(&options).await?)
}

/// A private schema in `db`, migrated, with a pool whose connections all use it.
pub struct TestDb {
    pub pool: PgPool,
    schema: String,
    config: Config,
    db: Database,
}

/// Numbers the schemas created by this process.
static NEXT: AtomicU32 = AtomicU32::new(0);

impl TestDb {
    /// Creates a new schema in `db` and applies the migrations to it.
    pub async fn new(db: Database) -> Result<Self> {
        let config = config()?;
        sweep_stale_schemas(&config, db).await?;

        let schema = format!(
            "{SCHEMA_PREFIX}{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        // Create the schema first, on a plain connection, so every pooled connection finds it.
        let mut conn = connect_as(&config, db, db).await?;
        sqlx::query(schema_statement("CREATE SCHEMA", &schema, "")?)
            .execute(&mut conn)
            .await?;
        conn.close().await?;

        let test_db = Self::attach_with(config, db, schema).await?;
        migrate(&test_db.pool, db).await?;
        Ok(test_db)
    }

    /// Uses an existing schema (made by [`TestDb::new`] in another process) without migrating or
    /// owning it. The crash test's child process uses this.
    pub async fn attach(db: Database, schema: &str) -> Result<Self> {
        Self::attach_with(config()?, db, schema.to_owned()).await
    }

    async fn attach_with(config: Config, db: Database, schema: String) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(16)
            .connect_with(schema_options(&config, db, &schema)?)
            .await?;
        Ok(Self {
            pool,
            schema,
            config,
            db,
        })
    }

    /// The schema's name.
    pub fn schema(&self) -> &str {
        &self.schema
    }

    /// The configuration the pool was opened with.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// A new connection into this schema, outside the pool (e.g. to hold a lock while the pool works).
    pub async fn connection(&self) -> Result<PgConnection> {
        let options = schema_options(&self.config, self.db, &self.schema)?;
        Ok(PgConnection::connect_with(&options).await?)
    }

    /// Drops the schema with everything in it and closes the pool.
    pub async fn cleanup(self) -> Result<()> {
        sqlx::query(schema_statement(
            "DROP SCHEMA IF EXISTS",
            &self.schema,
            "CASCADE",
        )?)
        .execute(&self.pool)
        .await?;
        self.pool.close().await;
        Ok(())
    }
}

/// `<verb> "<schema>" <rest>`. SQL has no bind parameters for names, so the schema name is pasted into
/// the statement; it is checked to be a plain identifier first (lowercase letters, digits, `_`), which
/// cannot close the quotes or add a statement. sqlx refuses such a dynamic string unless it is wrapped in
/// `AssertSqlSafe`, which records that it was checked.
fn schema_statement(verb: &str, schema: &str, rest: &str) -> Result<sqlx::AssertSqlSafe<String>> {
    if !is_plain_identifier(schema) {
        return Err(crate::Error::Invalid(
            "test schema name is not a plain identifier",
        ));
    }
    Ok(sqlx::AssertSqlSafe(format!("{verb} \"{schema}\" {rest}")))
}

/// 1 to 63 characters (PostgreSQL's name limit) of `a-z`, `0-9`, `_`.
fn is_plain_identifier(name: &str) -> bool {
    (1..=63).contains(&name.len())
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

/// Connection options for `db` whose `search_path` is only `schema`: unqualified table names (all of
/// ours) resolve there, and new tables are created there.
fn schema_options(config: &Config, db: Database, schema: &str) -> Result<PgConnectOptions> {
    Ok(connect_options(config, db, db)?.options([("search_path", schema)]))
}

/// Drops test schemas left behind by test processes that are no longer running (a test that panicked
/// skips its cleanup). Runs once per process and database.
///
/// The process id in the schema's name tells whether its owner still runs (Linux: `/proc/<pid>`). Schemas
/// of live processes are kept: the crash test's child process must not remove its parent's schema.
async fn sweep_stale_schemas(config: &Config, db: Database) -> Result<()> {
    static VOTING: OnceCell<()> = OnceCell::const_new();
    static EDEVLET: OnceCell<()> = OnceCell::const_new();
    if !cfg!(target_os = "linux") {
        return Ok(());
    }
    let once = match db {
        Database::Voting => &VOTING,
        Database::Edevlet => &EDEVLET,
    };
    once.get_or_try_init(|| async {
        let mut conn = connect_as(config, db, db).await?;
        // `\_` makes the underscores literal in LIKE.
        let names: Vec<String> = sqlx::query_scalar(
            "SELECT nspname::text FROM pg_namespace \
             WHERE nspname LIKE 'zkv\\_test\\_%' AND pg_get_userbyid(nspowner) = current_user",
        )
        .fetch_all(&mut conn)
        .await?;
        for name in names {
            // Only names this module could have made.
            if !is_plain_identifier(&name) {
                continue;
            }
            let pid = name
                .strip_prefix(SCHEMA_PREFIX)
                .and_then(|rest| rest.split('_').next())
                .and_then(|pid| pid.parse::<u32>().ok());
            let alive =
                pid.is_some_and(|pid| std::path::Path::new(&format!("/proc/{pid}")).exists());
            if !alive {
                sqlx::query(schema_statement("DROP SCHEMA IF EXISTS", &name, "CASCADE")?)
                    .execute(&mut conn)
                    .await?;
            }
        }
        conn.close().await?;
        Ok::<(), crate::Error>(())
    })
    .await?;
    Ok(())
}
