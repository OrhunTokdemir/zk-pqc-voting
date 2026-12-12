// SPDX-License-Identifier: MIT OR Apache-2.0

//! Connecting to the two databases.
//!
//! Everything comes from the configuration (`crates/config`): the port, the database names and the PATH
//! of each role's password file. The password is read from that file (which must be `chmod 600`) and
//! handed straight to the driver; it never appears in a log, an error or a command line.
//!
//! PostgreSQL listens on 127.0.0.1 only, so connections are plain TCP on the loopback interface (no TLS);
//! the password is checked with SCRAM-SHA-256, so it never crosses the socket either.

use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgSslMode};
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

/// Opens a connection pool to `db`, logged in as its owner role.
///
/// `max_connections` should cover the jobs a process runs at once: a running job holds one connection
/// for its whole duration (see [`crate::queue`]), and a [`crate::Waiter`] holds one more.
pub async fn connect(config: &Config, db: Database, max_connections: u32) -> Result<PgPool> {
    let options = connect_options(config, db, db)?;
    Ok(PgPoolOptions::new()
        .max_connections(max_connections)
        .connect_with(options)
        .await?)
}
