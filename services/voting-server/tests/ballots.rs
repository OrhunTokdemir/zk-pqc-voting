// SPDX-License-Identifier: MIT OR Apache-2.0

//! Ballots on the voting server with real ballot proofs (proof 2) and the real verifier worker. The
//! phase 5 acceptance criteria (task.md §3.5):
//!
//! - the same N_e first with an invalid proof, then with a valid one: the valid one counts;
//! - two valid ballots with the same N_e: the smaller sequence number counts, even when the larger one
//!   is verified first, and even when the smaller one is still being recorded;
//! - once a ballot counts, no proof of another ballot with its N_e is verified;
//! - the receipt verifies under the server's key and names exactly (election, N_e, vote).
//!
//! And the closing: rejected proofs are deleted, counted ballots enter the Arweave queue in N_e order
//! (not in the order they were cast), the per-candidate count appears only then (docs/decisions.md,
//! "Faz 5", S5.1, S5.2; "Faz 8").

mod common;

use axum::http::StatusCode;
use common::*;
use sqlx::Acquire as _;
use zkv_api::API_VERSION;
use zkv_api::publication::{BallotList, BallotProofItem};
use zkv_api::voting::{BallotRejection, BallotResponse, BallotState, verify_receipt};
use zkv_core::merkle::MerkleTree;
use zkv_core::{Digest, Nullifier, Vote};
use zkv_db::voting::{turnout, unofficial_tally};

/// An election in voting with voters 1–3 in the voting tree.
async fn voting(h: &Harness) -> MerkleTree {
    to_preparation(h, &[1, 2, 3, 4]).await;
    accept_directly(h, &[1, 2, 3]).await;
    to_voting(h).await
}

async fn submit(h: &Harness, b: u8, vote: u32, proof: &[u8]) -> BallotResponse {
    let a = post_json(h, "/v1/ballots", &ballot_body(b, vote, proof)).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    a.json()
}

