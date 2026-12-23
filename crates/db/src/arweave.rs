// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the voting services publish on Arweave (docs/decisions.md, "Faz 8"; formats in
//! `zkv_api::publication`).
//!
//! [`publish`] writes an item's canonical bytes into `arweave_items` and enqueues an `arweave_upload`
//! job that names the row (`{"item": <id>}`), in the caller's transaction, so the item exists exactly
//! when the state it publishes is committed. arweave-writer (Node) only splits, signs and uploads the
//! bytes; it never builds them.
//!
//! | Kind | Published when | By |
//! |---|---|---|
//! | `manifest` | the manifest is accepted | the voting server |
//! | `eligibility-tree` | e-Devlet's tree is fetched and checked | the voting server's scheduler |
//! | `preparation-end` | the administration ended the preparation early | the voting server |
//! | `voting-tree` | the administration signed the root | the voting server |
//! | `ballot-proof` (one per counted ballot), `ballot-list` | the election closes | the voting server's scheduler |
//! | `layer-proof` (one per proof below the final one), `aggregate-proof` | the result is on Ethereum | the aggregator's `chain_write` job |
//!
//! Ballot proofs are inserted at closing in N_e order (S5.2: no public count while voting runs), so
//! neither the rows' ids nor the upload order follow the order in which people voted.

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use sqlx::{PgConnection, PgPool};
use zkv_api::publication::{Kind, Part};
use zkv_core::ElectionId;

use crate::{Error, JobKind, Result, enqueue};

/// The `arweave_upload` job payload: the `arweave_items` row to upload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upload {
    pub item: i64,
}

/// How `arweave_items` names an item besides its kind: the columns `proof_id` and `layer`.
fn names(part: Part) -> (Option<Vec<u8>>, Option<String>) {
    match part {
        Part::Only => (None, None),
        Part::Ballot(n) => (Some(n.0.to_bytes().to_vec()), None),
        Part::BallotWide(n) => (Some(n.0.to_bytes().to_vec()), None),
        Part::Layer(l) => (None, Some(l.to_string())),
    }
}

/// The bytes of an item that arweave-writer has uploaded; `None` while it has not, or without such an item.
/// This is the writer's own copy, not a reading from Arweave.
pub async fn uploaded(
    pool: &PgPool,
    election: &ElectionId,
    kind: Kind,
    part: Part,
) -> Result<Option<Vec<u8>>> {
    let (proof_id, layer) = names(part);
    Ok(sqlx::query_scalar(
        "SELECT payload FROM arweave_items WHERE election_id = $1 AND kind = $2 \
         AND proof_id IS NOT DISTINCT FROM $3 AND layer IS NOT DISTINCT FROM $4 AND index_id IS NOT NULL",
    )
    .bind(election.to_bytes().as_slice())
    .bind(kind.tag())
    .bind(proof_id)
    .bind(layer)
    .fetch_optional(pool)
    .await?)
}

/// Stores `bytes` as the `kind` item of `election` (`part`: which one, for the kinds that have several)
/// and enqueues its upload, through `conn` (normally the transaction that made the item final).
///
/// Publishing the same item again changes nothing and returns `None`: the row exists once
/// (`arweave_items_once`), and so does its job.
pub async fn publish(
    conn: &mut PgConnection,
    election: &ElectionId,
    kind: Kind,
    part: Part,
    bytes: &[u8],
) -> Result<Option<i64>> {
    if !part.fits(kind) || bytes.is_empty() {
        return Err(Error::Invalid(
            "an Arweave item is named as its kind requires, and has some bytes",
        ));
    }
    let (proof_id, layer) = names(part);
    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO arweave_items (election_id, kind, proof_id, layer, payload, sha256) \
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(election.to_bytes().as_slice())
    .bind(kind.tag())
    .bind(proof_id)
    .bind(layer)
    .bind(bytes)
    .bind(Sha256::digest(bytes).as_slice())
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(item) = id {
        enqueue(&mut *conn, JobKind::ArweaveUpload, &Upload { item }).await?;
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_names_the_row_only() {
        assert_eq!(
            serde_json::to_value(Upload { item: 7 }).unwrap(),
            serde_json::json!({"item": 7})
        );
    }
}
