// SPDX-License-Identifier: MIT OR Apache-2.0

//! Public checks that need no secret: the two voter proofs and the receipt's place in the aggregate
//! proof's receipt commitment. The verifier page (phase 11) uses them.
//!
//! Every value crosses the boundary as bytes in the core wire format: digests and N_e / C_e are 32
//! bytes, the election id 28 bytes, proofs their canonical postcard bytes. A Merkle path is its siblings
//! (`32 · depth` bytes, leaf level first) and the leaf index.

use wasm_bindgen::prelude::*;
use zkv_circuits::ballot::BallotPublic;
use zkv_circuits::permit::PermitPublic;
use zkv_circuits::receipts::verify_receipt_in;
use zkv_circuits::stark::{
    MAX_PROOF_BYTES, deserialize, verify_ballot as verify_ballot_stark,
    verify_permit as verify_permit_stark,
};
use zkv_core::field::Digest;
use zkv_core::merkle::{MerklePath, depth_supported};
use zkv_core::{Commitment, ElectionId, Nullifier, Vote};

const DIGEST_BYTES: usize = 32;

fn err(what: &str) -> JsError {
    JsError::new(what)
}

fn election_id(bytes: &[u8]) -> Result<ElectionId, JsError> {
    ElectionId::from_bytes(bytes).map_err(|_| err("election id must be 28 canonical bytes"))
}

fn digest(bytes: &[u8], what: &str) -> Result<Digest, JsError> {
    Digest::from_bytes(bytes).map_err(|_| err(&format!("{what} must be 32 canonical bytes")))
}

/// Merkle path from its siblings (`32 · depth` bytes) and leaf index.
fn path(siblings: &[u8], index: u32) -> Result<MerklePath, JsError> {
    if siblings.is_empty() || !siblings.len().is_multiple_of(DIGEST_BYTES) {
        return Err(err("path siblings must be 32 · depth bytes"));
    }
    let depth = siblings.len() / DIGEST_BYTES;
    if !depth_supported(depth) || u64::from(index) >= 1u64 << depth {
        return Err(err("unsupported path depth or leaf index"));
    }
    Ok(MerklePath {
        siblings: siblings
            .chunks(DIGEST_BYTES)
            .map(|c| digest(c, "path sibling"))
            .collect::<Result<_, _>>()?,
        bits: (0..depth).map(|k| (index >> k) & 1 == 1).collect(),
    })
}

fn proof(bytes: &[u8]) -> Result<zkv_circuits::stark::Proof, JsError> {
    if bytes.len() > MAX_PROOF_BYTES {
        return Err(err("proof too large"));
    }
    deserialize(bytes).ok_or_else(|| err("malformed proof"))
}

fn depth(depth: u32) -> Result<usize, JsError> {
    let d = depth as usize;
    depth_supported(d)
        .then_some(d)
        .ok_or_else(|| err("unsupported tree depth"))
}

// --- Proof 1: permit --------------------------------------------------------------------------------

/// Verify proof 1 for `(eligibility_root, election_id, C_e)` on a tree of `depth` levels.
#[wasm_bindgen]
pub fn verify_permit(
    proof_bytes: &[u8],
    eligibility_root: &[u8],
    election: &[u8],
    commitment: &[u8],
    tree_depth: u32,
) -> Result<(), JsError> {
    let public = PermitPublic {
        eligibility_root: digest(eligibility_root, "eligibility root")?,
        election_id: election_id(election)?,
        commitment: Commitment(digest(commitment, "commitment")?),
    };
    verify_permit_stark(&proof(proof_bytes)?, &public, depth(tree_depth)?)
        .map_err(|e| err(&e.to_string()))
}

// --- Proof 2: ballot --------------------------------------------------------------------------------

/// Verify proof 2 for `(voting_root, election_id, N_e, vote)` on a tree of `depth` levels with
/// `choices` valid votes.
#[wasm_bindgen]
pub fn verify_ballot(
    proof_bytes: &[u8],
    voting_root: &[u8],
    election: &[u8],
    nullifier: &[u8],
    vote: u32,
    tree_depth: u32,
    choices: u32,
) -> Result<(), JsError> {
    let public = BallotPublic {
        voting_root: digest(voting_root, "voting root")?,
        election_id: election_id(election)?,
        nullifier: Nullifier(digest(nullifier, "nullifier")?),
        vote: Vote(vote),
    };
    verify_ballot_stark(&proof(proof_bytes)?, &public, depth(tree_depth)?, choices)
        .map_err(|e| err(&e.to_string()))
}

// --- Receipt ----------------------------------------------------------------------------------------

/// Voter side, after the result: is `(N_e, vote)` a leaf of group `group` (path `siblings`, `index`
/// in that group's receipt tree), and do the published group receipt roots (`32 · g` bytes) fold to
/// the receipt commitment the aggregate proof published?
#[wasm_bindgen]
pub fn verify_receipt(
    nullifier: &[u8],
    vote: u32,
    siblings: &[u8],
    index: u32,
    group: u32,
    group_roots: &[u8],
    receipt_commitment: &[u8],
) -> Result<bool, JsError> {
    if group_roots.is_empty() || !group_roots.len().is_multiple_of(DIGEST_BYTES) {
        return Err(err("group roots must be 32 · g bytes"));
    }
    let roots: Vec<Digest> = group_roots
        .chunks(DIGEST_BYTES)
        .map(|c| digest(c, "group root"))
        .collect::<Result<_, _>>()?;
    Ok(verify_receipt_in(
        &Nullifier(digest(nullifier, "nullifier")?),
        Vote(vote),
        &path(siblings, index)?,
        group as usize,
        &roots,
        &digest(receipt_commitment, "receipt commitment")?,
    ))
}
