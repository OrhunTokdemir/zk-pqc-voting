// SPDX-License-Identifier: MIT OR Apache-2.0

//! Commitments C_e on the voting server with real eligibility proofs (proof 1) and the real verifier
//! worker: accepted once, cheap checks refuse without recording, invalid proofs are recorded and
//! rejected without blocking the valid one, two copies at once give one acceptance, the pending limits
//! answer "busy" (docs/decisions.md, "Faz 5"). And the administration's early end of the preparation
//! (phase 10).

mod common;

use axum::http::StatusCode;
use common::*;
use zkv_api::API_VERSION;
use zkv_api::voting::{
    CommitmentRejection, CommitmentResponse, CommitmentState, ElectionList, PreparationEndRequest,
    VotingRootRequest, VotingTreeDraft, verify_preparation_end,
};
use zkv_core::ElectionId;
use zkv_core::statement::{Permit, PreparationEnd, Signed};
use zkv_pq_crypto::mldsa::SigningKey;

fn status_body(b: u8) -> serde_json::Value {
    serde_json::json!({
        "v": API_VERSION,
        "election_id": election(),
        "commitment": voter(b).commitment(&election()),
    })
}

async fn commitment_state(h: &Harness, b: u8) -> (StatusCode, Option<CommitmentState>) {
    let a = post_json(h, "/v1/commitments/status", &status_body(b)).await;
    let state = a
        .status
        .is_success()
        .then(|| a.json::<CommitmentResponse>().state);
    (a.status, state)
}

