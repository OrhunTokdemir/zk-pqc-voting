// SPDX-License-Identifier: MIT OR Apache-2.0

//! Drafts: the server completes what the administration chose to a valid, unsigned manifest; nothing is
//! published by it; wrong input is refused before anything is stored.

mod common;

use axum::http::StatusCode;
use common::{Harness, INSTITUTION, START, key, manifest, publisher, schedule};
use zkv_api::admin::{
    Draft, DraftCandidate, DraftCreated, DraftList, DraftProfile, DraftRequest, EmptyRequest,
};
use zkv_api::images::check_images;
use zkv_api::{API_VERSION, ImageBytes};
use zkv_core::manifest::{ImageDigest, ProofProfile, VoterCriteria};

/// The smallest bytes that count as a JPEG here: the type is told by the first bytes only.
fn picture(n: u8) -> ImageBytes {
    ImageBytes(vec![0xFF, 0xD8, 0xFF, 0xE0, n, n, n])
}

fn request() -> DraftRequest {
    DraftRequest {
        v: API_VERSION,
        name: "Panelden kurulan oylama".into(),
        candidates: vec![
            DraftCandidate {
                name: "Aday 1".into(),
                description: "Birinci".into(),
                image: None,
            },
            DraftCandidate {
                name: "Aday 2".into(),
                description: String::new(),
                image: Some(picture(2)),
            },
        ],
        blank_vote: true,
        voter_criteria: VoterCriteria {
            min_age: 18,
            max_age: None,
            provinces: vec![6, 34],
        },
        schedule: schedule(),
        tree_depth: 10,
        proof_profile: DraftProfile::BabyBear4,
    }
}

const DRAFTS: &str = "/v1/admin/drafts";

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_draft_becomes_a_valid_unsigned_manifest() {
    let h = Harness::new().await;
    h.prepare_network().await;
    let s = h.session().await;
    let a = h.post(DRAFTS, Some(&s), &request()).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    let id = a.json::<DraftCreated>().election_id;

    let draft: Draft = h
        .get(&format!("{DRAFTS}/{}", id.to_hex()), Some(&s))
        .await
        .json();
    let m = &draft.manifest;
    m.validate().unwrap();
    check_images(m, &draft.images).unwrap();
    assert_eq!(m.election_id, id);
    assert_eq!(
        m.candidates.iter().map(|c| c.number).collect::<Vec<_>>(),
        [1, 2]
    );
    assert_eq!(m.candidates[0].image, None);
    assert_eq!(m.candidates[1].image, Some(ImageDigest::of(&picture(2).0)));
    // What the server adds: its own networks, contracts, accounts and keys.
    assert_eq!(m.ethereum.chain_id, 31_337);
    assert_eq!(m.ethereum.contracts.len(), 3);
    assert_eq!(
        m.ethereum.institution_address.to_string().to_lowercase(),
        INSTITUTION.to_lowercase()
    );
    assert_eq!(m.arweave.publisher.to_string(), publisher());
    assert_eq!(m.group_size(), Some(4));
    assert_eq!(&m.keys.admin, h.admin.public_key());
    assert_eq!(&m.keys.e_devlet, key(1).public_key());
    assert_eq!(&m.keys.server, key(3).public_key());

    // A second draft of the same content is another election.
    let other = h
        .post(DRAFTS, Some(&s), &request())
        .await
        .json::<DraftCreated>()
        .election_id;
    assert_ne!(id, other);
    let list: DraftList = h.get(DRAFTS, Some(&s)).await.json();
    assert_eq!(list.drafts.len(), 2);
    assert!(list.drafts.iter().all(|d| d.created_at == START));
    // Nothing is published: that takes the administration's signature, at the voting server.
    let published: i64 = sqlx::query_scalar("SELECT count(*) FROM elections")
        .fetch_one(&h.db.pool)
        .await
        .unwrap();
    assert_eq!(published, 0);
    h.cleanup().await;
}

