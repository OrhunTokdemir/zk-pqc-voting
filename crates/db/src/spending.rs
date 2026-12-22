// SPDX-License-Identifier: MIT OR Apache-2.0

//! What an election spent (docs/decisions.md, "Faz 12", "Harcamaların kaydı"; migration 0009): the fee of
//! every Ethereum transaction (`chain_transactions`, written through [`record_chain_tx`]) and the Turbo credits
//! of every Arweave upload (`arweave_items.credits_winc`, written by arweave-writer). [`election_spending`]
//! reads both back for the election report.
//!
//! Amounts are `numeric` in the database and `u128` here; they cross as decimal text, so no decimal type is
//! needed on this side.

use std::collections::BTreeMap;

use sqlx::{PgConnection, PgPool};

use crate::{Error, JobKind, Result};

/// `jobs.last_error` of a `chain_write` job that waits at its election's spending limit.
pub const AT_LIMIT: &str = "spending_limit";

/// What an election may spend on Sepolia, and what it spent (migration 0010).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limit {
    /// Allowed in total, wei.
    pub limit_wei: u128,
    /// Fees of its recorded Sepolia transactions, wei.
    pub spent_wei: u128,
    /// Set while the write waits at the limit: the estimated cost of what remains to be written, wei.
    pub needed_wei: Option<u128>,
}

impl Limit {
    /// What may still be spent.
    pub const fn remaining_wei(&self) -> u128 {
        self.limit_wei.saturating_sub(self.spent_wei)
    }
}

/// The election's limit; `None` when its write has not reached Sepolia yet.
pub async fn limit(pool: &PgPool, election_id: &[u8]) -> Result<Option<Limit>> {
    let row: Option<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT l.limit_wei::text, l.needed_wei::text, \
                (SELECT coalesce(sum(t.fee_wei), 0) FROM chain_transactions t \
                 WHERE t.election_id = l.election_id AND t.profile = 'sepolia')::text \
         FROM spending_limits l WHERE l.election_id = $1",
    )
    .bind(election_id)
    .fetch_optional(pool)
    .await?;
    row.map(|(limit, needed, spent)| {
        Ok(Limit {
            limit_wei: amount(&limit)?,
            spent_wei: amount(&spent)?,
            needed_wei: needed.as_deref().map(amount).transpose()?,
        })
    })
    .transpose()
}

/// The election's limit as a write starts: made with `first_wei` when it has none yet, and no longer waiting.
pub async fn limit_or(pool: &PgPool, election_id: &[u8], first_wei: u128) -> Result<Limit> {
    sqlx::query(
        "INSERT INTO spending_limits (election_id, limit_wei) VALUES ($1, $2::numeric) \
         ON CONFLICT (election_id) DO UPDATE SET needed_wei = NULL",
    )
    .bind(election_id)
    .bind(first_wei.to_string())
    .execute(pool)
    .await?;
    limit(pool, election_id)
        .await?
        .ok_or(Error::Invalid("the spending limit was not stored"))
}

/// Notes that the election's write waits at its limit and needs `needed_wei` more.
pub async fn wait_at_limit(pool: &PgPool, election_id: &[u8], needed_wei: u128) -> Result<()> {
    sqlx::query("UPDATE spending_limits SET needed_wei = $2::numeric WHERE election_id = $1")
        .bind(election_id)
        .bind(needed_wei.to_string())
        .execute(pool)
        .await?;
    Ok(())
}

/// Raises the election's limit from `shown_wei` by `step_wei` and puts its waiting `chain_write` job back into
/// the queue. Returns the new limit; `None`, with nothing changed, when the limit is not `shown_wei` (any more)
/// or the write does not wait at it: an approval counts once, for the numbers the person saw.
pub async fn allow_more(
    conn: &mut PgConnection,
    election_id: &[u8],
    shown_wei: u128,
    step_wei: u128,
) -> Result<Option<u128>> {
    let raised: Option<String> = sqlx::query_scalar(
        "UPDATE spending_limits SET limit_wei = limit_wei + $3::numeric, needed_wei = NULL \
         WHERE election_id = $1 AND limit_wei = $2::numeric AND needed_wei IS NOT NULL \
         RETURNING limit_wei::text",
    )
    .bind(election_id)
    .bind(shown_wei.to_string())
    .bind(step_wei.to_string())
    .fetch_optional(&mut *conn)
    .await?;
    let Some(raised) = raised else {
        return Ok(None);
    };
    // The worker notes the wait first and marks its job `failed` a moment later. The row is locked by the
    // worker in between, so this waits for it; `requeue` then sees the job failed.
    let jobs: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM jobs WHERE kind = $1 AND payload->>'election_id' = $2 ORDER BY id FOR UPDATE",
    )
    .bind(JobKind::ChainWrite.as_str())
    .bind(hex_of(election_id))
    .fetch_all(&mut *conn)
    .await?;
    for id in jobs {
        crate::queue::requeue(&mut *conn, id).await?;
    }
    Ok(Some(amount(&raised)?))
}

/// Every election whose write waits at its limit.
pub async fn waiting_at_limit(pool: &PgPool) -> Result<Vec<Vec<u8>>> {
    Ok(sqlx::query_scalar(
        "SELECT election_id FROM spending_limits WHERE needed_wei IS NOT NULL ORDER BY election_id",
    )
    .fetch_all(pool)
    .await?)
}

