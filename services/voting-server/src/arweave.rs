// SPDX-License-Identifier: MIT OR Apache-2.0

//! Arweave upload jobs (`arweave_upload`, taken by arweave-writer in phase 8).
//!
//! The payload only names what to upload; the writer reads the bytes from the database and builds the
//! data item and its tags (phase 8). It is JSON like
//! `{"item": "ballot_proof", "election_id": "<hex>", "seq": 42}`:
//!
//! | item | when | what the writer reads |
//! |---|---|---|
//! | `manifest` | the manifest is published | `elections.manifest` |
//! | `eligibility_tree` | the tree is fetched and checked | `elections.eligibility_root`, `eligibility_leaves` |
//! | `voting_tree` | the administration signed the root | `elections.voting_root`, `voting_trees.leaves`, the permits |
//! | `ballot_proof` (+ `seq`) | at closing, one per counted ballot | `ballots` row `seq` |
//! | `ballot_list` | at closing | every counted (N_e, vote) of the election |
//!
//! Ballots enter the queue only at closing (docs/decisions.md, "Faz 5", S5.2): while voting runs, no
//! public count can be made from Arweave.

use serde::Serialize;
use sqlx::PgConnection;
use zkv_core::ElectionId;

/// What to upload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Item {
    Manifest,
    EligibilityTree,
    VotingTree,
    BallotProof,
    BallotList,
}

/// The job payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Upload {
    pub item: Item,
    /// Lowercase hex.
    pub election_id: String,
    /// The ballot's sequence number, for [`Item::BallotProof`] only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
}

/// Adds an upload job through `conn` (normally the transaction that made the item final).
pub async fn enqueue(
    conn: &mut PgConnection,
    item: Item,
    election_id: &ElectionId,
    seq: Option<i64>,
) -> Result<(), zkv_db::Error> {
    let upload = Upload {
        item,
        election_id: election_id.to_hex(),
        seq,
    };
    zkv_db::enqueue(&mut *conn, zkv_db::JobKind::ArweaveUpload, &upload).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payloads() {
        let e = ElectionId::from_bytes(&[1; 28]).unwrap();
        let u = Upload {
            item: Item::BallotProof,
            election_id: e.to_hex(),
            seq: Some(7),
        };
        assert_eq!(
            serde_json::to_value(&u).unwrap(),
            serde_json::json!({"item": "ballot_proof", "election_id": e.to_hex(), "seq": 7})
        );
        let u = Upload {
            item: Item::EligibilityTree,
            election_id: e.to_hex(),
            seq: None,
        };
        assert_eq!(
            serde_json::to_value(&u).unwrap(),
            serde_json::json!({"item": "eligibility_tree", "election_id": e.to_hex()})
        );
    }
}
