// SPDX-License-Identifier: MIT OR Apache-2.0

//! A BabyBear⁸ election through the voting server and the verifier worker (docs/decisions.md, "Faz 11b"): the
//! wide eligibility tree is fetched and checked, commitments carry wide permits and BabyBear⁸ permit proofs,
//! the wide voting tree is frozen and signed, ballots carry wide N_e and BabyBear⁸ proofs and get BabyBear⁸
//! receipts, and at closing every counted ballot goes to Arweave under its 60-byte N_e with the wide ballot
//! list. A body of the other profile is refused at every endpoint.

mod common;

use axum::http::StatusCode;
use common::*;
use zkv_api::API_VERSION;
use zkv_api::wide::{
    self, BallotList, BallotProofItem, BallotResponse, CommitmentResponse, VotingRootRequest,
    VotingTreeDraft,
};
use zkv_circuits::stark_bb8;
use zkv_core::Vote;
use zkv_core::field::WideDigest;
use zkv_core::manifest::ProofProfile;
use zkv_core::merkle::MerkleTree;
use zkv_core::statement::Signed;
use zkv_core::statement::wide::{EligibilityRoot, Permit};

const OTHER_PROFILE: &str = "the request is not of this election's proof profile";

fn base64(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Publishes the BabyBear⁸ election.
async fn publish_bb8(h: &Harness) {
    let mut m = manifest(election());
    m.proof_profile = ProofProfile::BabyBear8;
    let a = post_json(h, "/v1/elections", &publish_body(&signed_manifest(m))).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
}

/// The wide eligibility tree e-Devlet builds for `voters`.
fn wide_eligibility_tree(
    voters: &[u8],
    h: &Harness,
) -> (wide::EligibilityTree, MerkleTree<WideDigest>) {
    let e = election();
    let leaves: Vec<WideDigest> = voters
        .iter()
        .map(|&b| {
            *voter(b)
                .registration_key_wide()
                .eligibility_leaf(&e)
                .digest()
        })
        .collect();
    let count = leaves.len();
    let tree = MerkleTree::build_sorted(leaves, usize::from(DEPTH)).unwrap();
    let published = wide::EligibilityTree {
        v: API_VERSION,
        root: Signed::sign(
            EligibilityRoot {
                election_id: e,
                root: tree.root(),
                leaf_count: count as u32,
                tree_depth: DEPTH,
            },
            &h.edevlet,
        )
        .unwrap(),
        leaves: tree.leaves()[..count]
            .iter()
            .map(|d| zkv_core::derive::wide::EligibilityLeaf(*d))
            .collect(),
    };
    (published, tree)
}

/// e-Devlet's wide permit for `b`'s wide C_e.
fn wide_permit(b: u8) -> Signed<Permit> {
    Signed::sign(
        Permit {
            election_id: election(),
            commitment: voter(b).commitment_wide(&election()),
        },
        &key(1),
    )
    .unwrap()
}

fn wide_permit_proof(b: u8, tree: &MerkleTree<WideDigest>) -> Vec<u8> {
    let e = election();
    let s = voter(b);
    let leaf = *s.registration_key_wide().eligibility_leaf(&e).digest();
    let path = tree.path(tree.position(&leaf).unwrap()).unwrap();
    let (proof, _) = stark_bb8::prove_permit(&stark_bb8::PermitInput {
        secret: &s,
        election_id: &e,
        path: &path,
        eligibility_root: tree.root(),
    })
    .unwrap();
    stark_bb8::serialize(&proof)
}

fn wide_ballot_proof(b: u8, tree: &MerkleTree<WideDigest>, vote: u32) -> Vec<u8> {
    let e = election();
    let s = voter(b);
    let c = *s.commitment_wide(&e).digest();
    let path = tree.path(tree.position(&c).unwrap()).unwrap();
    let (proof, _) = stark_bb8::prove_ballot(&stark_bb8::BallotInput {
        secret: &s,
        election_id: &e,
        path: &path,
        voting_root: tree.root(),
        vote: Vote(vote),
        choices: CHOICES,
    })
    .unwrap();
    stark_bb8::serialize(&proof)
}

fn wide_ballot_body(b: u8, vote: u32, proof: &[u8]) -> serde_json::Value {
    serde_json::json!({
        "v": API_VERSION,
        "election_id": election(),
        "nullifier": voter(b).nullifier_wide(&election()),
        "vote": vote,
        "proof": base64(proof),
    })
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_babybear8_election_from_its_tree_to_its_closing() {
    let h = Harness::new().await;
    publish_bb8(&h).await;

    // The cutoff: a narrow tree for this election is not taken; the wide one is.
    let (narrow, _) = eligibility_tree(&[1, 2, 3], &h.edevlet);
    h.edevlet_answers(StatusCode::OK, serde_json::to_vec(&narrow).unwrap());
    h.set_time(CUTOFF);
    assert_eq!(h.tick().await.fetched, 0);
    let (published, eligibility) = wide_eligibility_tree(&[1, 2, 3], &h);
    h.edevlet_answers(StatusCode::OK, serde_json::to_vec(&published).unwrap());
    assert_eq!(h.tick().await.fetched, 1);
    assert_eq!(h.phase().await, "preparation");

    // Commitments: the wide permit and a BabyBear⁸ proof; a narrow body is refused.
    let narrow = post_json(&h, "/v1/commitments", &commitment_body(1, &[1, 2, 3])).await;
    assert_eq!(narrow.status, StatusCode::BAD_REQUEST);
    assert!(narrow.text().contains(OTHER_PROFILE));
    for b in [1u8, 2] {
        let body = serde_json::json!({
            "v": API_VERSION,
            "permit": wide_permit(b),
            "proof": base64(&wide_permit_proof(b, &eligibility)),
        });
        let a = post_json(&h, "/v1/commitments", &body).await;
        assert_eq!(a.status, StatusCode::OK, "{}", a.text());
        let _: CommitmentResponse = a.json();
    }
    // Voter 3's permit with voter 1's proof: refused by the worker.
    let wrong = serde_json::json!({
        "v": API_VERSION,
        "permit": wide_permit(3),
        "proof": base64(&wide_permit_proof(1, &eligibility)),
    });
    assert_eq!(
        post_json(&h, "/v1/commitments", &wrong).await.status,
        StatusCode::OK
    );
    h.process_all().await;
    assert_eq!(
        h.count("SELECT count(*) FROM commitments WHERE state = 'accepted'")
            .await,
        2
    );
    assert_eq!(
        h.count("SELECT count(*) FROM commitments WHERE state = 'rejected'")
            .await,
        1
    );
    // The status of a wide C_e.
    let status = serde_json::json!({
        "v": API_VERSION,
        "election_id": election(),
        "commitment": voter(1).commitment_wide(&election()),
    });
    let s: CommitmentResponse = post_json(&h, "/v1/commitments/status", &status)
        .await
        .json();
    assert_eq!(s.state, zkv_api::voting::CommitmentState::Accepted);

    // Freeze, sign the wide draft, open. A narrow signed root is refused.
    h.set_time(PREP_END);
    assert_eq!(h.tick().await.frozen, 1);
    let draft: VotingTreeDraft = send(
        &h,
        get(&format!(
            "/v1/elections/{}/voting-tree/draft",
            election().to_hex()
        )),
    )
    .await
    .json();
    assert_eq!(draft.leaves.len(), 2);
    zkv_api::wide::check_voting_tree(
        &draft.root,
        &draft.leaves,
        &election(),
        DEPTH,
        key(1).public_key(),
    )
    .unwrap();
    let narrow_root = zkv_api::voting::VotingRootRequest {
        v: API_VERSION,
        root: Signed::sign(
            zkv_core::statement::VotingRoot {
                election_id: election(),
                root: zkv_core::Digest::ZERO,
                leaf_count: 2,
                tree_depth: DEPTH,
            },
            &h.admin,
        )
        .unwrap(),
    };
    let path = format!("/v1/elections/{}/voting-root", election().to_hex());
    assert_eq!(
        post_json(&h, &path, &narrow_root).await.status,
        StatusCode::BAD_REQUEST
    );
    let a = post_json(
        &h,
        &path,
        &VotingRootRequest {
            v: API_VERSION,
            root: Signed::sign(draft.root.clone(), &h.admin).unwrap(),
        },
    )
    .await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    h.set_time(VOTE_START);
    assert_eq!(h.tick().await.opened, 1);
    let tree: wide::VotingTree = send(
        &h,
        get(&format!(
            "/v1/elections/{}/voting-tree",
            election().to_hex()
        )),
    )
    .await
    .json();
    zkv_api::wide::verify_voting_tree(
        &tree,
        h.admin.public_key(),
        &election(),
        DEPTH,
        key(1).public_key(),
    )
    .unwrap();
    let voting = MerkleTree::build_sorted(
        tree.leaves.iter().map(|l| *l.commitment.digest()).collect(),
        usize::from(DEPTH),
    )
    .unwrap();

    // Ballots: BabyBear⁸ proofs, BabyBear⁸ receipts; a narrow body is refused.
    let narrow = post_json(&h, "/v1/ballots", &ballot_body(1, 1, &[1, 2])).await;
    assert_eq!(narrow.status, StatusCode::BAD_REQUEST);
    assert!(narrow.text().contains(OTHER_PROFILE));
    for (b, vote) in [(1u8, 1u32), (2, 2)] {
        let a = post_json(
            &h,
            "/v1/ballots",
            &wide_ballot_body(b, vote, &wide_ballot_proof(b, &voting, vote)),
        )
        .await;
        assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    }
    h.process_all().await;
    let status = serde_json::json!({
        "v": API_VERSION,
        "election_id": election(),
        "nullifier": voter(1).nullifier_wide(&election()),
    });
    let r: BallotResponse = post_json(&h, "/v1/ballots/status", &status).await.json();
    zkv_api::wide::verify_receipt(
        &r,
        key(3).public_key(),
        &election(),
        &voter(1).nullifier_wide(&election()),
        Vote(1),
    )
    .unwrap();

    // Closing: each counted ballot under its 60-byte N_e, and the wide list.
    h.set_time(VOTE_END);
    assert_eq!(h.tick().await.closed, 1);
    let proofs = h.arweave_payloads("ballot-proof").await;
    assert_eq!(proofs.len(), 2);
    for (proof_id, payload) in &proofs {
        let item = BallotProofItem::from_bytes(payload).unwrap();
        assert_eq!(proof_id.as_deref(), Some(&item.nullifier.0.to_bytes()[..]));
        assert_eq!(proof_id.as_ref().unwrap().len(), 60);
    }
    let lists = h.arweave_payloads("ballot-list").await;
    let list = BallotList::from_bytes(&lists[0].1).unwrap();
    assert_eq!(list.entries.len(), 2);
    assert_eq!(
        list.vote_of(&voter(2).nullifier_wide(&election())),
        Some(Vote(2))
    );
    h.cleanup().await;
}
