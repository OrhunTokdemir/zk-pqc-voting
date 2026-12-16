// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `wallets` table: the services that pay for publishing report their public addresses here, for the
//! admin API (docs/decisions.md, "Faz 10"). Public information only: no key and no node address.
//!
//! The Arweave writer (Node) writes its own row (`services/arweave-writer/src/main.mjs`); the aggregator
//! uses [`report`].

use sqlx::{PgExecutor, PgPool};

use crate::Result;

/// The aggregator's account, which writes results to Ethereum.
pub const CHAIN_WRITER: &str = "chain_writer";
/// The Arweave writer's publisher account.
pub const ARWEAVE_WRITER: &str = "arweave_writer";

/// One reported account.
#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct Row {
    pub role: String,
    /// `ethereum`, `solana` or `arweave`.
    pub chain: String,
    pub profile: String,
    pub address: String,
    /// Turbo credit in winc, as reported.
    pub credit: Option<String>,
    /// Unix seconds.
    pub updated_at: i64,
}

/// Records `role`'s address on `chain` under the network `profile`.
pub async fn report<'e>(
    executor: impl PgExecutor<'e>,
    role: &str,
    chain: &str,
    profile: &str,
    address: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO wallets (role, chain, profile, address) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (role, chain, profile) DO UPDATE SET address = EXCLUDED.address, updated_at = now()",
    )
    .bind(role)
    .bind(chain)
    .bind(profile)
    .bind(address)
    .execute(executor)
    .await?;
    Ok(())
}

/// The accounts reported for any of `profiles`.
pub async fn reported(pool: &PgPool, profiles: &[&str]) -> Result<Vec<Row>> {
    Ok(sqlx::query_as(
        "SELECT role, chain, profile, address, credit::text AS credit, \
                extract(epoch FROM updated_at)::bigint AS updated_at \
         FROM wallets WHERE profile = ANY($1) ORDER BY role DESC, chain, profile",
    )
    .bind(profiles)
    .fetch_all(pool)
    .await?)
}

/// The address `role` reported on `chain` under `profile`.
pub async fn address<'e>(
    executor: impl PgExecutor<'e>,
    role: &str,
    chain: &str,
    profile: &str,
) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT address FROM wallets WHERE role = $1 AND chain = $2 AND profile = $3",
    )
    .bind(role)
    .bind(chain)
    .bind(profile)
    .fetch_optional(executor)
    .await?)
}
