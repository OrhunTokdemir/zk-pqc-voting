// SPDX-License-Identifier: MIT OR Apache-2.0

//! The election path: the administration's eligibility request, the tree built at the cutoff, the
//! anonymous listener (tree, permits) and its header rules, and bit-flipped permit requests
//! (docs/decisions.md, "Faz 4").

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use serde_json::json;
use zk_pqc_voting_edevlet_mock::elections::build_due_trees;
use zkv_api::edevlet::{
    EligibilityCounts, EligibilityRequest, EligibilityTree, PermitResponse, verify_permit,
};
use zkv_circuits::stark::{PermitInput, prove_permit, serialize};
use zkv_core::derive::Secret;
use zkv_core::election::ElectionId;
use zkv_core::manifest::SignedManifest;
use zkv_core::merkle::MerkleTree;
use zkv_core::statement::{PreparationEnd, Signed};
use zkv_core::{Commitment, RegistrationKey};
use zkv_pq_crypto::mldsa::SigningKey;

fn secret(byte: u8) -> Secret {
    Secret::from_bytes([byte; 32])
}

fn election() -> ElectionId {
    ElectionId::from_bytes(&[5; 28]).unwrap()
}

fn eligibility_body(m: &SignedManifest) -> String {
    serde_json::to_string(&EligibilityRequest {
        v: 1,
        manifest: m.clone(),
    })
    .unwrap()
}

async fn register(h: &Harness, identity: &str, key: &RegistrationKey) {
    let body = json!({"v": 1, "identity": identity, "password": PASSWORD,
                      "registration_key": key.to_hex(),
                      "registration_key_wide": wide_of(key).to_hex()});
    h.state.limiter.clear();
    let a = send(
        &h.identified,
        post("/v1/registration", body.to_string()),
        peer(1),
    )
    .await;
    assert_eq!(a.status, StatusCode::OK);
}

/// Accounts: 1 and 2 eligible (province 6, adults), 3 in another province, 4 too young, 5 eligible but
/// never registered. Returns the harness after the election was requested, before the cutoff.
async fn election_ready() -> Harness {
    let h = Harness::new().await;
    h.add_account("TEST-0001", "1990-01-01", 6).await;
    h.add_account("TEST-0002", "2008-01-15", 6).await; // 19 on the cutoff date
    h.add_account("TEST-0003", "1990-01-01", 34).await;
    h.add_account("TEST-0004", "2010-01-16", 6).await; // 16
    h.add_account("TEST-0005", "1990-01-01", 6).await;
    for (i, id) in ["TEST-0001", "TEST-0002", "TEST-0003", "TEST-0004"]
        .into_iter()
        .enumerate()
    {
        register(&h, id, &secret(i as u8 + 1).registration_key()).await;
    }
    let m = signed_manifest(manifest(election(), &h.admin, &h.edevlet_public), &h.admin);
    let a = send(
        &h.identified,
        post("/v1/elections", eligibility_body(&m)),
        peer(1),
    )
    .await;
    assert_eq!(
        a.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&a.body)
    );
    h
}

async fn tree(h: &Harness) -> (Answer, EligibilityTree) {
    let a = send(
        &h.anonymous,
        get(&format!(
            "/v1/elections/{}/eligibility",
            election().to_hex()
        )),
        peer(1),
    )
    .await;
    assert_eq!(a.status, StatusCode::OK);
    let t = a.json();
    (a, t)
}

/// What a device does for proof 1: find its leaf among all leaves, compute its own path, prove.
fn permit_body(t: &EligibilityTree, s: &Secret) -> (String, Commitment) {
    let leaf = s.registration_key().eligibility_leaf(&election());
    let digests: Vec<_> = t.leaves.iter().map(|l| *l.digest()).collect();
    let tree = MerkleTree::build_sorted(digests, usize::from(t.root.statement.tree_depth)).unwrap();
    assert_eq!(tree.root(), t.root.statement.root);
    let index = tree
        .position(leaf.digest())
        .expect("my leaf is in the tree");
    let path = tree.path(index).unwrap();
    let (proof, public) = prove_permit(&PermitInput {
        secret: s,
        election_id: &election(),
        path: &path,
        eligibility_root: t.root.statement.root,
    })
    .unwrap();
    let body = json!({
        "v": 1,
        "election_id": election().to_hex(),
        "commitment": public.commitment.to_hex(),
        "proof": base64_encode(&serialize(&proof)),
    });
    (body.to_string(), public.commitment)
}