/// The decision on voter `b`'s commitment, starting from the server's first answer `first`: while it is
/// `pending` the status is asked again, as a device does. The server answers `pending` when its worker needs
/// longer than a second, which happens on a busy machine; the decision itself is what the tests check.
async fn decided(h: &Harness, b: u8, first: CommitmentState) -> Option<CommitmentState> {
    let mut state = Some(first);
    // At most 30 s: far longer than one permit proof takes to verify, even in a debug build.
    for _ in 0..300 {
        if state != Some(CommitmentState::Pending) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        state = commitment_state(h, b).await.1;
    }
    state
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_commitment_is_verified_and_accepted_once() {
    let mut h = Harness::new().await;
    let tree = to_preparation(&h, &[1, 2, 3]).await;
    h.start_worker();
    let proof = permit_proof(1, &tree);

    let a = post_json(&h, "/v1/commitments", &commitment_body(1, &proof)).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    let answer: CommitmentResponse = a.json();
    assert_eq!(answer.commitment, voter(1).commitment(&election()));
    // The answer may still be `pending` on a slow machine; the device then asks again.
    assert_eq!(
        decided(&h, 1, answer.state).await,
        Some(CommitmentState::Accepted)
    );

    // Sending it again answers `accepted` without recording anything new.
    let again: CommitmentResponse = post_json(&h, "/v1/commitments", &commitment_body(1, &proof))
        .await
        .json();
    assert_eq!(again.state, CommitmentState::Accepted);
    assert_eq!(h.count("SELECT count(*) FROM commitments").await, 1);

    // The status is asked for in the body, never in a URL.
    assert_eq!(
        commitment_state(&h, 1).await,
        (StatusCode::OK, Some(CommitmentState::Accepted))
    );
    assert_eq!(commitment_state(&h, 2).await, (StatusCode::NOT_FOUND, None));

    // No log line carries the C_e or the permit's commitment in any spelling.
    h.assert_logs_do_not_contain(&[voter(1)
        .commitment(&election())
        .digest()
        .to_bytes()
        .to_vec()]);
    h.cleanup().await;
}

/// The administration ends the preparation early. Nothing but its own signature on a time still ahead and
/// inside the announced preparation is taken, and only once. Commitments are accepted until that time and
/// are all in the tree, which is frozen then; voting opens at the announced time, not before.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_preparation_ends_early_by_signature() {
    let mut h = Harness::new().await;
    let path = format!("/v1/elections/{}/preparation-end", election().to_hex());
    let order = |election_id, ends_at, signer: &SigningKey| PreparationEndRequest {
        v: API_VERSION,
        end: Signed::sign(
            PreparationEnd {
                election_id,
                ends_at,
            },
            signer,
        )
        .unwrap(),
    };
    let early = CUTOFF + 600;
    let admin = key(2);

    // Unknown election; then published, but the preparation has not begun.
    let a = post_json(&h, &path, &order(election(), early, &admin)).await;
    assert_eq!(a.status, StatusCode::NOT_FOUND);
    let tree = {
        publish(&h).await;
        let a = post_json(&h, &path, &order(election(), early, &admin)).await;
        assert_eq!(a.code(), "wrong_phase");
        let (published, tree) = eligibility_tree(&[1, 2, 3], &h.edevlet);
        h.edevlet_answers(StatusCode::OK, serde_json::to_vec(&published).unwrap());
        h.set_time(CUTOFF + 60);
        assert_eq!(h.tick().await.fetched, 1);
        tree
    };
    h.start_worker();

    // Another signer, a time at or outside the announced bounds, one already past, another election.
    let a = post_json(&h, &path, &order(election(), early, &key(9))).await;
    assert_eq!(a.status, StatusCode::FORBIDDEN);
    for ends_at in [0, CUTOFF, PREP_END, PREP_END + 1] {
        let a = post_json(&h, &path, &order(election(), ends_at, &admin)).await;
        assert_eq!(a.status, StatusCode::BAD_REQUEST, "{ends_at}");
    }
    let a = post_json(&h, &path, &order(election(), CUTOFF + 60, &admin)).await;
    assert_eq!(a.code(), "wrong_phase");
    let other = ElectionId::from_bytes(&[6; 28]).unwrap();
    let a = post_json(&h, &path, &order(other, early, &admin)).await;
    assert_eq!(a.status, StatusCode::BAD_REQUEST);
    let list: ElectionList = send(&h, get("/v1/elections")).await.json();
    assert_eq!(list.elections[0].preparation_end, None);

    // The real order, twice (the same order under another signature); a different one is refused.
    for _ in 0..2 {
        let a = post_json(&h, &path, &order(election(), early, &admin)).await;
        assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    }
    let a = post_json(&h, &path, &order(election(), early - 1, &admin)).await;
    assert_eq!(a.status, StatusCode::CONFLICT);

    // Everyone gets the signed order with the list, and it is published on Arweave once.
    let list: ElectionList = send(&h, get("/v1/elections")).await.json();
    let listed = &list.elections[0];
    let served = listed.preparation_end.as_ref().unwrap();
    assert_eq!(
        verify_preparation_end(served, admin.public_key(), &listed.manifest.manifest),
        Ok(early)
    );
    assert_eq!(
        h.arweave_items().await,
        ["manifest", "eligibility-tree", "preparation-end"]
    );
    let item = h.arweave_payloads("preparation-end").await;
    let item: Signed<PreparationEnd> = zkv_core::codec::from_canonical_bytes(&item[0].1).unwrap();
    assert_eq!(&item, served);

    // Accepted until the signed time, refused from it on; what was accepted is in the frozen tree.
    h.set_time(early - 1);
    let proof = permit_proof(1, &tree);
    let a = post_json(&h, "/v1/commitments", &commitment_body(1, &proof)).await;
    assert_eq!(
        decided(&h, 1, a.json::<CommitmentResponse>().state).await,
        Some(CommitmentState::Accepted)
    );
    assert_eq!(h.tick().await.frozen, 0);
    h.set_time(early);
    let proof = permit_proof(2, &tree);
    let a = post_json(&h, "/v1/commitments", &commitment_body(2, &proof)).await;
    assert_eq!(a.code(), "wrong_phase");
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
    assert_eq!(draft.leaves.len(), 1);
    assert_eq!(draft.leaves[0].commitment, voter(1).commitment(&election()));

    // The signed root does not open the voting before the announced start.
    let root = VotingRootRequest {
        v: API_VERSION,
        root: Signed::sign(draft.root, &admin).unwrap(),
    };
    let root_path = format!("/v1/elections/{}/voting-root", election().to_hex());
    let a = post_json(&h, &root_path, &root).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    h.set_time(VOTE_START - 1);
    assert_eq!(h.tick().await.opened, 0);
    h.set_time(VOTE_START);
    assert_eq!(h.tick().await.opened, 1);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn bad_commitments_are_refused_or_rejected() {
    let mut h = Harness::new().await;
    let tree = to_preparation(&h, &[1, 2, 3]).await;
    h.start_worker();
    let proof1 = permit_proof(1, &tree);
    let proof2 = permit_proof(2, &tree);

    // Cheap checks: nothing is recorded.
    let mut forged = commitment_body(1, &proof1);
    forged["permit"] = serde_json::to_value(
        Signed::sign(
            Permit {
                election_id: election(),
                commitment: voter(1).commitment(&election()),
            },
            &key(9),
        )
        .unwrap(),
    )
    .unwrap();
    let mut trailing = proof1.clone();
    trailing.push(0);
    for (body, why) in [
        (forged, "permit not signed by e-Devlet"),
        (commitment_body(1, &trailing), "proof with a trailing byte"),
        (commitment_body(1, b"not a proof"), "garbage proof"),
    ] {
        let a = post_json(&h, "/v1/commitments", &body).await;
        assert_eq!(a.status, StatusCode::BAD_REQUEST, "{why}: {}", a.text());
    }
    assert_eq!(h.count("SELECT count(*) FROM commitments").await, 0);

    // Voter 2's proof under voter 1's permit: a well-formed proof of another statement. It is
    // recorded, verified and rejected.
    let a: CommitmentResponse = post_json(&h, "/v1/commitments", &commitment_body(1, &proof2))
        .await
        .json();
    assert_eq!(
        decided(&h, 1, a.state).await,
        Some(CommitmentState::Rejected(CommitmentRejection::InvalidProof))
    );
    assert_eq!(
        commitment_state(&h, 1).await.1,
        Some(CommitmentState::Rejected(CommitmentRejection::InvalidProof))
    );
    // An invalid proof does not block the valid one.
    let a: CommitmentResponse = post_json(&h, "/v1/commitments", &commitment_body(1, &proof1))
        .await
        .json();
    assert_eq!(
        decided(&h, 1, a.state).await,
        Some(CommitmentState::Accepted)
    );
    assert_eq!(
        commitment_state(&h, 1).await.1,
        Some(CommitmentState::Accepted)
    );

    // Outside the preparation window.
    h.set_time(PREP_END);
    let a = post_json(&h, "/v1/commitments", &commitment_body(2, &proof2)).await;
    assert_eq!(a.code(), "wrong_phase");
    assert_eq!(h.count("SELECT count(*) FROM commitments").await, 2);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn two_copies_at_once_give_one_acceptance() {
    let h = Harness::new().await;
    let tree = to_preparation(&h, &[1, 2]).await;
    let proof = permit_proof(1, &tree);

    // No worker yet: both copies are recorded and answered `pending` after the short wait.
    for _ in 0..2 {
        let a: CommitmentResponse = post_json(&h, "/v1/commitments", &commitment_body(1, &proof))
            .await
            .json();
        assert_eq!(a.state, CommitmentState::Pending);
    }
    assert_eq!(
        commitment_state(&h, 1).await.1,
        Some(CommitmentState::Pending)
    );
    h.process_all().await;
    assert_eq!(
        h.count("SELECT count(*) FROM commitments WHERE state = 'accepted'")
            .await,
        1
    );
    assert_eq!(
        h.count("SELECT count(*) FROM commitments WHERE reject_reason = 'duplicate'")
            .await,
        1
    );
    assert_eq!(
        commitment_state(&h, 1).await.1,
        Some(CommitmentState::Accepted)
    );

    // Too many pending copies of one C_e: "busy", nothing recorded.
    let c2 = voter(2)
        .commitment(&election())
        .digest()
        .to_bytes()
        .to_vec();
    for _ in 0..4 {
        sqlx::query(
            "INSERT INTO commitments (election_id, commitment, permit) VALUES ($1, $2, 'p')",
        )
        .bind(election().to_bytes().as_slice())
        .bind(&c2)
        .execute(&h.db.pool)
        .await
        .unwrap();
    }
    let a = post_json(&h, "/v1/commitments", &commitment_body(2, &proof)).await;
    assert_eq!(
        (a.status, a.code().as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, "unavailable")
    );
    assert_eq!(h.count("SELECT count(*) FROM commitments").await, 6);
    h.cleanup().await;
}