/// Lowercase hex, as job payloads name an election.
fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// One mined Ethereum transaction of an election.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChainTx {
    /// `anvil`, `sepolia` or `mainnet`.
    pub profile: String,
    /// What it did: the `kind` label of the chain metrics (`register`, `sstore2_write`, …).
    pub kind: String,
    pub tx_hash: [u8; 32],
    pub gas_used: u64,
    /// The receipt's effective gas price.
    pub gas_price_wei: u128,
    /// `gas_used × gas_price_wei`.
    pub fee_wei: u128,
}

/// Records `tx` for the election `election_id`. `false` if its hash was recorded before (a repeated write
/// resends nothing, but the same receipt may be reported twice). The election must exist in this database.
pub async fn record_chain_tx(pool: &PgPool, election_id: &[u8], tx: &ChainTx) -> Result<bool> {
    if tx.fee_wei != u128::from(tx.gas_used).saturating_mul(tx.gas_price_wei) {
        return Err(Error::Invalid("fee_wei must be gas_used × gas_price_wei"));
    }
    let gas_used = i64::try_from(tx.gas_used).map_err(|_| Error::Invalid("gas_used too large"))?;
    let done = sqlx::query(
        "INSERT INTO chain_transactions \
             (election_id, profile, kind, tx_hash, gas_used, gas_price_wei, fee_wei) \
         VALUES ($1, $2, $3, $4, $5, $6::numeric, $7::numeric) \
         ON CONFLICT (tx_hash) DO NOTHING",
    )
    .bind(election_id)
    .bind(&tx.profile)
    .bind(&tx.kind)
    .bind(&tx.tx_hash[..])
    .bind(gas_used)
    .bind(tx.gas_price_wei.to_string())
    .bind(tx.fee_wei.to_string())
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Arweave uploads of one item kind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Uploads {
    /// Items of this kind (uploaded or not).
    pub items: i64,
    /// Of those, on Arweave already.
    pub uploaded: i64,
    /// Of the uploaded ones, how many were uploaded before costs were recorded (migration 0009).
    pub unrecorded: i64,
    /// Bytes sent (data items of the uploads, signatures and tags included).
    pub bytes: u128,
    /// Turbo credits charged, in winc (0 on ArLocal and in Turbo's free tier).
    pub winc: u128,
}

/// [`election_spending`]'s answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spending {
    /// In the order they were recorded.
    pub transactions: Vec<ChainTx>,
    /// By Arweave item kind (`manifest`, `ballot-proof`, …).
    pub uploads: BTreeMap<String, Uploads>,
}

impl Spending {
    pub fn gas(&self) -> u128 {
        self.transactions
            .iter()
            .map(|t| u128::from(t.gas_used))
            .sum()
    }

    pub fn fee_wei(&self) -> u128 {
        self.transactions.iter().map(|t| t.fee_wei).sum()
    }

    pub fn upload_bytes(&self) -> u128 {
        self.uploads.values().map(|u| u.bytes).sum()
    }

    pub fn winc(&self) -> u128 {
        self.uploads.values().map(|u| u.winc).sum()
    }
}

/// Parses a non-negative `numeric` the database sent as text (sums of an empty set are read as `0`).
fn amount(text: &str) -> Result<u128> {
    text.parse()
        .map_err(|_| Error::Invalid("an amount in the database is not a whole number"))
}

/// Everything recorded for `election_id` (empty for an unknown election).
pub async fn election_spending(pool: &PgPool, election_id: &[u8]) -> Result<Spending> {
    type TxRow = (String, String, Vec<u8>, i64, String, String);
    let rows: Vec<TxRow> = sqlx::query_as(
        "SELECT profile, kind, tx_hash, gas_used, gas_price_wei::text, fee_wei::text \
         FROM chain_transactions WHERE election_id = $1 ORDER BY id",
    )
    .bind(election_id)
    .fetch_all(pool)
    .await?;
    let mut transactions = Vec::with_capacity(rows.len());
    for (profile, kind, hash, gas_used, price, fee) in rows {
        transactions.push(ChainTx {
            profile,
            kind,
            tx_hash: hash
                .try_into()
                .map_err(|_| Error::Invalid("a transaction hash is not 32 bytes"))?,
            gas_used: u64::try_from(gas_used).map_err(|_| Error::Invalid("negative gas"))?,
            gas_price_wei: amount(&price)?,
            fee_wei: amount(&fee)?,
        });
    }

    type UploadRow = (String, i64, i64, i64, String, String);
    let rows: Vec<UploadRow> = sqlx::query_as(
        "SELECT kind, count(*), count(index_id), \
                count(*) FILTER (WHERE index_id IS NOT NULL AND credits_winc IS NULL), \
                coalesce(sum(uploaded_bytes), 0)::text, coalesce(sum(credits_winc), 0)::text \
         FROM arweave_items WHERE election_id = $1 GROUP BY kind",
    )
    .bind(election_id)
    .fetch_all(pool)
    .await?;
    let mut uploads = BTreeMap::new();
    for (kind, items, uploaded, unrecorded, bytes, winc) in rows {
        uploads.insert(
            kind,
            Uploads {
                items,
                uploaded,
                unrecorded,
                bytes: amount(&bytes)?,
                winc: amount(&winc)?,
            },
        );
    }
    Ok(Spending {
        transactions,
        uploads,
    })
}
