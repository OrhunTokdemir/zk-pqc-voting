// SPDX-License-Identifier: MIT OR Apache-2.0

//! The election path on the voting server: publishing the manifest (signature as authorization,
//! idempotent), fetching and checking e-Devlet's eligibility tree (the work handed over from phase 4),
//! freezing the voting tree, the administration's signed root, opening voting, and the listener's
//! request rules (docs/decisions.md, "Faz 5").

mod common;

use axum::http::{Request, StatusCode};
use common::*;
use zkv_api::images::{
    CandidateImage, CandidateImages, MAX_IMAGE_BYTES, MAX_IMAGES_BYTES, check_images,
};
use zkv_api::voting::{
    ElectionInfo, ElectionList, ElectionPhase, VotingRootRequest, VotingTree, VotingTreeDraft,
    check_voting_tree, verify_voting_tree,
};
use zkv_api::{API_VERSION, ImageBytes};
use zkv_core::manifest::{Candidate, ImageDigest};
use zkv_core::statement::Signed;
use zkv_net::http::limiter::RateLimit;

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_manifest_is_published_once_by_the_administration() {
    let h = Harness::new().await;
    let m = manifest(election());

    // A signature that is not over this manifest, or a manifest naming another receipt key: refused,
    // nothing stored.
    let mut forged = signed_manifest(m.clone());
    let mut other = m.clone();
    other.name = "Başka".into();
    forged.signature = signed_manifest(other).signature;
    let a = post_json(&h, "/v1/elections", &publish_body(&forged)).await;
    assert_eq!(
        (a.status, a.code().as_str()),
        (StatusCode::FORBIDDEN, "forbidden")
    );
    let mut other_server = m.clone();
    other_server.keys.server = key(8).public_key().clone();
    let a = post_json(
        &h,
        "/v1/elections",
        &publish_body(&signed_manifest(other_server)),
    )
    .await;
    assert_eq!(a.status, StatusCode::BAD_REQUEST);
    // Unknown fields are refused.
    let mut body = serde_json::to_value(publish_body(&signed_manifest(m.clone()))).unwrap();
    body["extra"] = serde_json::json!(1);
    assert_eq!(
        post_json(&h, "/v1/elections", &body).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(h.count("SELECT count(*) FROM elections").await, 0);

    publish(&h).await;
    // The same manifest again (signed anew: ML-DSA signatures differ each time) changes nothing.
    publish(&h).await;
    let mut renamed = m.clone();
    renamed.name = "Başka bir ad".into();
    let a = post_json(
        &h,
        "/v1/elections",
        &publish_body(&signed_manifest(renamed)),
    )
    .await;
    assert_eq!(
        (a.status, a.code().as_str()),
        (StatusCode::CONFLICT, "conflict")
    );

    assert_eq!(h.count("SELECT count(*) FROM elections").await, 1);
    assert_eq!(h.count("SELECT count(*) FROM candidates").await, 2);
    assert_eq!(h.arweave_items().await, ["manifest"]);
    // Where and as whom arweave-writer must upload, copied from the manifest.
    let (profile, publisher): (String, String) =
        sqlx::query_as("SELECT arweave_profile, arweave_publisher FROM elections")
            .fetch_one(&h.db.pool)
            .await
            .unwrap();
    assert_eq!(profile, "arlocal");
    assert_eq!(
        publisher,
        zkv_core::manifest::SolanaAddress([7; 32]).to_base58()
    );
    let info: ElectionInfo = send(&h, get(&format!("/v1/elections/{}", election().to_hex())))
        .await
        .json();
    assert_eq!(info.phase, ElectionPhase::Registration);
    assert_eq!(info.manifest.manifest, m);

    // After the cutoff a new election is refused.
    h.set_time(CUTOFF);
    let mut late = manifest(zkv_core::ElectionId::from_bytes(&[6; 28]).unwrap());
    late.name = "Geç".into();
    let a = post_json(&h, "/v1/elections", &publish_body(&signed_manifest(late))).await;
    assert_eq!(a.code(), "wrong_phase");
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_list_holds_every_signed_manifest_latest_first() {
    let h = Harness::new().await;
    let list = async || -> ElectionList { send(&h, get("/v1/elections")).await.json() };
    assert!(list().await.elections.is_empty());

    // Two more elections, one ending an hour later than the usual one and one an hour earlier.
    publish(&h).await;
    let mut expected = vec![(manifest(election()), ElectionPhase::Registration)];
    for (b, later) in [(6u8, true), (7, false)] {
        let mut m = manifest(zkv_core::ElectionId::from_bytes(&[b; 28]).unwrap());
        m.schedule.voting_end = if later {
            VOTE_END + 3_600
        } else {
            VOTE_END - 1
        };
        let a = post_json(
            &h,
            "/v1/elections",
            &publish_body(&signed_manifest(m.clone())),
        )
        .await;
        assert_eq!(a.status, StatusCode::OK, "{}", a.text());
        let at = if later { 0 } else { expected.len() };
        expected.insert(at, (m, ElectionPhase::Registration));
    }

    let got = list().await.elections;
    for e in &got {
        // What a device checks before it shows an election.
        e.manifest.verify(h.admin.public_key()).unwrap();
    }
    let got: Vec<_> = got
        .into_iter()
        .map(|e| (e.manifest.manifest, e.phase))
        .collect();
    assert_eq!(got, expected);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn pictures_come_with_the_manifest_and_are_served_all_together() {
    let h = Harness::new().await;
    let path = format!("/v1/elections/{}/images", election().to_hex());
    assert_eq!(send(&h, get(&path)).await.status, StatusCode::NOT_FOUND);

    let picture = |b: u8, len: usize| {
        let mut p = b"\x89PNG\r\n\x1a\n".to_vec();
        p.resize(len, b);
        p
    };
    let (first, second) = (picture(1, 400), picture(2, 500));
    let mut m = manifest(election());
    m.candidates[1].image = Some(ImageDigest::of(&first));
    let body = |images: &[(u32, &[u8])]| {
        let mut body = publish_body(&signed_manifest(m.clone()));
        body.images = images
            .iter()
            .map(|(number, data)| CandidateImage {
                number: *number,
                data: ImageBytes(data.to_vec()),
            })
            .collect();
        body
    };
    // Without its picture, with another one, for another candidate, or with one too many: nothing is
    // published. (The other refusals are in crates/api images.)
    for images in [
        &[][..],
        &[(2, second.as_slice())],
        &[(1, first.as_slice())],
        &[(1, first.as_slice()), (2, first.as_slice())],
    ] {
        let a = post_json(&h, "/v1/elections", &body(images)).await;
        assert_eq!(
            (a.status, a.code().as_str()),
            (StatusCode::BAD_REQUEST, "bad_request")
        );
    }
    assert_eq!(h.count("SELECT count(*) FROM elections").await, 0);

    for _ in 0..2 {
        let a = post_json(&h, "/v1/elections", &body(&[(2, &first)])).await;
        assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    }
    let a = send(&h, get(&path)).await;
    assert_eq!(a.status, StatusCode::OK);
    assert!(
        a.headers["cache-control"]
            .to_str()
            .unwrap()
            .contains("immutable")
    );
    let served: CandidateImages = a.json();
    assert_eq!(served.images, body(&[(2, &first)]).images);
    assert_eq!(check_images(&m, &served.images), Ok(()));
    // Only the manifest goes to Arweave: a photograph there could never be removed.
    assert_eq!(h.arweave_items().await, ["manifest"]);

    // The largest set fits through the listener; the rest of the API keeps its own, smaller limit.
    let largest = picture(3, MAX_IMAGE_BYTES);
    let count = (MAX_IMAGES_BYTES / MAX_IMAGE_BYTES) as u32;
    let mut full = manifest(zkv_core::ElectionId::from_bytes(&[6; 28]).unwrap());
    full.candidates = (1..=count)
        .map(|number| Candidate {
            number,
            name: format!("Aday {number}"),
            description: String::new(),
            image: Some(ImageDigest::of(&largest)),
        })
        .collect();
    let mut body = publish_body(&signed_manifest(full));
    body.images = (1..=count)
        .map(|number| CandidateImage {
            number,
            data: ImageBytes(largest.clone()),
        })
        .collect();
    let a = post_json(&h, "/v1/elections", &body).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    let too_long = " ".repeat(zk_pqc_voting_voting_server::PUBLISH_BODY_LIMIT + 1);
    let a = send(&h, post("/v1/elections", too_long)).await;
    assert_eq!(a.status, StatusCode::PAYLOAD_TOO_LARGE);
    let a = post_json(&h, "/v1/ballots", &body).await;
    assert_eq!(a.status, StatusCode::PAYLOAD_TOO_LARGE);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_eligibility_tree_is_fetched_only_when_it_verifies() {
    let h = Harness::new().await;
    publish(&h).await;
    let (good, _) = eligibility_tree(&[1, 2, 3], &h.edevlet);
    h.edevlet_answers(StatusCode::OK, serde_json::to_vec(&good).unwrap());

    // Before the cutoff nothing is fetched.
    assert_eq!(h.tick().await.fetched, 0);
    h.set_time(CUTOFF);

    // e-Devlet has not built it yet, answers garbage, or serves a tree that does not verify: nothing is
    // stored and the next tick tries again.
    let (forged, _) = eligibility_tree(&[1, 2, 3], &key(9));
    let mut changed_leaf = good.clone();
    changed_leaf.leaves[0] = voter(7).registration_key().eligibility_leaf(&election());
    let mut dropped_leaf = good.clone();
    dropped_leaf.leaves.pop();
    let mut deeper = good.clone();
    deeper.root.statement.tree_depth = DEPTH + 1;
    let bad: Vec<(StatusCode, Vec<u8>)> = vec![
        (StatusCode::NOT_FOUND, b"{}".to_vec()),
        (StatusCode::INTERNAL_SERVER_ERROR, Vec::new()),
        (StatusCode::OK, b"not json".to_vec()),
        (StatusCode::OK, serde_json::to_vec(&forged).unwrap()),
        (StatusCode::OK, serde_json::to_vec(&changed_leaf).unwrap()),
        (StatusCode::OK, serde_json::to_vec(&dropped_leaf).unwrap()),
        (StatusCode::OK, serde_json::to_vec(&deeper).unwrap()),
    ];
    for (status, body) in bad {
        h.edevlet_answers(status, body);
        assert_eq!(h.tick().await.fetched, 0);
        assert_eq!(h.phase().await, "registration");
    }
    assert_eq!(
        h.count("SELECT count(*) FROM elections WHERE eligibility_root IS NOT NULL")
            .await,
        0
    );

    h.edevlet_answers(StatusCode::OK, serde_json::to_vec(&good).unwrap());
    assert_eq!(h.tick().await.fetched, 1);
    assert_eq!(h.phase().await, "preparation");
    assert_eq!(h.tick().await.fetched, 0);
    assert_eq!(
        h.count("SELECT octet_length(eligibility_leaves)::bigint FROM elections")
            .await,
        3 * 32
    );
    assert_eq!(h.arweave_items().await, ["manifest", "eligibility-tree"]);

    // Each problem is logged once, with the election id only.
    let logs = h.logs();
    assert_eq!(
        logs.iter()
            .filter(|l| l.contains("does not verify"))
            .count(),
        1
    );
    let leaves: Vec<Vec<u8>> = good
        .leaves
        .iter()
        .map(|l| l.digest().to_bytes().to_vec())
        .collect();
    h.assert_logs_do_not_contain(&leaves);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_voting_tree_is_frozen_signed_and_published() {
    let h = Harness::new().await;
    to_preparation(&h, &[1, 2, 3, 4]).await;
    accept_directly(&h, &[1, 2, 3]).await;
    let tree_path = format!("/v1/elections/{}/voting-tree", election().to_hex());
    let draft_path = format!("{tree_path}/draft");
    let root_path = format!("/v1/elections/{}/voting-root", election().to_hex());

    // Nothing to sign before the freeze.
    assert_eq!(send(&h, get(&draft_path)).await.code(), "wrong_phase");
    // A pending commitment holds the freeze back, even after preparation ended.
    sqlx::query(
        "INSERT INTO commitments (election_id, commitment, permit) VALUES ($1, $2, 'p') \
         RETURNING id",
    )
    .bind(election().to_bytes().as_slice())
    .bind(
        voter(4)
            .commitment(&election())
            .digest()
            .to_bytes()
            .as_slice(),
    )
    .execute(&h.db.pool)
    .await
    .unwrap();
    h.set_time(PREP_END);
    assert_eq!(h.tick().await.frozen, 0);
    sqlx::query("UPDATE commitments SET state = 'rejected', reject_reason = 'invalid_proof' WHERE state = 'pending'")
        .execute(&h.db.pool)
        .await
        .unwrap();
    assert_eq!(h.tick().await.frozen, 1);
    assert_eq!(h.tick().await.frozen, 0);

    // The draft: three accepted C_e, each with its permit; the administration's tool checks it.
    let draft: VotingTreeDraft = send(&h, get(&draft_path)).await.json();
    assert_eq!(draft.root.leaf_count, 3);
    check_voting_tree(
        &draft.root,
        &draft.leaves,
        &election(),
        DEPTH,
        h.edevlet.public_key(),
    )
    .unwrap();

    // Not signed by the administration, a different root, or for another election: refused.
    let request = |root: Signed<_>| VotingRootRequest {
        v: API_VERSION,
        root,
    };
    let forged = Signed::sign(draft.root.clone(), &key(9)).unwrap();
    assert_eq!(
        post_json(&h, &root_path, &request(forged)).await.status,
        StatusCode::FORBIDDEN
    );
    let mut other = draft.root.clone();
    other.leaf_count += 1;
    let a = post_json(
        &h,
        &root_path,
        &request(Signed::sign(other, &h.admin).unwrap()),
    )
    .await;
    assert_eq!(a.status, StatusCode::CONFLICT);
    let other_path = format!("/v1/elections/{}/voting-root", "06".repeat(28));
    let a = post_json(
        &h,
        &other_path,
        &request(Signed::sign(draft.root.clone(), &h.admin).unwrap()),
    )
    .await;
    assert_eq!(a.status, StatusCode::BAD_REQUEST);
    assert_eq!(send(&h, get(&tree_path)).await.code(), "wrong_phase");

    // The real signature, twice (the second is a repeat).
    for _ in 0..2 {
        let a = post_json(
            &h,
            &root_path,
            &request(Signed::sign(draft.root.clone(), &h.admin).unwrap()),
        )
        .await;
        assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    }
    let a = send(&h, get(&tree_path)).await;
    assert_eq!(
        a.headers["cache-control"],
        "public, max-age=31536000, immutable"
    );
    let tree: VotingTree = a.json();
    verify_voting_tree(
        &tree,
        h.admin.public_key(),
        &election(),
        DEPTH,
        h.edevlet.public_key(),
    )
    .unwrap();
    assert_eq!(
        h.arweave_items().await,
        ["manifest", "eligibility-tree", "voting-tree"]
    );
    // The published voting tree is the one devices get, in canonical bytes.
    let published = h.arweave_payloads("voting-tree").await;
    let published: VotingTree = zkv_core::codec::from_canonical_bytes(&published[0].1).unwrap();
    assert_eq!(published, tree);

    // Voting opens at the manifest's start, not before.
    assert_eq!(h.tick().await.opened, 0);
    h.set_time(VOTE_START);
    assert_eq!(h.tick().await.opened, 1);
    assert_eq!(h.phase().await, "voting");
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_listener_refuses_credentials_unknown_paths_and_floods() {
    let h = Harness::with_rate_limit(RateLimit::new(2, 1).unwrap()).await;
    let path = format!("/v1/elections/{}", election().to_hex());

    // Anonymous listener: no cookies, no credentials, no foreign origin.
    let with = |name: &str, value: &str| {
        Request::get(path.as_str())
            .header(name, value)
            .body(axum::body::Body::empty())
            .unwrap()
    };
    assert_eq!(
        send(&h, with("cookie", "session=1")).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send(&h, with("authorization", "Bearer x")).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send(&h, with("origin", "http://evil.example")).await.status,
        StatusCode::FORBIDDEN
    );
    let a = send(&h, get("/v1/nothing-here")).await;
    assert_eq!(
        (a.status, a.code().as_str()),
        (StatusCode::NOT_FOUND, "not_found")
    );
    assert_eq!(send(&h, get(&path)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(
        send(&h, get("/v1/elections/XYZ")).await.status,
        StatusCode::BAD_REQUEST
    );
    // Too large.
    let a = send(&h, post("/v1/ballots", vec![b' '; 2 << 20])).await;
    assert_eq!(a.status, StatusCode::PAYLOAD_TOO_LARGE);

    // Reads are not limited; POSTs are, per address (the large body above used one token).
    h.state.access.clear();
    for _ in 0..5 {
        assert_eq!(send(&h, get(&path)).await.status, StatusCode::NOT_FOUND);
    }
    for _ in 0..2 {
        let a = send(&h, post("/v1/ballots/status", "{}")).await;
        assert_eq!(a.status, StatusCode::BAD_REQUEST);
    }
    let a = send(&h, post("/v1/ballots/status", "{}")).await;
    assert_eq!(a.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(a.headers.contains_key("retry-after"));
    h.cleanup().await;
}
