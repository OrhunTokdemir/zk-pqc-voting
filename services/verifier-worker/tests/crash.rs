// SPDX-License-Identifier: MIT OR Apache-2.0

//! The verifier worker as a real process, killed with SIGKILL in the middle of its work and started
//! again (docs/decisions.md, "Faz 5"): every recorded commitment and ballot is still decided, each
//! exactly as the rules say (the first valid ballot of an N_e counts, an invalid one does not use it
//! up, a C_e is accepted once), every receipt verifies, no job is left, and nothing the worker printed
//! carries an N_e, a C_e or a proof (hex or base64).

use std::io::{Read as _, Write as _};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::json;
use sqlx::PgPool;
use zk_pqc_voting_verifier_worker::{Worker, run, stderr_log};
use zkv_circuits::stark::{BallotInput, PermitInput, prove_ballot, prove_permit, serialize};
use zkv_core::codec::{from_canonical_bytes, to_canonical_bytes};
use zkv_core::manifest::{
    ArweaveSettings, Candidate, EthereumSettings, FORMAT_VERSION, Manifest, ManifestKeys,
    NamedAddress, Schedule, SolanaAddress, VoterCriteria,
};
use zkv_core::merkle::MerkleTree;
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::statement::{EligibilityRoot, Permit, Receipt, Signed, VotingRoot};
use zkv_core::{ElectionId, Secret, Vote};
use zkv_db::testing::TestDb;
use zkv_db::{Database, JobKind};
use zkv_pq_crypto::mldsa::{Seed, SigningKey};

const NEEDS_DB: &str = "PostgreSQL is not reachable: run `make db-up` (or use `make test-db`)";
/// Environment variable telling [`worker_child`] which schema to work on.
const CHILD_SCHEMA: &str = "ZKV_VERIFIER_CRASH_SCHEMA";
const DEPTH: u8 = 3;

/// Public test keys from fixed seeds: 1 = e-Devlet, 2 = admin, 3 = voting server.
fn key(b: u8) -> SigningKey {
    SigningKey::from_seed(&Seed::from_bytes([b; 32])).unwrap()
}

fn election() -> ElectionId {
    ElectionId::from_bytes(&[5; 28]).unwrap()
}

fn voter(b: u8) -> Secret {
    Secret::from_bytes([b; 32])
}

fn manifest() -> Manifest {
    let t = 1_800_000_000;
    Manifest {
        format_version: FORMAT_VERSION,
        election_id: election(),
        name: "Çökme testi".into(),
        candidates: (1..=2)
            .map(|n| Candidate {
                number: n,
                name: format!("Aday {n}"),
                description: String::new(),
                image: None,
            })
            .collect(),
        blank_vote: true,
        voter_criteria: VoterCriteria {
            min_age: 18,
            max_age: None,
            provinces: vec![],
        },
        schedule: Schedule {
            registration_cutoff: t,
            preparation_start: t,
            preparation_end: t + 10,
            voting_start: t + 20,
            voting_end: t + 30,
        },
        tree_depth: DEPTH,
        proof_profile: zkv_core::manifest::ProofProfile::BabyBear4 { group_size: 2 },
        ethereum: EthereumSettings {
            profile: EthProfile::Anvil,
            chain_id: 31_337,
            contracts: vec![NamedAddress {
                name: "proof-registry".into(),
                address: zkv_core::manifest::EthAddress([2; 20]),
            }],
            // Anvil's public test account #0.
            institution_address: "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266"
                .parse()
                .unwrap(),
        },
        arweave: ArweaveSettings {
            profile: ArweaveProfile::Arlocal,
            publisher: SolanaAddress([7; 32]),
        },
        keys: ManifestKeys {
            e_devlet: key(1).public_key().clone(),
            admin: key(2).public_key().clone(),
            server: key(3).public_key().clone(),
        },
    }
}

fn permit(b: u8, signer: &SigningKey) -> Vec<u8> {
    let p = Signed::sign(
        Permit {
            election_id: election(),
            commitment: voter(b).commitment(&election()),
        },
        signer,
    )
    .unwrap();
    to_canonical_bytes(&p).unwrap()
}

/// Inserts a commitment of voter `b` with its job.
async fn add_commitment(pool: &PgPool, b: u8, permit: Vec<u8>, proof: &[u8]) {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO commitments (election_id, commitment, permit, proof) VALUES ($1, $2, $3, $4) \
         RETURNING id",
    )
    .bind(election().to_bytes().as_slice())
    .bind(
        voter(b)
            .commitment(&election())
            .digest()
            .to_bytes()
            .as_slice(),
    )
    .bind(permit)
    .bind(proof)
    .fetch_one(pool)
    .await
    .unwrap();
    zkv_db::enqueue(pool, JobKind::VerifyCommitment, &json!({ "id": id }))
        .await
        .unwrap();
}

