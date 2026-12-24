// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the panel is told about the elections: the gates wait for signatures, numbers per candidate stay
//! closed (403) until the election is, counts never name a voter, failed jobs are put back once, and
//! everything the administration does is in the audit log.

mod common;

use axum::http::StatusCode;
use common::{Harness, STEP_WEI, manifest};
use serde_json::json;
use zkv_api::admin::{
    AllowSpendingRequest, AuditPage, ElectionDetail, ElectionSummaries, EmptyRequest, FailedJobs,
    Gates, ResultFiles, SignatureGate, TallyResponse,
};
use zkv_api::voting::ElectionPhase;
use zkv_core::codec::to_canonical_bytes;
use zkv_core::statement::{ElectionResult, EligibilityRoot, Signed};
use zkv_core::{Digest, ElectionId};
use zkv_db::JobKind;

const ELECTIONS: &str = "/v1/admin/elections";

async fn detail(h: &Harness, s: &str, id: &ElectionId) -> ElectionDetail {
    let a = h
        .get(&format!("{ELECTIONS}/{}", id.to_hex()), Some(s))
        .await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    a.json()
}

/// A ballot row in `state` for `vote`; `n` is its N_e.
async fn ballot(h: &Harness, id: &ElectionId, n: u8, vote: i32, state: &str) {
    let counted = !matches!(state, "pending" | "rejected");
    sqlx::query(
        "INSERT INTO ballots (election_id, nullifier, vote, state, reject_reason, proof_valid, receipt) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(id.to_bytes().as_slice())
    .bind([n; 32].as_slice())
    .bind(vote)
    .bind(state)
    .bind((state == "rejected").then_some("invalid_proof"))
    .bind(counted.then_some(true))
    .bind(counted.then_some(&b"receipt"[..]))
    .execute(&h.db.pool)
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn gates_wait_for_the_administrations_signature() {
    let h = Harness::new().await;
    let s = h.session().await;
    let m = manifest(5);
    let id = m.election_id;
    let key = id.to_bytes();
    h.insert_election(&m, "registration").await;
    let gates = |root, result| Gates {
        voting_root: root,
        result,
    };
    use SignatureGate::{NotReady, Signed as Done, Waiting};

    let d = detail(&h, &s, &id).await;
    assert_eq!(d.manifest, m);
    assert_eq!((d.phase, d.eligible), (ElectionPhase::Registration, None));
    assert_eq!(d.gates, gates(NotReady, NotReady));

    // e-Devlet's signed list is in, then the voting tree is frozen: the first gate waits.
    let eligibility = Signed::sign(
        EligibilityRoot {
            election_id: id,
            root: Digest::from_bytes(&[0; 32]).unwrap(),
            leaf_count: 7,
            tree_depth: 3,
        },
        &common::key(1),
    )
    .unwrap();
    sqlx::query(
        "UPDATE elections SET phase = 'preparation', eligibility_root = $2, eligibility_leaves = '' \
         WHERE election_id = $1",
    )
    .bind(key.as_slice())
    .bind(to_canonical_bytes(&eligibility).unwrap())
    .execute(&h.db.pool)
    .await
    .unwrap();
    assert_eq!(detail(&h, &s, &id).await.eligible, Some(7));
    sqlx::query("INSERT INTO voting_trees (election_id, draft, leaves) VALUES ($1, 'd', '')")
        .bind(key.as_slice())
        .execute(&h.db.pool)
        .await
        .unwrap();
    assert_eq!(detail(&h, &s, &id).await.gates, gates(Waiting, NotReady));
    sqlx::query("UPDATE elections SET voting_root = 'signed' WHERE election_id = $1")
        .bind(key.as_slice())
        .execute(&h.db.pool)
        .await
        .unwrap();
    assert_eq!(detail(&h, &s, &id).await.gates, gates(Done, NotReady));

    // Aggregated: the second gate waits.
    h.set_phase(&id, "counting").await;
    insert_result(&h, &id, None).await;
    assert_eq!(detail(&h, &s, &id).await.gates, gates(Done, Waiting));
    sign_result(&h, &id).await;
    assert_eq!(detail(&h, &s, &id).await.gates, gates(Done, Done));

    // The list says the same, and orders by the end of voting.
    let mut later = manifest(6);
    later.schedule.voting_end += 1_000;
    h.insert_election(&later, "registration").await;
    let list: ElectionSummaries = h.get(ELECTIONS, Some(&s)).await.json();
    let seen: Vec<_> = list
        .elections
        .iter()
        .map(|e| (e.election_id, e.phase, e.gates))
        .collect();
    assert_eq!(
        seen,
        [
            (
                later.election_id,
                ElectionPhase::Registration,
                gates(NotReady, NotReady)
            ),
            (id, ElectionPhase::Counting, gates(Done, Done)),
        ]
    );
    h.cleanup().await;
}

fn result(id: &ElectionId) -> ElectionResult {
    ElectionResult {
        election_id: *id,
        tally: vec![2, 1, 0],
        eligible: 7,
        commitments: 5,
        valid_ballots: 3,
        receipt_commitment: Digest::from_bytes(&[0; 32]).unwrap(),
    }
}

async fn insert_result(h: &Harness, id: &ElectionId, signed: Option<Vec<u8>>) {
    sqlx::query(
        "INSERT INTO results (election_id, tally, eligible, commitments, valid_ballots, \
                              receipt_commitment, signed_result) VALUES ($1, '{2,1,0}', 7, 5, 3, $2, $3)",
    )
    .bind(id.to_bytes().as_slice())
    .bind([0u8; 32].as_slice())
    .bind(signed)
    .execute(&h.db.pool)
    .await
    .unwrap();
}

async fn sign_result(h: &Harness, id: &ElectionId) {
    let signed = Signed::sign(result(id), &h.admin).unwrap();
    sqlx::query("UPDATE results SET signed_result = $2 WHERE election_id = $1")
        .bind(id.to_bytes().as_slice())
        .bind(to_canonical_bytes(&signed).unwrap())
        .execute(&h.db.pool)
        .await
        .unwrap();
}

/// A **BabyBear⁸** election (docs/decisions.md, "Faz 11b"): e-Devlet's root and the signed result are the
/// wide statements, and the panel gets them as such (the result's receipt commitment is 120 hex characters).
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_babybear8_election_shows_its_wide_root_and_result() {
    use zkv_core::field::WideDigest;
    use zkv_core::statement::wide;

    let h = Harness::new().await;
    let s = h.session().await;
    let mut m = manifest(6);
    m.proof_profile = zkv_core::manifest::ProofProfile::BabyBear8;
    let id = m.election_id;
    h.insert_election(&m, "registration").await;
    let eligibility = Signed::sign(
        wide::EligibilityRoot {
            election_id: id,
            root: WideDigest::ZERO,
            leaf_count: 4,
            tree_depth: 3,
        },
        &common::key(1),
    )
    .unwrap();
    sqlx::query(
        "UPDATE elections SET phase = 'counting', eligibility_root = $2, eligibility_leaves = '' \
         WHERE election_id = $1",
    )
    .bind(id.to_bytes().as_slice())
    .bind(to_canonical_bytes(&eligibility).unwrap())
    .execute(&h.db.pool)
    .await
    .unwrap();
    assert_eq!(detail(&h, &s, &id).await.eligible, Some(4));

    let result = wide::ElectionResult {
        election_id: id,
        tally: vec![0, 0, 0],
        eligible: 4,
        commitments: 2,
        valid_ballots: 0,
        receipt_commitment: WideDigest::ZERO,
    };
    sqlx::query(
        "INSERT INTO results (election_id, tally, eligible, commitments, valid_ballots, \
                              receipt_commitment, signed_result) VALUES ($1, '{0,0,0}', 4, 2, 0, $2, $3)",
    )
    .bind(id.to_bytes().as_slice())
    .bind([0u8; 60].as_slice())
    .bind(to_canonical_bytes(&Signed::sign(result.clone(), &h.admin).unwrap()).unwrap())
    .execute(&h.db.pool)
    .await
    .unwrap();
    let a = h
        .get(&format!("{ELECTIONS}/{}/tally", id.to_hex()), Some(&s))
        .await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    assert!(a.text().contains(&"0".repeat(120)));
    let t: TallyResponse = a.json();
    let Some(zkv_api::wide::Profiled::Wide(signed)) = t.signed else {
        panic!("a BabyBear⁸ election's result: {:?}", t.signed);
    };
    assert_eq!(signed.statement, result);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn numbers_per_candidate_are_closed_until_the_election_is() {
    let h = Harness::new().await;
    let s = h.session().await;
    let m = manifest(5);
    let id = m.election_id;
    h.insert_election(&m, "voting").await;
    for (n, vote, state) in [
        (1, 0, "stored"),
        (2, 0, "verified"),
        (3, 1, "stored"),
        (4, 2, "pending"),
        (5, 2, "rejected"),
    ] {
        ballot(&h, &id, n, vote, state).await;
    }
    let folder = h.folder.join("results").join(id.to_hex());
    std::fs::create_dir_all(folder.join("groups")).unwrap();
    std::fs::write(folder.join("election.json"), "{}").unwrap();
    std::fs::write(folder.join("groups/group-0.bin"), [1, 2, 3]).unwrap();
    std::fs::write(folder.join("secret.txt"), "not a result file").unwrap();
    std::fs::write(h.folder.join("results/outside.json"), "{}").unwrap();

    let base = format!("{ELECTIONS}/{}", id.to_hex());
    let closed = [
        format!("{base}/tally"),
        format!("{base}/result-files"),
        format!("{base}/result-files/election.json"),
    ];
    for phase in ["registration", "preparation", "voting"] {
        h.set_phase(&id, phase).await;
        for path in &closed {
            let a = h.get(path, Some(&s)).await;
            assert_eq!(
                (a.status, a.code().as_str()),
                (StatusCode::FORBIDDEN, "forbidden"),
                "{phase}: {path}"
            );
        }
        // The detail counts ballots, and says nothing about the votes.
        let a = h.get(&base, Some(&s)).await;
        let d: ElectionDetail = a.json();
        assert_eq!((d.ballots.accepted, d.ballots.pending), (3, 1));
        assert_eq!(d.ballots.rejected["invalid_proof"], 1);
        assert!(!a.text().contains("tally") && !a.text().contains(&"01".repeat(32)));
    }

    h.set_phase(&id, "counting").await;
    let t: TallyResponse = h.get(&closed[0], Some(&s)).await.json();
    assert_eq!((t.unofficial, t.signed), (vec![2, 1, 0], None));
    insert_result(&h, &id, None).await;
    sign_result(&h, &id).await;
    let t: TallyResponse = h.get(&closed[0], Some(&s)).await.json();
    let Some(zkv_api::wide::Profiled::Narrow(signed)) = t.signed else {
        panic!("a BabyBear⁴ election's result: {:?}", t.signed);
    };
    assert_eq!(signed.statement, result(&id));

    let files: ResultFiles = h.get(&closed[1], Some(&s)).await.json();
    let names: Vec<_> = files
        .files
        .iter()
        .map(|f| (f.name.as_str(), f.size))
        .collect();
    assert_eq!(names, [("election.json", 2), ("groups/group-0.bin", 3)]);
    let a = h
        .get(&format!("{base}/result-files/groups/group-0.bin"), Some(&s))
        .await;
    assert_eq!(
        (a.status, a.body.as_ref()),
        (StatusCode::OK, &[1, 2, 3][..])
    );
    // Names the folder does not list lead nowhere.
    for name in [
        "secret.txt",
        "../outside.json",
        "%2e%2e/outside.json",
        "groups/..%2f..%2foutside.json",
        "%2Fetc%2Fpasswd",
        "groups",
    ] {
        let a = h
            .get(&format!("{base}/result-files/{name}"), Some(&s))
            .await;
        assert_eq!(a.status, StatusCode::NOT_FOUND, "{name}");
    }
    // Closed, but another election's folder does not exist yet.
    let other = manifest(6);
    h.insert_election(&other, "counting").await;
    let a = h
        .get(
            &format!("{ELECTIONS}/{}/result-files", other.election_id.to_hex()),
            Some(&s),
        )
        .await;
    assert_eq!(a.code(), "wrong_phase");
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_failed_job_goes_back_into_the_queue() {
    let h = Harness::new().await;
    let s = h.session().await;
    let m = manifest(5);
    let id = m.election_id;
    h.insert_election(&m, "voting").await;
    ballot(&h, &id, 0xAB, 0, "pending").await;
    let seq: i64 = sqlx::query_scalar("SELECT seq FROM ballots")
        .fetch_one(&h.db.pool)
        .await
        .unwrap();
    let mut jobs = Vec::new();
    for (kind, payload) in [
        (JobKind::VerifyBallot, json!({ "seq": seq })),
        (JobKind::ChainWrite, json!({ "election_id": id.to_hex() })),
        (JobKind::VerifyBallot, json!({ "seq": seq })),
    ] {
        jobs.push(zkv_db::enqueue(&h.db.pool, kind, &payload).await.unwrap());
    }
    // The third one still runs.
    sqlx::query(
        "UPDATE jobs SET failed = true, attempts = 5, last_error = 'rpc_timeout' WHERE id <> $1",
    )
    .bind(jobs[2])
    .execute(&h.db.pool)
    .await
    .unwrap();

    let a = h.get("/v1/admin/jobs/failed", Some(&s)).await;
    // The ballot's row number and N_e stay in the database.
    assert!(!a.text().contains("seq") && !a.text().contains("abab"));
    let failed: FailedJobs = a.json();
    let seen: Vec<_> = failed
        .jobs
        .iter()
        .map(|j| (j.id, j.kind.as_str(), j.election_id, j.attempts))
        .collect();
    assert_eq!(
        seen,
        [
            (jobs[0], "verify_ballot", Some(id), 5),
            (jobs[1], "chain_write", Some(id), 5),
        ]
    );

    let requeue = |job: i64| format!("/v1/admin/jobs/{job}/requeue");
    let a = h
        .post(&requeue(jobs[0]), Some(&s), &EmptyRequest::default())
        .await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    // Once is enough; a job that did not fail, or does not exist, is not touched.
    for job in [jobs[0], jobs[2], 999_999] {
        let a = h
            .post(&requeue(job), Some(&s), &EmptyRequest::default())
            .await;
        assert_eq!(a.status, StatusCode::NOT_FOUND);
    }
    let taken = zkv_db::take(&h.db.pool, &[JobKind::VerifyBallot])
        .await
        .unwrap()
        .unwrap();
    assert_eq!((taken.id(), taken.attempts()), (jobs[0], 0));
    drop(taken);

    let page: AuditPage = h.get("/v1/admin/audit", Some(&s)).await.json();
    let newest = &page.entries[0];
    assert_eq!(
        (newest.action.as_str(), newest.election_id, page.more),
        ("requeue_job", Some(id), false)
    );
    assert_eq!(newest.detail["kind"], "verify_ballot");
    assert_eq!(newest.detail["last_error"], "rpc_timeout");
    assert_eq!(
        newest.actor.as_deref(),
        Some(hex::encode(h.state.admin_hash).as_str())
    );
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_audit_log_is_read_in_pages() {
    let h = Harness::new().await;
    let s = h.session().await;
    sqlx::query(
        "INSERT INTO audit_log (action) SELECT 'phase_change' FROM generate_series(1, 150)",
    )
    .execute(&h.db.pool)
    .await
    .unwrap();
    let first: AuditPage = h.get("/v1/admin/audit", Some(&s)).await.json();
    assert_eq!((first.entries.len(), first.more), (100, true));
    assert!(first.entries.windows(2).all(|w| w[0].id > w[1].id));
    let last = first.entries.last().unwrap().id;
    let second: AuditPage = h
        .get(&format!("/v1/admin/audit?before={last}"), Some(&s))
        .await
        .json();
    // The two entries of the login are the oldest.
    assert_eq!((second.entries.len(), second.more), (52, false));
    assert_eq!(second.entries.last().unwrap().action, "login_link");

    // By election and by action, alone and together, in pages as well.
    sqlx::query(
        "INSERT INTO audit_log (action, election_id) \
         SELECT CASE WHEN n % 2 = 0 THEN 'phase_change' ELSE 'sign_result' END, \
                decode(repeat(CASE WHEN n <= 120 THEN '05' ELSE '06' END, 28), 'hex') \
         FROM generate_series(1, 130) n",
    )
    .execute(&h.db.pool)
    .await
    .unwrap();
    let five = "05".repeat(28);
    for (filter, expected) in [
        (format!("election_id={five}"), (100, true)),
        (
            format!("election_id={five}&action=sign_result"),
            (60, false),
        ),
        ("action=sign_result".into(), (65, false)),
        ("action=login".into(), (1, false)),
        ("action=sign_voting_root".into(), (0, false)),
    ] {
        let page: AuditPage = h
            .get(&format!("/v1/admin/audit?{filter}"), Some(&s))
            .await
            .json();
        assert_eq!((page.entries.len(), page.more), expected, "{filter}");
        let action = filter.split_once("action=").map(|(_, a)| a);
        assert!(page.entries.iter().all(|e| {
            action.is_none_or(|a| e.action == a)
                && (!filter.contains("election_id")
                    || e.election_id.is_some_and(|id| id.to_hex() == five))
        }));
        if page.more {
            let last = page.entries.last().unwrap().id;
            let rest: AuditPage = h
                .get(&format!("/v1/admin/audit?{filter}&before={last}"), Some(&s))
                .await
                .json();
            assert_eq!((rest.entries.len(), rest.more), (20, false));
        }
    }
    // A filter that is not understood is refused, not ignored.
    for bad in [
        "action=Login",
        "action=",
        "election_id=05",
        "elction_id=1",
        "before=x",
    ] {
        let a = h.get(&format!("/v1/admin/audit?{bad}"), Some(&s)).await;
        assert_eq!(a.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    h.cleanup().await;
}

/// The open report (docs/decisions.md, "Faz 12"): counts, every recorded transaction and upload with their
/// totals, the local USD rates in tests; only with a session; no voter's value in it.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_report_sums_what_the_election_spent() {
    use zkv_api::admin::{ElectionReport, RateSource};
    use zkv_db::spending::{ChainTx, record_chain_tx};

    let h = Harness::new().await;
    let s = h.session().await;
    let m = manifest(5);
    let id = m.election_id;
    let key = id.to_bytes();
    h.insert_election(&m, "voting").await;
    ballot(&h, &id, 7, 1, "verified").await;
    ballot(&h, &id, 8, 0, "rejected").await;
    let path = format!("{ELECTIONS}/{}/report", id.to_hex());

    // Nothing spent yet.
    let r: ElectionReport = h.get(&path, Some(&s)).await.json();
    assert_eq!((r.totals.transactions, r.totals.fee_wei.as_str()), (0, "0"));
    assert!(r.uploads.is_empty());

    for (n, kind, gas) in [
        (1u8, "sstore2_write", 3_000_000u64),
        (2, "register", 150_000),
    ] {
        let tx = ChainTx {
            profile: "anvil".into(),
            kind: kind.into(),
            tx_hash: [n; 32],
            gas_used: gas,
            gas_price_wei: 2_000_000_000,
            fee_wei: u128::from(gas) * 2_000_000_000,
        };
        assert!(record_chain_tx(&h.db.pool, &key, &tx).await.unwrap());
    }
    sqlx::query(
        "INSERT INTO arweave_items (election_id, kind, payload, sha256, index_id, chunk_ids, \
                                    uploaded_bytes, credits_winc) \
         VALUES ($1, 'manifest', '\\x01', $2, $3, ARRAY[$3], 4096, 1500000000)",
    )
    .bind(key.as_slice())
    .bind([3u8; 32].as_slice())
    .bind("c".repeat(43))
    .execute(&h.db.pool)
    .await
    .unwrap();

    // Without a session: refused like every panel route.
    assert_eq!(h.get(&path, None).await.status, StatusCode::UNAUTHORIZED);
    let a = h.get(&path, Some(&s)).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    // No N_e of a ballot anywhere in it.
    for n in [7u8, 8] {
        assert!(!a.text().contains(&hex::encode([n; 32])));
    }
    let r: ElectionReport = a.json();
    assert_eq!((r.election_id, r.phase), (id, ElectionPhase::Voting));
    assert_eq!(r.ballots.accepted, 1);
    assert_eq!(r.ballots.rejected.get("invalid_proof"), Some(&1));
    let kinds: Vec<&str> = r.transactions.iter().map(|t| t.kind.as_str()).collect();
    assert_eq!(kinds, ["sstore2_write", "register"]);
    assert_eq!(
        r.transactions[1].hash,
        format!("0x{}", hex::encode([2u8; 32]))
    );
    assert_eq!(r.totals.transactions, 2);
    assert_eq!(r.totals.gas, "3150000");
    assert_eq!(r.totals.fee_wei, "6300000000000000");
    assert_eq!(
        (r.totals.upload_bytes.as_str(), r.totals.winc.as_str()),
        ("4096", "1500000000")
    );
    assert_eq!(r.uploads.len(), 1);
    assert_eq!(
        (r.uploads[0].kind.as_str(), r.uploads[0].uploaded),
        ("manifest", 1)
    );
    // Tests never ask a price service: the local values, marked as such.
    assert_eq!(
        (r.rates.eth_source, r.rates.credit_source),
        (RateSource::Local, RateSource::Local)
    );
    assert_eq!((r.rates.eth_usd, r.rates.read_at), (1_560.0, None));
}

/// What the panel's live view asks for (docs/decisions.md, "Panelde canlı izleme"): the newest notes of this
/// election's services, newest first, with the server's own time; only with a session.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_progress_of_an_election_is_read_newest_first() {
    use zkv_api::admin::ElectionProgress;
    use zkv_db::progress::{Notes, Step, event};

    let h = Harness::new().await;
    let s = h.session().await;
    let (m, other) = (manifest(5), manifest(6));
    for m in [&m, &other] {
        h.insert_election(m, "counting").await;
    }
    let path = |id: &str| format!("{ELECTIONS}/{id}/progress");
    let own = path(&m.election_id.to_hex());

    // Nothing noted yet: an empty list. An election that does not exist is an error.
    let empty: ElectionProgress = h.get(&own, Some(&s)).await.json();
    assert!(empty.entries.is_empty() && empty.now > 0);
    let unknown = path(&manifest(7).election_id.to_hex());
    let a = h.get(&unknown, Some(&s)).await;
    assert_eq!(a.status, StatusCode::NOT_FOUND);
    assert_eq!(h.get(&own, None).await.status, StatusCode::UNAUTHORIZED);

    let notes = Notes::new(&h.db.pool, other.election_id, Step::Ethereum);
    notes.add(event::STARTED, None);
    notes.finish().await;
    let notes = Notes::new(&h.db.pool, m.election_id, Step::Count);
    notes.add(event::STARTED, Some((0, 210)));
    for done in 1..=210 {
        notes.add(event::VERIFIED, Some((done, 210)));
    }
    notes.finish().await;
    // The kind of item, as arweave-writer adds it.
    sqlx::query("INSERT INTO progress (election_id, step, event, item) VALUES ($1, 'arweave', 'silent', 'ballot-proof')")
        .bind(m.election_id.to_bytes().as_slice())
        .execute(&h.db.pool)
        .await
        .unwrap();

    let p: ElectionProgress = h.get(&own, Some(&s)).await.json();
    assert_eq!(p.entries.len(), 200, "the newest ones only");
    let newest = &p.entries[0];
    assert_eq!(
        (
            newest.step.as_str(),
            newest.event.as_str(),
            newest.item.as_deref(),
            newest.done
        ),
        ("arweave", "silent", Some("ballot-proof"), None)
    );
    let done: Vec<_> = p.entries[1..].iter().map(|e| e.done.unwrap()).collect();
    assert_eq!(done, (12..=210).rev().collect::<Vec<u32>>());
    assert!(
        p.entries[1..]
            .iter()
            .all(|e| e.step == "count" && e.total == Some(210))
    );
    assert!(p.entries.iter().all(|e| e.at <= p.now && e.at + 60 > p.now));
    h.cleanup().await;
}

/// An election's Sepolia limit (docs/decisions.md, "Sepolia harcama sınırı"): shown with what was spent, and
/// raised by one step by an approval of exactly the limit that was shown; the waiting write goes on, and the
/// approval is in the audit log.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn more_spending_is_allowed_once_for_the_limit_that_was_shown() {
    use zkv_db::spending::{self, ChainTx};

    let h = Harness::new().await;
    let s = h.session().await;
    let m = manifest(5);
    let id = m.election_id;
    let key = id.to_bytes();
    h.insert_election(&m, "counting").await;
    let path = format!("{ELECTIONS}/{}/allow-spending", id.to_hex());
    let ask = |limit: u128| AllowSpendingRequest {
        v: 1,
        limit_wei: limit.to_string(),
    };

    // No write reached Sepolia yet: there is no limit to show or to raise.
    assert_eq!(detail(&h, &s, &id).await.spending, None);
    let a = h.post(&path, Some(&s), &ask(0)).await;
    assert_eq!(a.status, StatusCode::CONFLICT, "{}", a.text());

    // The loop took the job without an approval on the terminal (limit 0), and its write waits.
    let job = zkv_db::enqueue(
        &h.db.pool,
        JobKind::ChainWrite,
        &json!({ "election_id": id.to_hex() }),
    )
    .await
    .unwrap();
    spending::limit_or(&h.db.pool, &key, 0).await.unwrap();
    spending::wait_at_limit(&h.db.pool, &key, 7).await.unwrap();
    sqlx::query("UPDATE jobs SET failed = true, attempts = 1, last_error = $1")
        .bind(spending::AT_LIMIT)
        .execute(&h.db.pool)
        .await
        .unwrap();
    let shown = detail(&h, &s, &id).await.spending.unwrap();
    assert_eq!(
        (shown.limit_wei.as_str(), shown.spent_wei.as_str()),
        ("0", "0")
    );
    assert_eq!(shown.needed_wei.as_deref(), Some("7"));
    assert_eq!(shown.step_wei, STEP_WEI.to_string());

    // Another limit than the shown one, something that is no amount, an unknown election.
    let a = h.post(&path, Some(&s), &ask(1)).await;
    assert_eq!(a.status, StatusCode::CONFLICT);
    for bad in ["", "-1", "0x0", "1.5"] {
        let request = AllowSpendingRequest {
            v: 1,
            limit_wei: bad.into(),
        };
        let a = h.post(&path, Some(&s), &request).await;
        assert_eq!(a.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let unknown = format!("{ELECTIONS}/{}/allow-spending", "06".repeat(28));
    let a = h.post(&unknown, Some(&s), &ask(0)).await;
    assert_eq!(a.status, StatusCode::NOT_FOUND);
    let failed: FailedJobs = h.get("/v1/admin/jobs/failed", Some(&s)).await.json();
    assert_eq!(failed.jobs.len(), 1);

    let a = h.post(&path, Some(&s), &ask(0)).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    // A second click with the same numbers allows nothing more.
    let a = h.post(&path, Some(&s), &ask(0)).await;
    assert_eq!(a.status, StatusCode::CONFLICT);
    let taken = zkv_db::take(&h.db.pool, &[JobKind::ChainWrite])
        .await
        .unwrap()
        .unwrap();
    assert_eq!((taken.id(), taken.attempts()), (job, 0));
    drop(taken);

    // What was spent since counts against it; another network's fees do not.
    for (n, profile) in [(1u8, "sepolia"), (2, "anvil")] {
        let tx = ChainTx {
            profile: profile.into(),
            kind: "sstore2_write".into(),
            tx_hash: [n; 32],
            gas_used: 1_000,
            gas_price_wei: 5,
            fee_wei: 5_000,
        };
        assert!(
            spending::record_chain_tx(&h.db.pool, &key, &tx)
                .await
                .unwrap()
        );
    }
    let now = detail(&h, &s, &id).await.spending.unwrap();
    assert_eq!(now.limit_wei, STEP_WEI.to_string());
    assert_eq!((now.spent_wei.as_str(), now.needed_wei), ("5000", None));

    let page: AuditPage = h
        .get("/v1/admin/audit?action=allow_spending", Some(&s))
        .await
        .json();
    assert_eq!(page.entries.len(), 1);
    assert_eq!(page.entries[0].election_id, Some(id));
    assert_eq!(page.entries[0].detail["limit_wei"], STEP_WEI.to_string());
    h.cleanup().await;
}
