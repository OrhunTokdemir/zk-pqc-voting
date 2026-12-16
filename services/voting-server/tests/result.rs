// SPDX-License-Identifier: MIT OR Apache-2.0

//! After the closing (docs/decisions.md, "Faz 8", "Kuyruk işleri"):
//!
//! - the aggregation is queued once, and only when every counted ballot's proof and the (N_e, vote)
//!   list are on Arweave (a full recount is possible before anyone signs a result);
//! - the administration signs exactly the aggregated result: another signer, another election or a
//!   changed tally is refused, a repeat changes nothing, the signature queues the chain write once;
//! - the election becomes final only when the result is signed, on Ethereum and every item is on
//!   Arweave; the counted ballots become final with it.
//!
//! The aggregator, the chain write and the Arweave upload are simulated with SQL: their own tests are in
//! services/aggregator and services/arweave-writer.

mod common;

use axum::http::StatusCode;
use common::*;
use zkv_api::API_VERSION;
use zkv_api::voting::{ResultDraft, ResultRequest};
use zkv_core::Digest;
use zkv_core::statement::{ElectionResult, Signed};

/// An election closed with voters 1–3's ballots counted (votes 0, 1, 1).
async fn counting(h: &mut Harness) {
    to_preparation(h, &[1, 2, 3]).await;
    accept_directly(h, &[1, 2, 3]).await;
    let tree = to_voting(h).await;
    h.start_worker();
    for (b, vote) in [(1, 0), (2, 1), (3, 1)] {
        let a = post_json(
            h,
            "/v1/ballots",
            &ballot_body(b, vote, &ballot_proof(b, &tree, vote)),
        )
        .await;
        assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    }
    // Wait for the worker's decisions, then close.
    for _ in 0..600 {
        if h.count("SELECT count(*) FROM ballots WHERE state = 'pending'")
            .await
            == 0
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    h.set_time(VOTE_END);
    assert_eq!(h.tick().await.closed, 1);
}

/// Marks every queued Arweave item of `kinds` as uploaded (what arweave-writer records), the ballots
/// whose proof went up as `stored`, and drops their upload jobs.
async fn uploaded(h: &Harness, kinds: &[&str]) {
    let kinds: Vec<String> = kinds.iter().map(|k| (*k).to_owned()).collect();
    sqlx::query(
        "UPDATE arweave_items SET index_id = repeat('A', 43), chunk_ids = ARRAY[repeat('B', 43)] \
         WHERE kind = ANY($1)",
    )
    .bind(&kinds)
    .execute(&h.db.pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE ballots b SET state = 'stored' FROM arweave_items a \
         WHERE a.kind = 'ballot-proof' AND a.kind = ANY($1) AND a.proof_id = b.nullifier \
           AND b.state = 'verified'",
    )
    .bind(&kinds)
    .execute(&h.db.pool)
    .await
    .unwrap();
    sqlx::query(
        "DELETE FROM jobs j USING arweave_items a \
         WHERE j.kind = 'arweave_upload' AND a.id = (j.payload->>'item')::bigint AND a.kind = ANY($1)",
    )
    .bind(&kinds)
    .execute(&h.db.pool)
    .await
    .unwrap();
}

/// What the aggregator writes when the `aggregate` job is done: the unsigned result, the ballots
/// `grouped`, the job gone.
async fn aggregated(h: &Harness) -> ElectionResult {
    let result = ElectionResult {
        election_id: election(),
        tally: vec![1, 2, 0],
        eligible: 3,
        commitments: 3,
        valid_ballots: 3,
        receipt_commitment: Digest::from_bytes(&[5; 32]).unwrap(),
    };
    sqlx::query(
        "INSERT INTO results (election_id, tally, eligible, commitments, valid_ballots, \
                              receipt_commitment) VALUES ($1, $2, 3, 3, 3, $3)",
    )
    .bind(election().to_bytes().as_slice())
    .bind(vec![1i32, 2, 0])
    .bind(result.receipt_commitment.to_bytes().as_slice())
    .execute(&h.db.pool)
    .await
    .unwrap();
    for sql in [
        "UPDATE ballots SET state = 'grouped' WHERE state = 'stored'",
        "DELETE FROM jobs WHERE kind = 'aggregate'",
    ] {
        sqlx::query(sql).execute(&h.db.pool).await.unwrap();
    }
    result
}

fn result_path(suffix: &str) -> String {
    format!("/v1/elections/{}/result{suffix}", election().to_hex())
}

async fn sign_and_send(
    h: &Harness,
    result: ElectionResult,
    signer: &zkv_pq_crypto::mldsa::SigningKey,
) -> Answer {
    let request = ResultRequest {
        v: API_VERSION,
        result: Signed::sign(result, signer).unwrap(),
    };
    post_json(h, &result_path(""), &request).await
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn aggregation_waits_for_every_ballot_on_arweave_and_is_queued_once() {
    let mut h = Harness::new().await;
    counting(&mut h).await;
    let aggregate_jobs = "SELECT count(*) FROM jobs WHERE kind = 'aggregate'";

    // The proofs are on Arweave, the list not yet: nothing to aggregate.
    uploaded(&h, &["ballot-proof"]).await;
    assert_eq!(h.tick().await.aggregating, 0);
    assert_eq!(h.count(aggregate_jobs).await, 0);
    // Before aggregation nobody can ask for a result to sign.
    let a = send(&h, get(&result_path("/draft"))).await;
    assert_eq!(a.code(), "wrong_phase");

    uploaded(&h, &["ballot-list"]).await;
    assert_eq!(h.tick().await.aggregating, 1);
    assert_eq!(h.tick().await.aggregating, 0, "queued once");
    assert_eq!(h.count(aggregate_jobs).await, 1);
    let payload: serde_json::Value =
        sqlx::query_scalar("SELECT payload FROM jobs WHERE kind = 'aggregate'")
            .fetch_one(&h.db.pool)
            .await
            .unwrap();
    assert_eq!(
        payload,
        serde_json::json!({"election_id": election().to_hex()})
    );
    assert_eq!(
        h.count("SELECT count(*) FROM ballots WHERE state = 'stored'")
            .await,
        3
    );

    // A job that failed for good is left for the administration, not queued again.
    sqlx::query("UPDATE jobs SET failed = true WHERE kind = 'aggregate'")
        .execute(&h.db.pool)
        .await
        .unwrap();
    assert_eq!(h.tick().await.aggregating, 0);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_administration_signs_exactly_the_aggregated_result() {
    let mut h = Harness::new().await;
    counting(&mut h).await;
    uploaded(&h, &["ballot-proof", "ballot-list"]).await;
    assert_eq!(h.tick().await.aggregating, 1);
    let result = aggregated(&h).await;

    let draft: ResultDraft = send(&h, get(&result_path("/draft"))).await.json();
    assert_eq!(draft.result, result);

    // Another signer, another election, another tally: refused, nothing queued.
    let a = sign_and_send(&h, result.clone(), &h.edevlet).await;
    assert_eq!(a.code(), "forbidden");
    let mut other = result.clone();
    other.tally = vec![2, 1, 0];
    let a = sign_and_send(&h, other, &h.admin).await;
    assert_eq!(a.code(), "conflict");
    let mut elsewhere = result.clone();
    elsewhere.election_id = zkv_core::ElectionId::from_bytes(&[9; 28]).unwrap();
    let a = sign_and_send(&h, elsewhere, &h.admin).await;
    assert_eq!(a.code(), "bad_request");
    assert_eq!(
        h.count("SELECT count(*) FROM jobs WHERE kind = 'chain_write'")
            .await,
        0
    );

    // The real signature: stored, the chain write queued; a repeat (a new randomized signature on the
    // same result) changes nothing.
    let a = sign_and_send(&h, result.clone(), &h.admin).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    let a = sign_and_send(&h, result.clone(), &h.admin).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    assert_eq!(
        h.count("SELECT count(*) FROM jobs WHERE kind = 'chain_write'")
            .await,
        1
    );
    let stored: Vec<u8> = sqlx::query_scalar("SELECT signed_result FROM results")
        .fetch_one(&h.db.pool)
        .await
        .unwrap();
    let stored: Signed<ElectionResult> = zkv_core::codec::from_canonical_bytes(&stored).unwrap();
    assert_eq!(stored.verify(h.admin.public_key()).unwrap(), &result);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_election_is_final_once_the_result_is_on_ethereum_and_arweave() {
    let mut h = Harness::new().await;
    counting(&mut h).await;
    uploaded(&h, &["ballot-proof", "ballot-list"]).await;
    h.tick().await;
    let result = aggregated(&h).await;
    let a = sign_and_send(&h, result, &h.admin).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());

    // Signed, not on the chain yet.
    assert_eq!(h.tick().await.finalized, 0);
    // What the chain_write job records: the chain flag and the aggregate proof item.
    sqlx::query("UPDATE results SET chain_done = true")
        .execute(&h.db.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO arweave_items (election_id, kind, payload, sha256) \
         VALUES ($1, 'aggregate-proof', '\\x01', $2)",
    )
    .bind(election().to_bytes().as_slice())
    .bind(&[7u8; 32][..])
    .execute(&h.db.pool)
    .await
    .unwrap();
    // Still an item not on Arweave (the aggregate proof; the manifest and trees too in this test).
    assert_eq!(h.tick().await.finalized, 0);
    assert_eq!(h.phase().await, "counting");
    uploaded(
        &h,
        &[
            "manifest",
            "eligibility-tree",
            "voting-tree",
            "aggregate-proof",
        ],
    )
    .await;
    assert_eq!(h.tick().await.finalized, 1);
    assert_eq!(h.tick().await.finalized, 0);
    assert_eq!(h.phase().await, "final");
    assert_eq!(
        h.count("SELECT count(*) FROM ballots WHERE state = 'final'")
            .await,
        3
    );
    h.cleanup().await;
}
