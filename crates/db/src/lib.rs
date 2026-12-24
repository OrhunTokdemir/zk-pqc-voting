// SPDX-License-Identifier: MIT OR Apache-2.0

//! PostgreSQL access shared by the services: connections, migrations and the job queue.
//!
//! There are two databases on one PostgreSQL server (`deploy/docker-compose.yml`), each owned by its
//! own role ([`Database`]):
//!
//! - `voting`: elections, commitments, ballots, jobs, aggregation, results, survey, admin data
//!   ([`voting`] holds the aggregate queries the voting services share).
//! - `edevlet`: the e-Devlet mock's accounts, registrations, eligibility trees and permits.
//!
//! The `voting` role cannot connect to the `edevlet` database and the other way round, so a bug or a
//! compromise in a voting service cannot read who registered which key.
//!
//! Queries are checked at run time (`sqlx::query`, `sqlx::query_as`, ...), never with the `query!`
//! macro family: those macros open the workspace's `.env` (which holds secrets) on every build.
//! `clippy.toml` forbids them; the integration tests in `tests/` run every query against a real
//! PostgreSQL instead (docs/decisions.md, phase 3).

pub mod arweave;
pub mod audit;
pub mod connect;
pub mod locks;
pub mod migrate;
pub mod progress;
pub mod queue;
pub mod spending;
#[doc(hidden)]
pub mod testing;
pub mod voting;
pub mod wallets;

pub use connect::{Database, configured_schema, connect, reset_schema};
pub use migrate::migrate;
pub use queue::{Job, JobId, JobKind, Retry, Waiter, enqueue, next_job, take};

/// Errors of this crate. Messages name what failed, never a value (no password, no row data).
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Settings or the password file could not be read.
    #[error(transparent)]
    Config(#[from] zkv_config::ConfigError),
    /// A query or the connection failed. PostgreSQL's message has no row values in it: those are in
    /// the error's "detail" field, which this message does not show.
    #[error("database: {0}")]
    Sqlx(#[from] sqlx::Error),
    #[error("migration: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    /// A job payload could not be encoded or decoded.
    #[error("job payload: {0}")]
    Payload(#[from] serde_json::Error),
    /// A value the caller passed broke a rule of this crate.
    #[error("{0}")]
    Invalid(&'static str),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