/// Inserts a ballot of voter `b` with its job and returns its sequence number.
async fn add_ballot(pool: &PgPool, b: u8, vote: i32, proof: &[u8]) -> i64 {
    let seq: i64 = sqlx::query_scalar(
        "INSERT INTO ballots (election_id, nullifier, vote, proof) VALUES ($1, $2, $3, $4) \
         RETURNING seq",
    )
    .bind(election().to_bytes().as_slice())
    .bind(
        voter(b)
            .nullifier(&election())
            .digest()
            .to_bytes()
            .as_slice(),
    )
    .bind(vote)
    .bind(proof)
    .fetch_one(pool)
    .await
    .unwrap();
    zkv_db::enqueue(pool, JobKind::VerifyBallot, &json!({ "seq": seq }))
        .await
        .unwrap();
    seq
}

/// An election in voting with an eligibility tree (voters 1–3), a voting tree (the same voters'
/// C_e), and recorded work: three commitments and five ballots, each with its job. Returns every
/// value that must never appear in a log, and the ballots' sequence numbers.
async fn prepare(pool: &PgPool) -> (Vec<Vec<u8>>, Vec<i64>) {
    let e = election();
    let m = manifest();
    let signed = m.clone().sign(&key(2)).unwrap();

    let eligible: Vec<_> = (1..=3)
        .map(|b| *voter(b).registration_key().eligibility_leaf(&e).digest())
        .collect();
    let etree = MerkleTree::build_sorted(eligible, usize::from(DEPTH)).unwrap();
    let eroot = Signed::sign(
        EligibilityRoot {
            election_id: e,
            root: etree.root(),
            leaf_count: 3,
            tree_depth: DEPTH,
        },
        &key(1),
    )
    .unwrap();
    let committed: Vec<_> = (1..=3).map(|b| *voter(b).commitment(&e).digest()).collect();
    let vtree = MerkleTree::build_sorted(committed, usize::from(DEPTH)).unwrap();
    let vroot = Signed::sign(
        VotingRoot {
            election_id: e,
            root: vtree.root(),
            leaf_count: 3,
            tree_depth: DEPTH,
        },
        &key(2),
    )
    .unwrap();
    sqlx::query(
        "INSERT INTO elections (election_id, manifest, phase, registration_cutoff, \
             preparation_start, preparation_end, voting_start, voting_end, eligibility_root, \
             eligibility_leaves, voting_root) \
         VALUES ($1, $2, 'voting', 0, 0, 10, 20, 30, $3, $4, $5)",
    )
    .bind(e.to_bytes().as_slice())
    .bind(signed.to_canonical_bytes().unwrap())
    .bind(to_canonical_bytes(&eroot).unwrap())
    .bind(
        etree.leaves()[..3]
            .iter()
            .flat_map(|d| d.to_bytes())
            .collect::<Vec<u8>>(),
    )
    .bind(to_canonical_bytes(&vroot).unwrap())
    .execute(pool)
    .await
    .unwrap();

    // Proof 1 of voter 1; proof 2 of voters 1 (votes 0 and 1), 2 (vote 1) and 3 (vote 2).
    let s1 = voter(1);
    let leaf = *s1.registration_key().eligibility_leaf(&e).digest();
    let (p1, _) = prove_permit(&PermitInput {
        secret: &s1,
        election_id: &e,
        path: &etree.path(etree.position(&leaf).unwrap()).unwrap(),
        eligibility_root: etree.root(),
    })
    .unwrap();
    let permit_proof = serialize(&p1);
    let ballot = |b: u8, vote: u32| {
        let s = voter(b);
        let c = *s.commitment(&e).digest();
        let (p, _) = prove_ballot(&BallotInput {
            secret: &s,
            election_id: &e,
            path: &vtree.path(vtree.position(&c).unwrap()).unwrap(),
            voting_root: vtree.root(),
            vote: Vote(vote),
            choices: m.choice_count(),
        })
        .unwrap();
        serialize(&p)
    };
    let (b1v0, b1v1, b2v1, b3v2) = (ballot(1, 0), ballot(1, 1), ballot(2, 1), ballot(3, 2));

    // Commitments: voter 1 twice (one is the duplicate), voter 2 with a permit e-Devlet did not sign.
    add_commitment(pool, 1, permit(1, &key(1)), &permit_proof).await;
    add_commitment(pool, 1, permit(1, &key(1)), &permit_proof).await;
    add_commitment(pool, 2, permit(2, &key(9)), &permit_proof).await;
    // Ballots: voter 1 votes 0 then 1 (the second is the duplicate); voter 2 first sends vote 2 with
    // the proof for vote 1 (invalid), then the valid vote 1; voter 3 votes 2.
    let seqs = vec![
        add_ballot(pool, 1, 0, &b1v0).await,
        add_ballot(pool, 1, 1, &b1v1).await,
        add_ballot(pool, 2, 2, &b2v1).await,
        add_ballot(pool, 2, 1, &b2v1).await,
        add_ballot(pool, 3, 2, &b3v2).await,
    ];

    let mut secret_values: Vec<Vec<u8>> = (1..=3)
        .flat_map(|b| {
            [
                voter(b).nullifier(&e).digest().to_bytes().to_vec(),
                voter(b).commitment(&e).digest().to_bytes().to_vec(),
            ]
        })
        .collect();
    secret_values.extend([permit_proof[..48].to_vec(), b1v0[..48].to_vec()]);
    (secret_values, seqs)
}