fn base64_encode(bytes: &[u8]) -> String {
    serde_json::to_value(zkv_api::ProofBytes(bytes.to_vec()))
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn eligibility_request_rules() {
    let h = election_ready().await;
    let m = manifest(election(), &h.admin, &h.edevlet_public);

    // The same manifest again: fine. Another manifest for the same election: conflict.
    let same = signed_manifest(m.clone(), &h.admin);
    let a = send(
        &h.identified,
        post("/v1/elections", eligibility_body(&same)),
        peer(1),
    )
    .await;
    assert_eq!(a.status, StatusCode::OK);
    let mut other = m.clone();
    other.name = "başka".into();
    let a = send(
        &h.identified,
        post(
            "/v1/elections",
            eligibility_body(&signed_manifest(other, &h.admin)),
        ),
        peer(1),
    )
    .await;
    assert_eq!(a.status, StatusCode::CONFLICT);

    // Signed by someone else (who put their own key in the manifest): forbidden.
    let mallory = key(9);
    let mut forged = m.clone();
    forged.election_id = ElectionId::from_bytes(&[6; 28]).unwrap();
    forged.keys.admin = mallory.public_key().clone();
    let a = send(
        &h.identified,
        post(
            "/v1/elections",
            eligibility_body(&signed_manifest(forged, &mallory)),
        ),
        peer(1),
    )
    .await;
    assert_eq!(a.status, StatusCode::FORBIDDEN);

    // Naming another e-Devlet key: refused.
    let mut wrong_edevlet = m.clone();
    wrong_edevlet.election_id = ElectionId::from_bytes(&[7; 28]).unwrap();
    wrong_edevlet.keys.e_devlet = key(9).public_key().clone();
    let a = send(
        &h.identified,
        post(
            "/v1/elections",
            eligibility_body(&signed_manifest(wrong_edevlet, &h.admin)),
        ),
        peer(1),
    )
    .await;
    assert_eq!(a.status, StatusCode::BAD_REQUEST);

    // After the cutoff: too late.
    h.set_time(CUTOFF);
    let mut late = m;
    late.election_id = ElectionId::from_bytes(&[8; 28]).unwrap();
    let a = send(
        &h.identified,
        post(
            "/v1/elections",
            eligibility_body(&signed_manifest(late, &h.admin)),
        ),
        peer(1),
    )
    .await;
    assert_eq!(a.status, StatusCode::CONFLICT);
    assert_eq!(a.code(), "wrong_phase");
    assert_eq!(h.count("SELECT count(*) FROM elections").await, 1);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn tree_at_cutoff_permits_and_counts() {
    let h = election_ready().await;
    let counts_path = format!("/v1/elections/{}/counts", election().to_hex());

    // Before the cutoff: no tree, no counts.
    assert_eq!(build_due_trees(&h.state, h.state.now()).await.unwrap(), 0);
    let a = send(
        &h.anonymous,
        get(&format!(
            "/v1/elections/{}/eligibility",
            election().to_hex()
        )),
        peer(1),
    )
    .await;
    assert_eq!(a.status, StatusCode::NOT_FOUND);
    assert_eq!(
        send(&h.identified, get(&counts_path), peer(1)).await.code(),
        "wrong_phase"
    );

    // At the cutoff the tree is built once: the two eligible registered voters.
    h.set_time(CUTOFF);
    assert_eq!(build_due_trees(&h.state, CUTOFF).await.unwrap(), 1);
    assert_eq!(build_due_trees(&h.state, CUTOFF).await.unwrap(), 0);
    let (first, t) = tree(&h).await;
    assert_eq!(t.leaves.len(), 2);
    assert_eq!(t.root.statement.leaf_count, 2);
    assert!(t.root.verify(&h.edevlet_public).is_ok());
    let mut sorted = t.leaves.clone();
    sorted.sort();
    assert_eq!(sorted, t.leaves, "published sorted");
    // Everybody gets the same bytes, cacheable.
    let (second, _) = tree(&h).await;
    assert_eq!(first.body, second.body);
    assert_eq!(
        first.headers["cache-control"],
        "public, max-age=31536000, immutable"
    );

    // Voter 1 gets a permit for its C_e; the device check passes.
    let (body, commitment) = permit_body(&t, &secret(1));
    let a = send(&h.anonymous, post("/v1/permits", body.clone()), peer(1)).await;
    assert_eq!(
        a.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&a.body)
    );
    let permit: PermitResponse = a.json();
    assert_eq!(
        verify_permit(&permit, &h.edevlet_public, &election(), &commitment),
        Ok(())
    );
    // The same C_e again: the very same permit (same signature bytes).
    let again = send(&h.anonymous, post("/v1/permits", body), peer(2)).await;
    assert_eq!(again.body, a.body);
    assert_eq!(h.count("SELECT count(*) FROM approvals").await, 1);

    // Voter 1's proof with voter 2's C_e: refused, nothing stored.
    let (body1, _) = permit_body(&t, &secret(1));
    let mut swapped: serde_json::Value = serde_json::from_str(&body1).unwrap();
    swapped["commitment"] = secret(2).commitment(&election()).to_hex().into();
    let a = send(
        &h.anonymous,
        post("/v1/permits", swapped.to_string()),
        peer(1),
    )
    .await;
    assert_eq!(a.status, StatusCode::BAD_REQUEST);
    assert_eq!(h.count("SELECT count(*) FROM approvals").await, 1);

    // Counts: eligible by province and age band (cells under 5 hidden), permits in total only.
    let counts: EligibilityCounts = send(&h.identified, get(&counts_path), peer(1)).await.json();
    assert_eq!(counts.eligible_total, 2);
    assert_eq!(counts.by_province.get(&6), Some(&None), "2 < 5: hidden");
    assert_eq!(counts.permits_total, 1);

    // After the preparation period: no more permits.
    h.set_time(PREP_END);
    let (body2, _) = permit_body(&t, &secret(2));
    let a = send(&h.anonymous, post("/v1/permits", body2), peer(1)).await;
    assert_eq!(a.code(), "wrong_phase");
    h.cleanup().await;
}

/// The administration ends the preparation early: only its signature, only a running preparation, only a
/// time still ahead and inside the announced preparation, only once. From then on no permit is given.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_administration_ends_the_preparation_early() {
    let h = election_ready().await;
    let path = format!("/v1/elections/{}/preparation-end", election().to_hex());
    let order = |election_id, ends_at, signer: &SigningKey| {
        let end = Signed::sign(
            PreparationEnd {
                election_id,
                ends_at,
            },
            signer,
        )
        .unwrap();
        json!({"v": 1, "end": end}).to_string()
    };
    let hand_in = async |body: String| {
        let a = send(&h.identified, post(&path, body), peer(1)).await;
        (a.status, a.code())
    };
    let early = CUTOFF + 600;

    // Before the preparation began there is nothing to end.
    let (status, code) = hand_in(order(election(), early, &h.admin)).await;
    assert_eq!(
        (status, code.as_str()),
        (StatusCode::CONFLICT, "wrong_phase")
    );

    h.set_time(CUTOFF + 60);
    assert_eq!(build_due_trees(&h.state, h.state.now()).await.unwrap(), 1);
    let (_, t) = tree(&h).await;

    // Another signer, the announced end or later, a time already past, another election.
    let (status, _) = hand_in(order(election(), early, &key(9))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    for ends_at in [0, CUTOFF, PREP_END, PREP_END + 1] {
        let (status, _) = hand_in(order(election(), ends_at, &h.admin)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{ends_at}");
    }
    let (status, code) = hand_in(order(election(), CUTOFF + 60, &h.admin)).await;
    assert_eq!(
        (status, code.as_str()),
        (StatusCode::CONFLICT, "wrong_phase")
    );
    let other = ElectionId::from_bytes(&[6; 28]).unwrap();
    let (status, _) = hand_in(order(other, early, &h.admin)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        h.count("SELECT count(*) FROM elections WHERE preparation_end IS NOT NULL")
            .await,
        0
    );

    // The real order, twice (signing is randomized: the second is the same order under another
    // signature); then a different one is refused.
    for _ in 0..2 {
        let (status, code) = hand_in(order(election(), early, &h.admin)).await;
        assert_eq!(status, StatusCode::OK, "{code}");
    }
    let (status, _) = hand_in(order(election(), early + 1, &h.admin)).await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Permits are given until the signed time, and not from it on.
    h.set_time(early - 1);
    let (body, _) = permit_body(&t, &secret(1));
    let a = send(&h.anonymous, post("/v1/permits", body), peer(1)).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.code());
    h.set_time(early);
    let (body, _) = permit_body(&t, &secret(2));
    let a = send(&h.anonymous, post("/v1/permits", body), peer(1)).await;
    assert_eq!(a.code(), "wrong_phase");
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn anonymous_listener_rules() {
    let h = election_ready().await;
    h.set_time(CUTOFF);
    build_due_trees(&h.state, CUTOFF).await.unwrap();
    let path = format!("/v1/elections/{}/eligibility", election().to_hex());

    // Cookies or credentials: refused, on every route.
    for (name, value) in [("cookie", "session=abc"), ("authorization", "Bearer x")] {
        let r = Request::get(&path)
            .header(name, value)
            .body(Body::empty())
            .unwrap();
        let a = send(&h.anonymous, r, peer(1)).await;
        assert_eq!(a.status, StatusCode::BAD_REQUEST, "{name}");
        let r = Request::post("/v1/permits")
            .header("content-type", "application/json")
            .header(name, value)
            .body(Body::from("{}"))
            .unwrap();
        assert_eq!(
            send(&h.anonymous, r, peer(1)).await.status,
            StatusCode::BAD_REQUEST
        );
    }
    // No Origin is fine here (the OHTTP gateway sends none); a foreign one is not.
    assert_eq!(
        send(&h.anonymous, get(&path), peer(1)).await.status,
        StatusCode::OK
    );
    let r = Request::get(&path)
        .header("origin", "http://evil.example")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        send(&h.anonymous, r, peer(1)).await.status,
        StatusCode::FORBIDDEN
    );
    // Registration is not reachable on this listener at all.
    let body = json!({"v": 1, "identity": "TEST-0001", "password": PASSWORD,
                      "registration_key": secret(9).registration_key().to_hex(),
                      "registration_key_wide": secret(9).registration_key_wide().to_hex()});
    let a = send(
        &h.anonymous,
        post("/v1/registration", body.to_string()),
        peer(1),
    )
    .await;
    assert_eq!(a.status, StatusCode::NOT_FOUND);
    // The permit table holds the election, C_e and the permit: nothing about the requester.
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name::text FROM information_schema.columns \
         WHERE table_schema = current_schema() AND table_name = 'approvals' ORDER BY 1",
    )
    .fetch_all(&h.db.pool)
    .await
    .unwrap();
    assert_eq!(columns, ["commitment", "election_id", "permit"]);
    h.cleanup().await;
}

