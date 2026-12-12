// SPDX-License-Identifier: MIT OR Apache-2.0

//! WebAssembly bindings for the browser: the voter device's two proofs, their verification and the
//! receipt check. Single-threaded; the page runs them in a Web Worker (`js/worker.mjs`).
//!
//! Every value crosses the boundary as bytes in the core wire format: digests and N_e / C_e are 32
//! bytes, the election id 28 bytes, the secret seed 32 bytes, signed statements and proofs their
//! canonical postcard bytes, ML-DSA public keys 1952 bytes. A Merkle path is its siblings
//! (`32 · depth` bytes, leaf level first) and the leaf index.
//!
//! The prove functions first check the signed root they prove against (e-Devlet's eligibility root
//! for proof 1, the administration's voting root for proof 2): a device never proves against a root
//! nobody signed. Comparing the signer key with the one in the signed manifest is the caller's job.
//! Signatures are verified with libcrux; this crate never signs (docs/decisions.md).

use wasm_bindgen::prelude::*;
use zkv_circuits::ballot::BallotPublic;
use zkv_circuits::permit::PermitPublic;
use zkv_circuits::receipts::verify_receipt_in;
use zkv_circuits::stark::{
    BallotInput, MAX_PROOF_BYTES, PermitInput, deserialize, prove_ballot as prove_ballot_stark,
    prove_permit as prove_permit_stark, serialize, verify_ballot as verify_ballot_stark,
    verify_permit as verify_permit_stark,
};
use zkv_core::codec::from_canonical_bytes;
use zkv_core::derive::{Commitment, Nullifier, Secret};
use zkv_core::election::{ElectionId, Vote};
use zkv_core::field::Digest;
use zkv_core::merkle::{MerklePath, depth_supported};
use zkv_core::statement::{EligibilityRoot, Signed, VotingRoot};
use zkv_pq_crypto::mldsa::PublicKey;

pub use zkv_core as core;
pub use zkv_pq_crypto as pq_crypto;

const DIGEST_BYTES: usize = 32;

fn err(what: &str) -> JsError {
    JsError::new(what)
}