/// Not a test of its own: [`a_killed_worker_loses_nothing`] runs this test binary again as a child
/// process with only this test selected and [`CHILD_SCHEMA`] set; the child is the worker, logging to
/// standard error as the real binary does. Without the variable (a normal test run) it does nothing.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn worker_child() {
    let Ok(schema) = std::env::var(CHILD_SCHEMA) else {
        return;
    };
    let t = TestDb::attach(Database::Voting, &schema).await.unwrap();
    let worker = Arc::new(Worker {
        pool: t.pool.clone(),
        signer: key(3),
        log: stderr_log(),
    });
    // Runs until the parent kills the process.
    run(worker, 2).await.unwrap();
}

fn start_child(schema: &str) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["worker_child", "--exact", "--ignored", "--nocapture"])
        .env(CHILD_SCHEMA, schema)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

/// Kills the child with SIGKILL (no cleanup code runs) and returns what it wrote to standard error.
fn kill(mut child: Child) -> String {
    child.kill().unwrap();
    child.wait().unwrap();
    let mut err = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    err
}

async fn count(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

async fn wait_until(pool: &PgPool, sql: &'static str, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(120);
    while count(pool, sql).await == 0 {
        assert!(Instant::now() < deadline, "timed out waiting: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn ballot_state(pool: &PgPool, seq: i64) -> (String, Option<String>) {
    sqlx::query_as("SELECT state, reject_reason FROM ballots WHERE seq = $1")
        .bind(seq)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_killed_worker_loses_nothing() {
    let t = TestDb::new(Database::Voting).await.expect(NEEDS_DB);
    let (secret_values, seqs) = prepare(&t.pool).await;
    assert_eq!(count(&t.pool, "SELECT count(*) FROM jobs").await, 8);

    // First worker: killed as soon as it has decided something, with other jobs in its hands.
    let first = start_child(t.schema());
    wait_until(
        &t.pool,
        "SELECT (SELECT count(*) FROM ballots WHERE state <> 'pending') \
              + (SELECT count(*) FROM commitments WHERE state <> 'pending')",
        "a first decision",
    )
    .await;
    let mut logs = kill(first);

    // Second worker: finishes the work.
    let second = start_child(t.schema());
    wait_until(
        &t.pool,
        "SELECT ((SELECT count(*) FROM jobs) = 0 \
            AND NOT EXISTS (SELECT 1 FROM ballots WHERE state = 'pending') \
            AND NOT EXISTS (SELECT 1 FROM commitments WHERE state = 'pending'))::int::int8",
        "every decision",
    )
    .await;
    logs.push_str(&kill(second));

    // Commitments: one acceptance, one duplicate, one bad permit.
    let states: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT state, reject_reason FROM commitments ORDER BY state, reject_reason",
    )
    .fetch_all(&t.pool)
    .await
    .unwrap();
    assert_eq!(
        states,
        [
            ("accepted".into(), None),
            ("rejected".into(), Some("bad_permit".into())),
            ("rejected".into(), Some("duplicate".into())),
        ]
    );
    // Ballots: the first valid ballot of each N_e counts.
    let expected = [
        ("verified", None),
        ("rejected", Some("duplicate")),
        ("rejected", Some("invalid_proof")),
        ("verified", None),
        ("verified", None),
    ];
    for (seq, (state, reason)) in seqs.iter().zip(expected) {
        assert_eq!(
            ballot_state(&t.pool, *seq).await,
            (state.to_owned(), reason.map(str::to_owned)),
            "ballot {seq}"
        );
    }
    // Every receipt verifies under the server key and matches its row.
    let receipts: Vec<(Vec<u8>, i32, Vec<u8>)> = sqlx::query_as(
        "SELECT nullifier, vote, receipt FROM ballots WHERE state = 'verified' ORDER BY seq",
    )
    .fetch_all(&t.pool)
    .await
    .unwrap();
    assert_eq!(receipts.len(), 3);
    for (n, vote, bytes) in receipts {
        let signed: Signed<Receipt> = from_canonical_bytes(&bytes).unwrap();
        let r = signed.verify(key(3).public_key()).unwrap();
        assert_eq!(r.nullifier.digest().to_bytes().as_slice(), n.as_slice());
        assert_eq!(r.vote, Vote(vote as u32));
        assert!(r.is_consistent());
    }
    assert_eq!(count(&t.pool, "SELECT count(*) FROM jobs").await, 0);

    // Nothing printed names a voter's value.
    for v in &secret_values {
        let hex: String = v.iter().map(|b| format!("{b:02x}")).collect();
        let b64 = base64::engine::general_purpose::STANDARD.encode(v);
        assert!(
            !logs.contains(&hex),
            "worker output contains a voter value (hex)"
        );
        assert!(
            !logs.contains(&b64),
            "worker output contains a voter value (base64)"
        );
    }
    std::io::stdout().flush().unwrap();
    t.cleanup().await.unwrap();
}
