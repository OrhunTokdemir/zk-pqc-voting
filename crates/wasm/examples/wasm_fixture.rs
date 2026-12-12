// SPDX-License-Identifier: MIT OR Apache-2.0

//! Writes the JSON fixture the wasm tests use (`make wasm-test`): one election with signed
//! eligibility and voting roots and a voter's paths. Natively signed with aws-lc under **public test
//! keys** derived from fixed seeds; nothing here is secret.
//!
//! `cargo run -p zk-pqc-voting-wasm --example wasm_fixture > target/wasm-pkg/fixture.json`

use zkv_core::codec::to_canonical_bytes;
use zkv_core::derive::Secret;
use zkv_core::election::ElectionId;
use zkv_core::merkle::{MerklePath, MerkleTree};
use zkv_core::statement::{EligibilityRoot, Signed, VotingRoot};
use zkv_pq_crypto::mldsa::{Seed, SigningKey};

const DEPTH: usize = 3;
const VOTERS: u8 = 5;
const CHOICES: u32 = 4;

fn hex_path(p: &MerklePath) -> (String, usize) {
    let siblings: Vec<u8> = p.siblings.iter().flat_map(|d| d.to_bytes()).collect();
    (hex::encode(siblings), p.index())
}

fn main() {
    // Public test keys (fixed seeds); never use these outside tests.
    let edevlet = SigningKey::from_seed(&Seed::from_bytes([0xE1; 32])).unwrap();
    let admin = SigningKey::from_seed(&Seed::from_bytes([0xA1; 32])).unwrap();
    let rogue = SigningKey::from_seed(&Seed::from_bytes([0x66; 32])).unwrap();

    let id = ElectionId::from_bytes(&[7; 28]).unwrap();
    let voters: Vec<Secret> = (1..=VOTERS).map(|i| Secret::from_bytes([i; 32])).collect();
    let eligibility = MerkleTree::build_sorted(
        voters
            .iter()
            .map(|s| s.registration_key().eligibility_leaf(&id).0)
            .collect(),
        DEPTH,
    )
    .unwrap();
    let voting =
        MerkleTree::build_sorted(voters.iter().map(|s| s.commitment(&id).0).collect(), DEPTH)
            .unwrap();
    let signed_eligibility = Signed::sign(
        EligibilityRoot {
            election_id: id,
            root: eligibility.root(),
            leaf_count: u32::from(VOTERS),
            tree_depth: DEPTH as u8,
        },
        &edevlet,
    )
    .unwrap();
    let signed_voting = Signed::sign(
        VotingRoot {
            election_id: id,
            root: voting.root(),
            leaf_count: u32::from(VOTERS),
            tree_depth: DEPTH as u8,
        },
        &admin,
    )
    .unwrap();

    let s = &voters[2];
    let e_leaf = s.registration_key().eligibility_leaf(&id).0;
    let (e_siblings, e_index) = hex_path(
        &eligibility
            .path(eligibility.position(&e_leaf).unwrap())
            .unwrap(),
    );
    let (v_siblings, v_index) = hex_path(
        &voting
            .path(voting.position(&s.commitment(&id).0).unwrap())
            .unwrap(),
    );
    println!(
        "{{\n  \"note\": \"public test keys and secrets: test fixture only\",\n  \"depth\": {DEPTH},\n  \"choices\": {CHOICES},\n  \"election_id\": \"{}\",\n  \"secret\": \"{}\",\n  \"edevlet_key\": \"{}\",\n  \"admin_key\": \"{}\",\n  \"rogue_key\": \"{}\",\n  \"signed_eligibility_root\": \"{}\",\n  \"signed_voting_root\": \"{}\",\n  \"eligibility_root\": \"{}\",\n  \"voting_root\": \"{}\",\n  \"eligibility_siblings\": \"{e_siblings}\",\n  \"eligibility_index\": {e_index},\n  \"voting_siblings\": \"{v_siblings}\",\n  \"voting_index\": {v_index}\n}}",
        hex::encode(id.to_bytes()),
        hex::encode(s.expose_bytes()),
        hex::encode(edevlet.public_key().as_bytes()),
        hex::encode(admin.public_key().as_bytes()),
        hex::encode(rogue.public_key().as_bytes()),
        hex::encode(to_canonical_bytes(&signed_eligibility).unwrap()),
        hex::encode(to_canonical_bytes(&signed_voting).unwrap()),
        hex::encode(eligibility.root().to_bytes()),
        hex::encode(voting.root().to_bytes()),
    );
}
