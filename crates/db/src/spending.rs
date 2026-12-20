// SPDX-License-Identifier: MIT OR Apache-2.0

//! What an election spent (docs/decisions.md, "Faz 12", "Harcamaların kaydı"; migration 0009): the fee of
//! every Ethereum transaction (`chain_transactions`, written through [`record_chain_tx`]) and the Turbo credits
//! of every Arweave upload (`arweave_items.credits_winc`, written by arweave-writer). [`election_spending`]
//! reads both back for the election report.
//!
//! Amounts are `numeric` in the database and `u128` here; they cross as decimal text, so no decimal type is
//! needed on this side.

use std::collections::BTreeMap;

use sqlx::PgPool;

use crate::{Error, Result};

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
