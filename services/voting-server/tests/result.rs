// SPDX-License-Identifier: MIT OR Apache-2.0

//! After the closing (docs/decisions.md, "Faz 8", "Kuyruk işleri"):
//!
//! - the aggregation is queued once, and only when every counted ballot's proof and the (N_e, vote)
//!   list are on Arweave (a full recount is possible before anyone signs a result);
//! - the administration signs exactly the aggregated result: another signer, another election or a
//!   changed tally is refused, a repeat changes nothing, the signature queues the chain write once;
//! - anyone can read the signed result and where the election's items are, without any N_e;
//! - the election becomes final only when the result is signed, on Ethereum and every item is on
//!   Arweave; the counted ballots become final with it.
//!
//! The aggregator, the chain write and the Arweave upload are simulated with SQL: their own tests are in
//! services/aggregator and services/arweave-writer.

mod common;

use axum::http::StatusCode;
use common::*;
use zkv_api::API_VERSION;
use zkv_api::ClientCheckError;
use zkv_api::publication::{Kind, LayerId, Part};
use zkv_api::voting::{Publication, ResultDraft, ResultRequest, ResultResponse, verify_result};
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

/// Nobody voted: the empty list is published, the aggregation is queued all the same, and the election
/// becomes final with the signed all-zero result, which the device's check accepts.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn an_election_without_a_ballot_becomes_final() {
    let h = Harness::new().await;
    to_preparation(&h, &[1, 2]).await;
    accept_directly(&h, &[1]).await;
    to_voting(&h).await;
    h.set_time(VOTE_END);
    assert_eq!(h.tick().await.closed, 1);
    let list = h.arweave_payloads("ballot-list").await;
    let list = zkv_api::publication::BallotList::from_bytes(&list[0].1).unwrap();
    assert!(list.entries.is_empty());
    uploaded(&h, &["ballot-list"]).await;
    assert_eq!(h.tick().await.aggregating, 1);

    // What the aggregator stores for it (services/aggregator/tests/worker.rs).
    let result = ElectionResult {
        election_id: election(),
        tally: vec![0, 0, 0],
        eligible: 2,
        commitments: 1,
        valid_ballots: 0,
        receipt_commitment: Digest::ZERO,
    };
    assert!(result.is_empty());
    sqlx::query(
        "INSERT INTO results (election_id, tally, eligible, commitments, valid_ballots, \
                              receipt_commitment) VALUES ($1, '{0,0,0}', 2, 1, 0, $2)",
    )
    .bind(election().to_bytes().as_slice())
    .bind([0u8; 32].as_slice())
    .execute(&h.db.pool)
    .await
    .unwrap();
    // Another signer first, then the administration twice: the audit log (below) holds one signature.
    let a = sign_and_send(&h, result.clone(), &h.edevlet).await;
    assert_eq!(a.code(), "forbidden");
    for _ in 0..2 {
        let a = sign_and_send(&h, result.clone(), &h.admin).await;
        assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    }
    let response: ResultResponse = send(&h, get(&result_path(""))).await.json();
    assert_eq!(
        verify_result(&response, h.admin.public_key(), &manifest(election())).unwrap(),
        &result
    );
    for sql in [
        "UPDATE results SET chain_done = true",
        "INSERT INTO arweave_items (election_id, kind, payload, sha256) \
         SELECT election_id, 'aggregate-proof', '\\x01', decode(repeat('07', 32), 'hex') FROM elections",
        "UPDATE arweave_items SET index_id = repeat('A', 43), chunk_ids = ARRAY[repeat('B', 43)]",
    ] {
        sqlx::query(sql).execute(&h.db.pool).await.unwrap();
    }
    assert_eq!(h.tick().await.finalized, 1);
    assert_eq!(h.phase().await, "final");

    // The audit log tells the whole election: what the administration signed (the actor is its key's
    // SHA-256) and when the system moved on, each once and nothing of a voter.
    let admin = zkv_pq_crypto::hash::sha256(h.admin.public_key().as_bytes()).to_vec();
    let log = zkv_db::audit::page(&h.db.pool, &Default::default(), 100)
        .await
        .unwrap();
    let entries: Vec<(&str, bool, &str)> = log
        .iter()
        .rev()
        .map(|e| {
            assert_eq!(e.election_id, Some(election().to_bytes().to_vec()));
            assert!(e.actor.is_none() || e.actor.as_ref() == Some(&admin));
            let phase = e.detail.get("phase").map_or("", String::as_str);
            (e.action.as_str(), e.actor.is_some(), phase)
        })
        .collect();
    assert_eq!(
        entries,
        [
            ("publish_election", true, ""),
            ("phase_change", false, "preparation"),
            ("voting_tree_frozen", false, ""),
            ("sign_voting_root", true, ""),
            ("phase_change", false, "voting"),
            ("phase_change", false, "counting"),
            ("sign_result", true, ""),
            ("phase_change", false, "final"),
        ]
    );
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

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn anyone_reads_the_signed_result_and_where_it_is_published() {
    let mut h = Harness::new().await;
    counting(&mut h).await;
    let publication = async |h: &Harness| -> Publication {
        let path = format!("/v1/elections/{}/publication", election().to_hex());
        send(h, get(&path)).await.json()
    };

    // Closed, nothing uploaded: every item is listed without an id, the ballot proofs only as a count.
    let p = publication(&h).await;
    assert!(!p.on_ethereum);
    assert_eq!(
        p.items.iter().map(|i| i.kind).collect::<Vec<_>>(),
        [
            Kind::Manifest,
            Kind::EligibilityTree,
            Kind::VotingTree,
            Kind::BallotList
        ]
    );
    assert!(p.items.iter().all(|i| i.arweave_id.is_none()));
    assert_eq!((p.ballot_proofs.total, p.ballot_proofs.uploaded), (3, 0));
    assert_eq!(p.layer_proofs.total, 0);

    uploaded(&h, &["ballot-proof", "ballot-list"]).await;
    h.tick().await;
    // Aggregated but unsigned: the draft is for the administration, this endpoint has no result yet.
    let result = aggregated(&h).await;
    let a = send(&h, get(&result_path(""))).await;
    assert_eq!(a.code(), "wrong_phase");
    let a = sign_and_send(&h, result.clone(), &h.admin).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());

    // The device's check accepts exactly this answer, under the administration's key only.
    let response: ResultResponse = send(&h, get(&result_path(""))).await.json();
    let m = manifest(election());
    assert_eq!(
        verify_result(&response, h.admin.public_key(), &m).unwrap(),
        &result
    );
    assert_eq!(
        verify_result(&response, h.server.public_key(), &m),
        Err(ClientCheckError::BadSignature)
    );
    // Signed results that contradict the manifest or themselves are refused.
    for change in [
        |r: &mut ElectionResult| r.tally.push(0),
        |r: &mut ElectionResult| r.tally[0] += 1,
        |r: &mut ElectionResult| r.commitments = 2,
        |r: &mut ElectionResult| r.eligible = 2,
    ] {
        let mut changed = result.clone();
        change(&mut changed);
        let response = ResultResponse {
            v: API_VERSION,
            result: Signed::sign(changed, &h.admin).unwrap(),
        };
        assert_eq!(
            verify_result(&response, h.admin.public_key(), &m),
            Err(ClientCheckError::WrongValue)
        );
    }

    // Uploaded items carry their Arweave id; no answer names an N_e.
    sqlx::query("UPDATE results SET chain_done = true")
        .execute(&h.db.pool)
        .await
        .unwrap();
    // The aggregator publishes the layer proofs beside the packet; they are counted, not listed.
    let mut conn = h.db.pool.acquire().await.unwrap();
    for index in 0..2 {
        let layer = Part::Layer(LayerId { level: 0, index });
        zkv_db::arweave::publish(&mut conn, &election(), Kind::LayerProof, layer, b"proof")
            .await
            .unwrap();
    }
    drop(conn);
    let p = publication(&h).await;
    assert!(p.on_ethereum);
    assert_eq!((p.layer_proofs.total, p.layer_proofs.uploaded), (2, 0));
    assert!(p.items.iter().all(|i| i.kind != Kind::LayerProof));
    let id = |kind: Kind| {
        p.items
            .iter()
            .find(|i| i.kind == kind)
            .unwrap()
            .arweave_id
            .clone()
    };
    assert_eq!(id(Kind::BallotList), Some("A".repeat(43)));
    assert_eq!(id(Kind::Manifest), None);
    assert_eq!((p.ballot_proofs.total, p.ballot_proofs.uploaded), (3, 3));
    let text = serde_json::to_string(&p).unwrap();
    for b in [1, 2, 3] {
        assert!(!text.contains(&voter(b).nullifier(&election()).to_hex()));
    }

    // Unknown elections: 404, as for the other reads.
    let unknown = "07".repeat(28);
    for path in ["result", "publication"] {
        let a = send(&h, get(&format!("/v1/elections/{unknown}/{path}"))).await;
        assert_eq!(a.status, StatusCode::NOT_FOUND, "{path}");
    }
    h.cleanup().await;
}