/// Bit flips in a valid permit request, sent before the real one: every altered request is refused
/// and no permit is stored. All bits outside the proof are flipped; inside the proof (~120 KiB of
/// base64) a spread of positions is sampled, since each check costs a proof verification.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn bit_flipped_permit_requests_are_refused() {
    let h = election_ready().await;
    h.set_time(CUTOFF);
    build_due_trees(&h.state, CUTOFF).await.unwrap();
    let (_, t) = tree(&h).await;
    let (body, commitment) = permit_body(&t, &secret(1));
    let body = body.into_bytes();

    let text = String::from_utf8(body.clone()).unwrap();
    let proof_start = text.find("\"proof\":\"").unwrap() + "\"proof\":\"".len();
    let proof_end = proof_start + text[proof_start..].find('"').unwrap();
    let mut positions: Vec<usize> = (0..proof_start).chain(proof_end..body.len()).collect();
    let step = ((proof_end - proof_start) / 48).max(1);
    positions.extend((proof_start..proof_end).step_by(step));
    positions.push(proof_end - 1);

    let mut tried = 0;
    for &i in &positions {
        let bits: &[u8] = if i >= proof_start && i < proof_end {
            &[0, 3, 6]
        } else {
            &[0, 1, 2, 3, 4, 5, 6, 7]
        };
        for &bit in bits {
            let mut flipped = body.clone();
            flipped[i] ^= 1 << bit;
            let a = send(&h.anonymous, post("/v1/permits", flipped), peer(1)).await;
            assert!(
                a.status.is_client_error(),
                "byte {i} bit {bit}: {} {}",
                a.status,
                String::from_utf8_lossy(&a.body)
            );
            tried += 1;
        }
    }
    assert!(tried > 1000);
    assert_eq!(h.count("SELECT count(*) FROM approvals").await, 0);

    // The unaltered request still works afterwards.
    let a = send(&h.anonymous, post("/v1/permits", body), peer(1)).await;
    assert_eq!(a.status, StatusCode::OK);
    let permit: PermitResponse = a.json();
    assert!(verify_permit(&permit, &h.edevlet_public, &election(), &commitment).is_ok());
    h.cleanup().await;
}
