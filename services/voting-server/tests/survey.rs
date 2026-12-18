// SPDX-License-Identifier: MIT OR Apache-2.0

//! The survey after the result (`POST /v1/survey`, `GET /v1/elections/{id}/survey`; docs/decisions.md,
//! "Ankette başkasının adına yanıt"):
//!
//! - it opens only when the result is final, and only for counted N_e;
//! - only a survey proof made with the s behind the N_e is accepted: another voter's proof, a proof for the
//!   other answer and the published ballot proof are refused;
//! - the first valid answer is final, a later one learns which answer stands;
//! - nothing refused is stored, nothing stored has more than (election, N_e, answer), and no log line holds
//!   an N_e; only totals are published.
//!
//! The steps between the closing and the final phase (aggregation, chain, Arweave) are tested in result.rs;
//! here SQL takes the election there.

mod common;

use axum::http::StatusCode;
use common::*;
use zkv_api::API_VERSION;
use zkv_api::voting::{SurveyResponse, SurveyTotals};
use zkv_circuits::stark::{SurveyAnswer, SurveyInput, prove_survey, serialize};
use zkv_core::merkle::MerkleTree;

/// Voters 1–3 voted and are counted; voter 4 committed and did not vote.
async fn voted(h: &mut Harness) -> MerkleTree {
    to_preparation(h, &[1, 2, 3, 4]).await;
    accept_directly(h, &[1, 2, 3, 4]).await;
    let tree = to_voting(h).await;
    h.start_worker();
    for (b, vote) in [(1, 0), (2, 1), (3, 1)] {
        let proof = ballot_proof(b, &tree, vote);
        let a = post_json(h, "/v1/ballots", &ballot_body(b, vote, &proof)).await;
        assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    }
    for _ in 0..600 {
        if h.count("SELECT count(*) FROM ballots WHERE state = 'pending'")
            .await
            == 0
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    tree
}

/// What the closing, the aggregation, the signed result and its publication leave (result.rs).
async fn finalize(h: &Harness) {
    h.set_time(VOTE_END);
    assert_eq!(h.tick().await.closed, 1);
    for sql in [
        "UPDATE ballots SET state = 'final' WHERE state <> 'rejected'",
        "UPDATE elections SET phase = 'final'",
    ] {
        sqlx::query(sql).execute(&h.db.pool).await.unwrap();
    }
}

/// Voter `b`'s survey proof for `answer`.
fn survey_proof(b: u8, tree: &MerkleTree, answer: SurveyAnswer) -> Vec<u8> {
    let (e, s) = (election(), voter(b));
    let path = tree
        .path(tree.position(s.commitment(&e).digest()).unwrap())
        .unwrap();
    let (proof, _) = prove_survey(&SurveyInput {
        secret: &s,
        election_id: &e,
        path: &path,
        voting_root: tree.root(),
        choices: CHOICES,
        answer,
    })
    .unwrap();
    serialize(&proof)
}

/// A survey request for voter `b`'s N_e with `answer` and `proof` (which may be someone else's).
fn survey_body(b: u8, answer: &str, proof: &[u8]) -> serde_json::Value {
    use base64::Engine as _;
    serde_json::json!({
        "v": API_VERSION,
        "election_id": election(),
        "nullifier": voter(b).nullifier(&election()),
        "answer": answer,
        "proof": base64::engine::general_purpose::STANDARD.encode(proof),
    })
}

fn totals_path() -> String {
    format!("/v1/elections/{}/survey", election().to_hex())
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn only_the_owner_of_a_counted_ballot_answers_and_the_first_answer_stands() {
    let mut h = Harness::new().await;
    let tree = voted(&mut h).await;
    let confirm = survey_proof(1, &tree, SurveyAnswer::Confirm);

    // Not before the result is final, and no totals either.
    let a = post_json(&h, "/v1/survey", &survey_body(1, "confirm", &confirm)).await;
    assert_eq!(
        (a.status, a.code()),
        (StatusCode::CONFLICT, "wrong_phase".into()),
        "{}",
        a.text()
    );
    assert_eq!(
        send(&h, get(&totals_path())).await.status,
        StatusCode::CONFLICT
    );
    finalize(&h).await;

    // Refused, and nothing stored: another voter's proof for this N_e, a proof for the other answer, the
    // published ballot proof, malformed proof bytes, an N_e that was not counted.
    let refused = [
        survey_body(1, "confirm", &survey_proof(2, &tree, SurveyAnswer::Confirm)),
        survey_body(1, "dispute", &confirm),
        survey_body(1, "confirm", &ballot_proof(1, &tree, 0)),
        survey_body(1, "confirm", b"not a proof"),
    ];
    for body in &refused {
        let a = post_json(&h, "/v1/survey", body).await;
        assert_eq!(
            (a.status, a.code()),
            (StatusCode::BAD_REQUEST, "bad_request".into()),
            "{}",
            a.text()
        );
    }
    let uncounted = survey_body(4, "confirm", &survey_proof(4, &tree, SurveyAnswer::Confirm));
    let a = post_json(&h, "/v1/survey", &uncounted).await;
    assert_eq!(a.status, StatusCode::FORBIDDEN, "{}", a.text());
    assert_eq!(h.count("SELECT count(*) FROM poll_responses").await, 0);

    // The owner's answer counts; a later valid one, also with the other answer, learns which stands.
    let a = post_json(&h, "/v1/survey", &survey_body(1, "confirm", &confirm)).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    let first: SurveyResponse = a.json();
    assert_eq!((first.answer.as_str(), first.first), ("confirm", true));
    let dispute = survey_proof(1, &tree, SurveyAnswer::Dispute);
    let later: SurveyResponse = post_json(&h, "/v1/survey", &survey_body(1, "dispute", &dispute))
        .await
        .json();
    assert_eq!((later.answer.as_str(), later.first), ("confirm", false));
    let again: SurveyResponse = post_json(&h, "/v1/survey", &survey_body(1, "confirm", &confirm))
        .await
        .json();
    assert!(!again.first);

    let dispute = survey_proof(2, &tree, SurveyAnswer::Dispute);
    let a = post_json(&h, "/v1/survey", &survey_body(2, "dispute", &dispute)).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());

    // Only totals are published; the table holds the three columns and nothing else.
    let totals: SurveyTotals = send(&h, get(&totals_path())).await.json();
    assert_eq!((totals.confirm, totals.dispute), (1, 1));
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name::text FROM information_schema.columns WHERE table_name = 'poll_responses' \
         AND table_schema = current_schema() \
         ORDER BY ordinal_position",
    )
    .fetch_all(&h.db.pool)
    .await
    .unwrap();
    assert_eq!(columns, ["election_id", "nullifier", "answer"]);
    let nullifiers: Vec<Vec<u8>> = (1..=4)
        .map(|b| voter(b).nullifier(&election()).0.to_hex().into_bytes())
        .collect();
    h.assert_logs_do_not_contain(&nullifiers);
    h.cleanup().await;
}
