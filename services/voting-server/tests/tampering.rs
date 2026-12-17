// SPDX-License-Identifier: MIT OR Apache-2.0

//! Bit flips in valid commitment and ballot requests, sent before the real ones. Every altered request
//! is either refused before anything is recorded (4xx, or 503 for the pending limits) or recorded and
//! then rejected by the worker; none is ever accepted or counted, and the unaltered request still works
//! afterwards. Every bit is flipped outside the signature and the proof; inside them (kilobytes of
//! base64) a spread of positions is sampled, since each recorded flip costs a verification.

mod common;

use std::time::{Duration, Instant};

use axum::http::StatusCode;
use common::*;
use zkv_api::voting::{BallotResponse, BallotState, CommitmentResponse, CommitmentState};

/// Byte range of the string value of `"key":"…"` in `text`.
fn value_range(text: &str, key: &str) -> (usize, usize) {
    let open = format!("\"{key}\":\"");
    let start = text.find(&open).unwrap() + open.len();
    (start, start + text[start..].find('"').unwrap())
}

/// The (byte, bit) pairs to flip: all bits outside `sampled`, a spread inside.
fn flips(len: usize, sampled: &[(usize, usize)]) -> Vec<(usize, u8)> {
    let inside = |i: usize| sampled.iter().any(|&(s, e)| (s..e).contains(&i));
    let mut out: Vec<(usize, u8)> = (0..len)
        .filter(|&i| !inside(i))
        .flat_map(|i| (0..8).map(move |bit| (i, bit)))
        .collect();
    for &(s, e) in sampled {
        let step = ((e - s) / 48).max(1);
        for i in (s..e).step_by(step).chain([e - 1]) {
            out.extend([(i, 0), (i, 3), (i, 6)]);
        }
    }
    out
}

/// Sends every flipped copy of `body` to `path`; checks each answer with `ok` (200 bodies) and returns
/// how many were sent.
async fn send_flipped(
    h: &Harness,
    path: &str,
    body: &[u8],
    sampled: &[(usize, usize)],
    ok: impl Fn(&[u8]) -> bool,
) -> usize {
    let flips = flips(body.len(), sampled);
    for &(i, bit) in &flips {
        let mut flipped = body.to_vec();
        flipped[i] ^= 1 << bit;
        let a = send(h, post(path, flipped)).await;
        let fine = a.status.is_client_error()
            || a.status == StatusCode::SERVICE_UNAVAILABLE
            || (a.status == StatusCode::OK && ok(&a.body));
        assert!(fine, "byte {i} bit {bit}: {} {}", a.status, a.text());
    }
    flips.len()
}

/// Waits until the background worker has decided every recorded row of `table`.
async fn settle(h: &Harness, pending: &'static str) {
    let deadline = Instant::now() + Duration::from_secs(120);
    while h.count(pending).await > 0 {
        assert!(Instant::now() < deadline, "rows stayed pending");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn bit_flipped_commitments_are_never_accepted() {
    let mut h = Harness::new().await;
    let tree = to_preparation(&h, &[1, 2]).await;
    h.start_worker();
    let body = serde_json::to_vec(&commitment_body(1, &permit_proof(1, &tree))).unwrap();
    let text = String::from_utf8(body.clone()).unwrap();
    let sampled = [value_range(&text, "signature"), value_range(&text, "proof")];

    let sent = send_flipped(&h, "/v1/commitments", &body, &sampled, |b| {
        let r: CommitmentResponse = serde_json::from_slice(b).unwrap();
        matches!(
            r.state,
            CommitmentState::Rejected(_) | CommitmentState::Pending
        )
    })
    .await;
    assert!(sent > 1000);
    settle(
        &h,
        "SELECT count(*) FROM commitments WHERE state = 'pending'",
    )
    .await;
    assert_eq!(
        h.count("SELECT count(*) FROM commitments WHERE state = 'accepted'")
            .await,
        0
    );

    let a: CommitmentResponse = send(&h, post("/v1/commitments", body)).await.json();
    assert_eq!(a.state, CommitmentState::Accepted);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn bit_flipped_ballots_are_never_counted() {
    let mut h = Harness::new().await;
    to_preparation(&h, &[1, 2]).await;
    accept_directly(&h, &[1, 2]).await;
    let tree = to_voting(&h).await;
    h.start_worker();
    let body = serde_json::to_vec(&ballot_body(1, 1, &ballot_proof(1, &tree, 1))).unwrap();
    let text = String::from_utf8(body.clone()).unwrap();
    let sampled = [value_range(&text, "proof")];

    let sent = send_flipped(&h, "/v1/ballots", &body, &sampled, |b| {
        let r: BallotResponse = serde_json::from_slice(b).unwrap();
        matches!(r.state, BallotState::Rejected(_) | BallotState::Pending)
    })
    .await;
    assert!(sent > 1000);
    settle(&h, "SELECT count(*) FROM ballots WHERE state = 'pending'").await;
    assert_eq!(
        h.count("SELECT count(*) FROM ballots WHERE state NOT IN ('pending', 'rejected')")
            .await,
        0
    );

    // The untouched ballot counts. The answer may still be `pending` on a slow machine.
    send(&h, post("/v1/ballots", body)).await;
    settle(&h, "SELECT count(*) FROM ballots WHERE state = 'pending'").await;
    assert_eq!(
        h.count("SELECT count(*) FROM ballots WHERE state NOT IN ('pending', 'rejected')")
            .await,
        1
    );
    h.cleanup().await;
}
