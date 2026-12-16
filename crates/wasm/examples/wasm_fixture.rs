// SPDX-License-Identifier: MIT OR Apache-2.0

//! Writes the JSON fixture the wasm tests and the measurements use (`make wasm-test`): the answers of the
//! test services (`tests/world`) for one prepared voter, and both proofs of that voter made natively, for
//! the public `verify_*` functions. Everything is signed with **public test keys** derived from fixed
//! seeds, and the voter's secret is a fixed test value; nothing here is secret.
//!
//! `cargo run -p zk-pqc-voting-wasm --example wasm_fixture > target/wasm-pkg/fixture.json`

#[path = "../tests/world/mod.rs"]
mod world;

use world::{CHOICES, DEPTH, IDENTITY, PASSWORD, World, election_id};
use zkv_api::edevlet::EligibilityTree;
use zkv_api::voting::{ElectionPhase, VotingTree};
use zkv_circuits::stark::{BallotInput, PermitInput, prove_ballot, prove_permit, serialize};
use zkv_core::merkle::MerkleTree;
use zkv_core::{Secret, Vote};

/// The vote of the native proof 2.
const VOTE: u32 = 2;

/// An answer's JSON body as text: the tests hand it to the device byte for byte.
fn text((status, body): world::Answer) -> String {
    assert_eq!(status, 200);
    String::from_utf8(body).unwrap()
}

fn main() {
    let id = election_id();
    let secret = Secret::from_bytes([0x5E; 32]);
    let mut w = World::new();
    w.phase = ElectionPhase::Voting;
    w.add_prepared_voter(&secret);

    let of = |what: &str| format!("/v1/elections/{}/{what}", id.to_hex());
    let elections = text(w.voting(false, "GET", "/v1/elections", &[]));
    let eligibility = text(w.edevlet_anonymous(false, "GET", &of("eligibility"), &[]));
    let voting = text(w.voting(false, "GET", &of("voting-tree"), &[]));
    let images = text(w.voting(false, "GET", &of("images"), &[]));
    let ohttp_keys = text(w.ohttp_keys());

    // The same voter's proofs, made natively against the same trees.
    let depth = usize::from(DEPTH);
    let published: EligibilityTree = serde_json::from_str(&eligibility).unwrap();
    let tree = MerkleTree::build_sorted(
        published.leaves.iter().map(|l| *l.digest()).collect(),
        depth,
    )
    .unwrap();
    let leaf = secret.registration_key().eligibility_leaf(&id);
    let path = tree.path(tree.position(leaf.digest()).unwrap()).unwrap();
    let (permit_proof, _) = prove_permit(&PermitInput {
        secret: &secret,
        election_id: &id,
        path: &path,
        eligibility_root: tree.root(),
    })
    .unwrap();
    let eligibility_root = tree.root();

    let published: VotingTree = serde_json::from_str(&voting).unwrap();
    let tree = MerkleTree::build_sorted(
        published
            .leaves
            .iter()
            .map(|l| *l.commitment.digest())
            .collect(),
        depth,
    )
    .unwrap();
    let path = tree
        .path(tree.position(secret.commitment(&id).digest()).unwrap())
        .unwrap();
    let (ballot_proof, _) = prove_ballot(&BallotInput {
        secret: &secret,
        election_id: &id,
        path: &path,
        voting_root: tree.root(),
        vote: Vote(VOTE),
        choices: CHOICES,
    })
    .unwrap();

    let (admin_key, edevlet_key) = w.anchors();
    let fixture = serde_json::json!({
        "note": "public test keys and secrets: test fixture only",
        "anchors": { "admin": admin_key, "edevlet": edevlet_key },
        "rogue_key": world::key(9).public_key().to_base64(),
        "identity": IDENTITY,
        "password": PASSWORD,
        "election": id.to_hex(),
        // The words, the secret and what is derived from it: what the tests look for in stored records.
        "phrase": zk_pqc_voting_wasm::phrase::to_words(&secret).unwrap().as_str(),
        "secret": hex::encode(secret.expose_bytes()),
        "fingerprint": secret.registration_key().fingerprint(),
        "now": world::CUTOFF,
        "answers": {
            "elections": elections,
            "eligibility": eligibility,
            "voting_tree": voting,
            "images": images,
            "ohttp_keys": ohttp_keys,
        },
        "statement": {
            "depth": DEPTH,
            "choices": CHOICES,
            "vote": VOTE,
            "commitment": secret.commitment(&id).to_hex(),
            "nullifier": secret.nullifier(&id).to_hex(),
            "eligibility_root": eligibility_root.to_hex(),
            "voting_root": tree.root().to_hex(),
            "permit_proof": hex::encode(serialize(&permit_proof)),
            "ballot_proof": hex::encode(serialize(&ballot_proof)),
        },
    });
    println!("{}", serde_json::to_string_pretty(&fixture).unwrap());
}