/// Sends the ballot and waits for its decision like a device: the server answers `pending` when the worker
/// needs longer than [`DECISION_WAIT`](zk_pqc_voting_voting_server::DECISION_WAIT), and the device asks again.
async fn decided(h: &Harness, b: u8, vote: u32, proof: &[u8]) -> BallotResponse {
    let mut a = submit(h, b, vote, proof).await;
    for _ in 0..300 {
        if a.state != BallotState::Pending {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        a = status(h, b).await;
    }
    a
}

fn status_body(b: u8) -> serde_json::Value {
    serde_json::json!({
        "v": API_VERSION,
        "election_id": election(),
        "nullifier": voter(b).nullifier(&election()),
    })
}

async fn status(h: &Harness, b: u8) -> BallotResponse {
    post_json(h, "/v1/ballots/status", &status_body(b))
        .await
        .json()
}

/// Sequence numbers of voter `b`'s ballots, in order.
async fn seqs(h: &Harness, b: u8) -> Vec<i64> {
    sqlx::query_scalar("SELECT seq FROM ballots WHERE nullifier = $1 ORDER BY seq")
        .bind(
            voter(b)
                .nullifier(&election())
                .digest()
                .to_bytes()
                .as_slice(),
        )
        .fetch_all(&h.db.pool)
        .await
        .unwrap()
}

async fn row(h: &Harness, seq: i64) -> (String, Option<bool>) {
    sqlx::query_as("SELECT state, proof_valid FROM ballots WHERE seq = $1")
        .bind(seq)
        .fetch_one(&h.db.pool)
        .await
        .unwrap()
}

/// Holds the row lock of ballot `seq`'s job in an open transaction, so the worker passes over it
/// (`SKIP LOCKED`) and takes the other jobs first.
async fn hold_job(h: &Harness, seq: i64) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut tx = h.db.pool.begin().await.unwrap();
    let held: i64 = sqlx::query_scalar(
        "SELECT id FROM jobs WHERE kind = 'verify_ballot' AND (payload->>'seq')::bigint = $1 \
         FOR UPDATE",
    )
    .bind(seq)
    .fetch_one(tx.acquire().await.unwrap())
    .await
    .unwrap();
    assert!(held > 0);
    tx
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn an_invalid_ballot_does_not_use_up_the_nullifier() {
    let mut h = Harness::new().await;
    let tree = voting(&h).await;
    h.start_worker();
    let for_0 = ballot_proof(1, &tree, 0);
    let for_1 = ballot_proof(1, &tree, 1);

    // Cheap checks first: a vote that is not a choice is refused and not recorded.
    let a = post_json(&h, "/v1/ballots", &ballot_body(1, CHOICES, &for_1)).await;
    assert_eq!(a.status, StatusCode::BAD_REQUEST);
    assert_eq!(h.count("SELECT count(*) FROM ballots").await, 0);

    // A proof for vote 0 sent with vote 1: recorded, verified, rejected.
    let a = decided(&h, 1, 1, &for_0).await;
    assert_eq!(
        a.state,
        BallotState::Rejected(BallotRejection::InvalidProof)
    );
    assert!(a.receipt.is_none());
    // Then the valid ballot: it counts, with a receipt the device checks.
    let a = decided(&h, 1, 1, &for_1).await;
    assert_eq!(a.state, BallotState::Verified);
    let n = voter(1).nullifier(&election());
    verify_receipt(&a, h.server.public_key(), &election(), &n, Vote(1)).unwrap();
    // The receipt names exactly this vote.
    assert!(verify_receipt(&a, h.server.public_key(), &election(), &n, Vote(0)).is_err());
    assert!(verify_receipt(&a, h.edevlet.public_key(), &election(), &n, Vote(1)).is_err());

    // Once counted, the N_e is refused (409); the status still gives the receipt.
    let again = post_json(&h, "/v1/ballots", &ballot_body(1, 1, &for_1)).await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    let s = status(&h, 1).await;
    assert_eq!(s.state, BallotState::Verified);
    verify_receipt(&s, h.server.public_key(), &election(), &n, Vote(1)).unwrap();
    let unknown = post_json(&h, "/v1/ballots/status", &status_body(2)).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);

    h.assert_logs_do_not_contain(&[n.digest().to_bytes().to_vec(), for_1[..64].to_vec()]);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_smaller_sequence_number_counts_whatever_finishes_first() {
    let h = Harness::new().await;
    let tree = voting(&h).await;

    // Voter 2: two valid ballots (votes 0 and 2). No worker yet: both answered `pending`.
    let first = ballot_proof(2, &tree, 0);
    let second = ballot_proof(2, &tree, 2);
    assert_eq!(submit(&h, 2, 0, &first).await.state, BallotState::Pending);
    assert_eq!(submit(&h, 2, 2, &second).await.state, BallotState::Pending);
    let [a, b] = seqs(&h, 2).await[..] else {
        panic!("two ballots")
    };
    assert!(a < b);

    // The larger number is verified first: valid, but it waits for the smaller one.
    let held = hold_job(&h, a).await;
    assert!(zkv_verifier_worker::process_one(&h.worker).await.unwrap());
    assert_eq!(row(&h, b).await, ("pending".into(), Some(true)));
    assert_eq!(row(&h, a).await, ("pending".into(), None));
    held.rollback().await.unwrap();
    // Then the smaller one: it counts, the larger one is the duplicate.
    h.process_all().await;
    assert_eq!(row(&h, a).await, ("verified".into(), Some(true)));
    assert_eq!(
        sqlx::query_scalar::<_, Option<String>>("SELECT reject_reason FROM ballots WHERE seq = $1")
            .bind(b)
            .fetch_one(&h.db.pool)
            .await
            .unwrap()
            .as_deref(),
        Some("duplicate")
    );
    let s = status(&h, 2).await;
    verify_receipt(
        &s,
        h.server.public_key(),
        &election(),
        &voter(2).nullifier(&election()),
        Vote(0),
    )
    .unwrap();

    // Voter 3: an invalid ballot first, a valid one second, verified in the opposite order. The valid
    // one waits for the invalid one's verification, then counts.
    let valid = ballot_proof(3, &tree, 1);
    submit(&h, 3, 2, &valid).await; // proof for vote 1 sent with vote 2: invalid
    submit(&h, 3, 1, &valid).await;
    let [a, b] = seqs(&h, 3).await[..] else {
        panic!("two ballots")
    };
    let held = hold_job(&h, a).await;
    assert!(zkv_verifier_worker::process_one(&h.worker).await.unwrap());
    assert_eq!(row(&h, b).await, ("pending".into(), Some(true)));
    held.rollback().await.unwrap();
    h.process_all().await;
    assert_eq!(row(&h, a).await, ("rejected".into(), Some(false)));
    assert_eq!(row(&h, b).await, ("verified".into(), Some(true)));
    let s = status(&h, 3).await;
    assert_eq!(s.state, BallotState::Verified);
    verify_receipt(
        &s,
        h.server.public_key(),
        &election(),
        &voter(3).nullifier(&election()),
        Vote(1),
    )
    .unwrap();
    h.cleanup().await;
}

/// A ballot gets its number before its transaction is visible to others. If the first one is held up between
/// the two, a second ballot of the same N_e must not overtake it: the worker would count the second one
/// without knowing of the first.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_later_ballot_does_not_overtake_one_that_is_still_being_recorded() {
    let h = Harness::new().await;
    let tree = voting(&h).await;
    let first = ballot_proof(1, &tree, 0);
    let second = ballot_proof(1, &tree, 2);

    // Only this test's schema: whoever records a vote for choice 0 stops after its number was given, for as
    // long as the gate is held. The gate's key is the schema's own, so no other test waits on it.
    sqlx::raw_sql(
        "CREATE FUNCTION stop_at_gate() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
           PERFORM pg_advisory_xact_lock(hashtextextended(current_schema(), 99)); RETURN NULL; \
         END $$; \
         CREATE TRIGGER gate AFTER INSERT ON ballots FOR EACH ROW WHEN (NEW.vote = 0) \
           EXECUTE FUNCTION stop_at_gate();",
    )
    .execute(&h.db.pool)
    .await
    .unwrap();
    let mut gate = h.db.pool.begin().await.unwrap();
    let keeper: i32 = sqlx::query_scalar(
        "SELECT pg_backend_pid() FROM pg_advisory_xact_lock(hashtextextended(current_schema(), 99))",
    )
    .fetch_one(&mut *gate)
    .await
    .unwrap();
    /// The connection that waits for `pid`, if any.
    async fn waits_for(h: &Harness, pid: i32) -> Option<i32> {
        sqlx::query_scalar(
            "SELECT pid FROM pg_stat_activity WHERE $1 = ANY(pg_blocking_pids(pid)) LIMIT 1",
        )
        .bind(pid)
        .fetch_optional(&h.db.pool)
        .await
        .unwrap()
    }
    let pause = || tokio::time::sleep(std::time::Duration::from_millis(10));

    let overtaking = async {
        let recording = loop {
            if let Some(pid) = waits_for(&h, keeper).await {
                break pid;
            }
            pause().await;
        };
        let (_, waited) = tokio::join!(submit(&h, 1, 2, &second), async {
            // The second ballot waits for the first, or it is recorded already.
            let waited = loop {
                if waits_for(&h, recording).await.is_some() {
                    break true;
                }
                if h.count("SELECT count(*) FROM ballots").await > 0 {
                    break false;
                }
                pause().await;
            };
            h.process_all().await;
            gate.rollback().await.unwrap();
            waited
        });
        waited
    };
    let all = async { tokio::join!(submit(&h, 1, 0, &first), overtaking) };
    let (_, waited) = tokio::time::timeout(std::time::Duration::from_secs(60), all)
        .await
        .expect("no ballot waits for ever");
    h.process_all().await;

    let [a, b] = seqs(&h, 1).await[..] else {
        panic!("two ballots")
    };
    assert_eq!(row(&h, a).await, ("verified".into(), Some(true)));
    assert_eq!(row(&h, b).await.0, "rejected");
    assert!(waited, "the second ballot was recorded first");
    verify_receipt(
        &status(&h, 1).await,
        h.server.public_key(),
        &election(),
        &voter(1).nullifier(&election()),
        Vote(0),
    )
    .unwrap();
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn once_a_ballot_counts_no_other_proof_of_its_nullifier_is_verified() {
    let h = Harness::new().await;
    let tree = voting(&h).await;

    // Three ballots wait: the first is valid, and so is the third. The second carries a proof for another
    // vote; verified, it would be `invalid_proof`.
    let valid = ballot_proof(2, &tree, 0);
    submit(&h, 2, 0, &valid).await;
    submit(&h, 2, 1, &valid).await;
    submit(&h, 2, 2, &ballot_proof(2, &tree, 2)).await;
    let [a, b, c] = seqs(&h, 2).await[..] else {
        panic!("three ballots")
    };

    // One job, the first ballot's: it counts, and the others are decided with it, unverified.
    let held = (hold_job(&h, b).await, hold_job(&h, c).await);
    assert!(zkv_verifier_worker::process_one(&h.worker).await.unwrap());
    assert_eq!(row(&h, a).await, ("verified".into(), Some(true)));
    held.0.rollback().await.unwrap();
    held.1.rollback().await.unwrap();
    // Their own jobs then have nothing left to do.
    h.process_all().await;

    // A ballot recorded while the first one was being counted: the server's check came too early to refuse
    // it. Its proof would not verify either, and is not looked at.
    let mut tx = h.db.pool.begin().await.unwrap();
    let late: i64 = sqlx::query_scalar(
        "INSERT INTO ballots (election_id, nullifier, vote, proof) \
         SELECT election_id, nullifier, vote, proof FROM ballots WHERE seq = $1 RETURNING seq",
    )
    .bind(b)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    zkv_db::enqueue(
        &mut *tx,
        zkv_db::JobKind::VerifyBallot,
        &serde_json::json!({ "seq": late }),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    h.process_all().await;

    for seq in [b, c, late] {
        let refused: (String, Option<String>, Option<bool>) =
            sqlx::query_as("SELECT state, reject_reason, proof_valid FROM ballots WHERE seq = $1")
                .bind(seq)
                .fetch_one(&h.db.pool)
                .await
                .unwrap();
        assert_eq!(
            refused,
            ("rejected".into(), Some("duplicate".into()), None),
            "ballot {seq}"
        );
    }
    assert_eq!(
        h.count("SELECT count(*) FROM jobs WHERE kind = 'verify_ballot'")
            .await,
        0
    );
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn closing_deletes_rejected_proofs_and_queues_the_ballots() {
    let mut h = Harness::new().await;
    let tree = voting(&h).await;
    h.start_worker();
    let key = election().to_bytes().to_vec();

    // Votes: voter 1 → 0; voter 2 → 1 after an invalid try; voter 3 → 1.
    assert_eq!(
        decided(&h, 1, 0, &ballot_proof(1, &tree, 0)).await.state,
        BallotState::Verified
    );
    let p2 = ballot_proof(2, &tree, 1);
    assert_eq!(
        decided(&h, 2, 2, &p2).await.state,
        BallotState::Rejected(BallotRejection::InvalidProof)
    );
    assert_eq!(decided(&h, 2, 1, &p2).await.state, BallotState::Verified);
    assert_eq!(
        decided(&h, 3, 1, &ballot_proof(3, &tree, 1)).await.state,
        BallotState::Verified
    );

    // While voting runs: turnout yes, per-choice counts no.
    let t = turnout(&h.db.pool, &key).await.unwrap();
    assert_eq!((t.ballots.accepted, t.ballots.pending), (3, 0));
    assert_eq!(t.ballots.rejected["invalid_proof"], 1);
    assert_eq!(t.commitments.accepted, 3);
    assert_eq!(unofficial_tally(&h.db.pool, &key, 3).await.unwrap(), None);
    assert!(!h.arweave_items().await.contains(&"ballot-proof".to_owned()));

    // A ballot still pending at the end of voting holds the closing back.
    sqlx::query("INSERT INTO ballots (election_id, nullifier, vote) VALUES ($1, $2, 0)")
        .bind(&key)
        .bind(
            voter(4)
                .nullifier(&election())
                .digest()
                .to_bytes()
                .as_slice(),
        )
        .execute(&h.db.pool)
        .await
        .unwrap();
    h.set_time(VOTE_END);
    let late = post_json(&h, "/v1/ballots", &ballot_body(1, 0, &p2)).await;
    assert_eq!(late.code(), "wrong_phase");
    assert_eq!(h.tick().await.closed, 0);
    sqlx::query(
        "UPDATE ballots SET state = 'rejected', reject_reason = 'invalid_proof', proof_valid = false \
         WHERE state = 'pending'",
    )
    .execute(&h.db.pool)
    .await
    .unwrap();
    assert_eq!(h.tick().await.closed, 1);
    assert_eq!(h.tick().await.closed, 0);
    assert_eq!(h.phase().await, "counting");

    // S5.1: rejected proofs are gone, their reasons stay; counted proofs stay.
    assert_eq!(
        h.count("SELECT count(*) FROM ballots WHERE state = 'rejected' AND proof IS NOT NULL")
            .await,
        0
    );
    assert_eq!(
        h.count("SELECT count(*) FROM ballots WHERE state = 'rejected'")
            .await,
        2
    );
    assert_eq!(
        h.count("SELECT count(*) FROM ballots WHERE state = 'verified' AND proof IS NOT NULL")
            .await,
        3
    );
    // S5.2: one upload per counted ballot, then the list; the per-choice count is available now.
    let items = h.arweave_items().await;
    assert_eq!(
        items[items.len() - 4..],
        [
            "ballot-proof",
            "ballot-proof",
            "ballot-proof",
            "ballot-list"
        ]
    );
    // Faz 8: the proofs are queued in N_e order, never in the order they were cast, and each one is the
    // counted ballot's (N_e, vote, proof).
    let counted: Vec<(Vec<u8>, i32, Vec<u8>)> =
        sqlx::query_as("SELECT nullifier, vote, proof FROM ballots WHERE state = 'verified'")
            .fetch_all(&h.db.pool)
            .await
            .unwrap();
    let mut expected: Vec<(Nullifier, Vote, Vec<u8>)> = counted
        .into_iter()
        .map(|(n, v, p)| {
            (
                Nullifier(Digest::from_bytes(&n).unwrap()),
                Vote(v as u32),
                p,
            )
        })
        .collect();
    expected.sort_by_key(|e| e.0);
    let proofs = h.arweave_payloads("ballot-proof").await;
    assert_eq!(proofs.len(), expected.len());
    for ((proof_id, payload), (n, vote, proof)) in proofs.iter().zip(&expected) {
        let item = BallotProofItem::from_bytes(payload).unwrap();
        assert_eq!(proof_id.as_deref(), Some(n.0.to_bytes().as_slice()));
        assert_eq!(
            (item.election_id, item.nullifier, item.vote),
            (election(), *n, *vote)
        );
        assert_eq!(&item.proof.0, proof);
    }
    let list = h.arweave_payloads("ballot-list").await;
    let list = BallotList::from_bytes(&list[0].1).unwrap();
    assert_eq!(
        list.pairs(),
        expected
            .iter()
            .map(|(n, v, _)| (*n, *v))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        unofficial_tally(&h.db.pool, &key, 3).await.unwrap(),
        Some(vec![1, 2, 0])
    );

    let values: Vec<Vec<u8>> = (1..=4)
        .flat_map(|b| {
            [
                voter(b).nullifier(&election()).digest().to_bytes().to_vec(),
                voter(b)
                    .commitment(&election())
                    .digest()
                    .to_bytes()
                    .to_vec(),
            ]
        })
        .collect();
    h.assert_logs_do_not_contain(&values);
    h.cleanup().await;
}