/// The manifest signs the profile the request asks for (docs/decisions.md, "Faz 11b"); a request without one
/// (an older panel) gets BabyBear⁴, with the server's group size.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_draft_has_the_proof_profile_it_asks_for() {
    let h = Harness::new().await;
    h.prepare_network().await;
    let s = h.session().await;
    let profile_of = |body: serde_json::Value| {
        let h = &h;
        let s = &s;
        async move {
            let a = h.post(DRAFTS, Some(s), &body).await;
            assert_eq!(a.status, StatusCode::OK, "{}", a.text());
            let id = a.json::<DraftCreated>().election_id;
            let draft: Draft = h
                .get(&format!("{DRAFTS}/{}", id.to_hex()), Some(s))
                .await
                .json();
            draft.manifest.validate().unwrap();
            draft.manifest.proof_profile
        }
    };
    let mut wide = request();
    wide.proof_profile = DraftProfile::BabyBear8;
    assert_eq!(
        profile_of(serde_json::to_value(&wide).unwrap()).await,
        ProofProfile::BabyBear8
    );
    let mut older = serde_json::to_value(request()).unwrap();
    older.as_object_mut().unwrap().remove("proof_profile");
    assert_eq!(
        profile_of(older).await,
        ProofProfile::BabyBear4 { group_size: 4 }
    );

    // A profile nobody knows, or a group size the panel has no say in: refused, nothing stored.
    for profile in [
        serde_json::json!("babybear16"),
        serde_json::json!({"babybear4": {"group_size": 2}}),
    ] {
        let mut body = serde_json::to_value(request()).unwrap();
        body["proof_profile"] = profile;
        let a = h.post(DRAFTS, Some(&s), &body).await;
        assert!(a.status.is_client_error(), "{}", a.text());
    }
    let list: DraftList = h.get(DRAFTS, Some(&s)).await.json();
    assert_eq!(list.drafts.len(), 2);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn bad_drafts_are_refused() {
    let h = Harness::new().await;
    let s = h.session().await;
    // Nothing reported and nothing deployed yet: the answer says what is missing.
    let a = h.post(DRAFTS, Some(&s), &request()).await;
    assert_eq!(a.status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(a.text().contains("contracts"), "{}", a.text());
    h.prepare_network().await;

    type Change = fn(&mut DraftRequest);
    let changes: [(&str, Change); 7] = [
        ("no name", |r| r.name.clear()),
        ("no candidate", |r| r.candidates.clear()),
        ("the cutoff has passed", |r| {
            r.schedule.registration_cutoff = START
        }),
        ("the preparation ends before it starts", |r| {
            r.schedule.preparation_end = r.schedule.preparation_start
        }),
        ("a tree without a level", |r| r.tree_depth = 0),
        ("not a picture", |r| {
            r.candidates[0].image = Some(ImageBytes(b"<svg/>".to_vec()))
        }),
        ("a picture that is too large", |r| {
            let mut bytes = picture(1).0;
            bytes.resize(100_001, 0);
            r.candidates[0].image = Some(ImageBytes(bytes));
        }),
    ];
    for (what, change) in changes {
        let mut r = request();
        change(&mut r);
        let a = h.post(DRAFTS, Some(&s), &r).await;
        assert_eq!(a.status, StatusCode::BAD_REQUEST, "{what}: {}", a.text());
    }
    let list: DraftList = h.get(DRAFTS, Some(&s)).await.json();
    assert!(list.drafts.is_empty());
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_draft_is_discarded_until_it_is_published() {
    let h = Harness::new().await;
    h.prepare_network().await;
    let s = h.session().await;
    let mut ids = Vec::new();
    for _ in 0..2 {
        let a = h.post(DRAFTS, Some(&s), &request()).await;
        ids.push(a.json::<DraftCreated>().election_id);
    }
    let discard = |n: usize| format!("{DRAFTS}/{}/discard", ids[n].to_hex());
    let a = h
        .post(&discard(0), Some(&s), &EmptyRequest::default())
        .await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    let a = h
        .post(&discard(0), Some(&s), &EmptyRequest::default())
        .await;
    assert_eq!(a.status, StatusCode::NOT_FOUND);

    // Published by the voting server: no draft any more, but still readable, so that the tool can send the
    // same manifest to a service it could not reach.
    let mut m = manifest(1);
    m.election_id = ids[1];
    h.insert_election(&m, "registration").await;
    let a = h
        .post(&discard(1), Some(&s), &EmptyRequest::default())
        .await;
    assert_eq!(a.status, StatusCode::CONFLICT);
    let list: DraftList = h.get(DRAFTS, Some(&s)).await.json();
    assert!(list.drafts.is_empty());
    let path = format!("{DRAFTS}/{}", ids[1].to_hex());
    assert_eq!(h.get(&path, Some(&s)).await.status, StatusCode::OK);

    let actions: Vec<_> = h.audit().await.into_iter().skip(2).collect();
    assert_eq!(
        actions,
        [
            (
                "create_draft".into(),
                true,
                Some(ids[0].to_bytes().to_vec())
            ),
            (
                "create_draft".into(),
                true,
                Some(ids[1].to_bytes().to_vec())
            ),
            (
                "discard_draft".into(),
                true,
                Some(ids[0].to_bytes().to_vec())
            ),
        ]
    );
    h.cleanup().await;
}
