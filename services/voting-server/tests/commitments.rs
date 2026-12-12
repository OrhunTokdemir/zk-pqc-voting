// SPDX-License-Identifier: MIT OR Apache-2.0

//! Commitments C_e on the voting server with real eligibility proofs (proof 1) and the real verifier
//! worker: accepted once, cheap checks refuse without recording, invalid proofs are recorded and
//! rejected without blocking the valid one, two copies at once give one acceptance, the pending limits
//! answer "busy" (docs/decisions.md, "Faz 5").

mod common;

use axum::http::StatusCode;
use common::*;
use zkv_api::API_VERSION;
use zkv_api::voting::{CommitmentRejection, CommitmentResponse, CommitmentState};
use zkv_core::statement::{Permit, Signed};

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
    assert_eq!(answer.state, CommitmentState::Accepted);
    assert_eq!(answer.commitment, voter(1).commitment(&election()));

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
        a.state,
        CommitmentState::Rejected(CommitmentRejection::InvalidProof)
    );
    assert_eq!(
        commitment_state(&h, 1).await.1,
        Some(CommitmentState::Rejected(CommitmentRejection::InvalidProof))
    );
    // An invalid proof does not block the valid one.
    let a: CommitmentResponse = post_json(&h, "/v1/commitments", &commitment_body(1, &proof1))
        .await
        .json();
    assert_eq!(a.state, CommitmentState::Accepted);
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