fn secret(bytes: &[u8]) -> Result<Secret, JsError> {
    let seed: [u8; 32] = bytes
        .try_into()
        .map_err(|_| err("secret must be 32 bytes"))?;
    Ok(Secret::from_bytes(seed))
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

fn public_key(bytes: &[u8]) -> Result<PublicKey, JsError> {
    PublicKey::from_slice(bytes).map_err(|_| err("ML-DSA-65 public key must be 1952 bytes"))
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

/// `Signed<T>` from canonical bytes, verified with `key`.
fn signed<T: zkv_core::statement::Statement + Clone>(
    bytes: &[u8],
    key: &[u8],
    what: &str,
) -> Result<T, JsError> {
    let signed: Signed<T> =
        from_canonical_bytes(bytes).map_err(|_| err(&format!("malformed signed {what}")))?;
    signed
        .verify(&public_key(key)?)
        .cloned()
        .map_err(|_| err(&format!("refused: bad signature on the {what}")))
}

/// Crate version, for the page's diagnostics.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").into()
}

// --- Derivations (voter device) ---------------------------------------------------------------------

/// K = H(s ‖ 0⁷ ‖ REGISTRATION), sent to e-Devlet at registration.
#[wasm_bindgen]
pub fn registration_key(secret_seed: &[u8]) -> Result<Vec<u8>, JsError> {
    Ok(secret(secret_seed)?
        .registration_key()
        .0
        .to_bytes()
        .to_vec())
}

/// The voter's eligibility leaf H(K ‖ election_id ‖ ELIGIBILITY), to find their path.
#[wasm_bindgen]
pub fn eligibility_leaf(secret_seed: &[u8], election: &[u8]) -> Result<Vec<u8>, JsError> {
    let s = secret(secret_seed)?;
    let leaf = s
        .registration_key()
        .eligibility_leaf(&election_id(election)?);
    Ok(leaf.0.to_bytes().to_vec())
}

/// C_e = H(s ‖ election_id ‖ COMMITMENT), the voter's leaf in the voting tree.
#[wasm_bindgen]
pub fn commitment(secret_seed: &[u8], election: &[u8]) -> Result<Vec<u8>, JsError> {
    let c = secret(secret_seed)?.commitment(&election_id(election)?);
    Ok(c.0.to_bytes().to_vec())
}

/// N_e = H(s ‖ election_id ‖ NULLIFIER), the voter's public ballot tag (and receipt lookup key).
#[wasm_bindgen]
pub fn nullifier(secret_seed: &[u8], election: &[u8]) -> Result<Vec<u8>, JsError> {
    let n = secret(secret_seed)?.nullifier(&election_id(election)?);
    Ok(n.0.to_bytes().to_vec())
}

// --- Proof 1: permit --------------------------------------------------------------------------------

#[wasm_bindgen]
pub struct ProvedPermit {
    commitment: Vec<u8>,
    proof: Vec<u8>,
}

#[wasm_bindgen]
impl ProvedPermit {
    /// C_e (32 bytes), the proof's public output.
    #[wasm_bindgen(getter)]
    pub fn commitment(&self) -> Vec<u8> {
        self.commitment.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn proof(&self) -> Vec<u8> {
        self.proof.clone()
    }
}

/// Proof 1 against e-Devlet's signed eligibility root: checks the signature (`edevlet_key`) and that
/// the path has the signed depth, then proves that the voter's leaf sits under that root.
#[wasm_bindgen]
pub fn prove_permit(
    signed_eligibility_root: &[u8],
    edevlet_key: &[u8],
    secret_seed: &[u8],
    siblings: &[u8],
    index: u32,
) -> Result<ProvedPermit, JsError> {
    let root: EligibilityRoot = signed(signed_eligibility_root, edevlet_key, "eligibility root")?;
    let path = path(siblings, index)?;
    if path.depth() != usize::from(root.tree_depth) {
        return Err(err(
            "refused: path depth differs from the signed tree depth",
        ));
    }
    let s = secret(secret_seed)?;
    let (proof, public) = prove_permit_stark(&PermitInput {
        secret: &s,
        election_id: &root.election_id,
        path: &path,
        eligibility_root: root.root,
    })
    .map_err(|e| err(&e.to_string()))?;
    Ok(ProvedPermit {
        commitment: public.commitment.0.to_bytes().to_vec(),
        proof: serialize(&proof),
    })
}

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

#[wasm_bindgen]
pub struct ProvedBallot {
    nullifier: Vec<u8>,
    proof: Vec<u8>,
}

#[wasm_bindgen]
impl ProvedBallot {
    /// N_e (32 bytes), sent with the vote and the proof.
    #[wasm_bindgen(getter)]
    pub fn nullifier(&self) -> Vec<u8> {
        self.nullifier.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn proof(&self) -> Vec<u8> {
        self.proof.clone()
    }
}

/// Proof 2 against the administration's signed voting root: checks the signature (`admin_key`) and
/// the path depth, then proves that C_e sits under that root, publishing N_e and `vote`.
/// `choices` is the manifest's choice count (candidates, plus one for the blank vote).
#[wasm_bindgen]
pub fn prove_ballot(
    signed_voting_root: &[u8],
    admin_key: &[u8],
    secret_seed: &[u8],
    siblings: &[u8],
    index: u32,
    vote: u32,
    choices: u32,
) -> Result<ProvedBallot, JsError> {
    let root: VotingRoot = signed(signed_voting_root, admin_key, "voting root")?;
    let path = path(siblings, index)?;
    if path.depth() != usize::from(root.tree_depth) {
        return Err(err(
            "refused: path depth differs from the signed tree depth",
        ));
    }
    let s = secret(secret_seed)?;
    let (proof, public) = prove_ballot_stark(&BallotInput {
        secret: &s,
        election_id: &root.election_id,
        path: &path,
        voting_root: root.root,
        vote: Vote(vote),
        choices,
    })
    .map_err(|e| err(&e.to_string()))?;
    Ok(ProvedBallot {
        nullifier: public.nullifier.0.to_bytes().to_vec(),
        proof: serialize(&proof),
    })
}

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
