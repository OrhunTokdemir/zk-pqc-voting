// SPDX-License-Identifier: MIT OR Apache-2.0

//! How much room every separate proof takes, in both proof profiles (docs/proof-profiles.md, "Boyutlar"):
//! the permit proof (to e-Devlet), the ballot proof (to the voting server, then published on Arweave) and the
//! survey proof (to the voting server). For each it measures:
//!
//! - `raw`: the serialized proof (postcard; its varints make sizes differ a little from proof to proof);
//! - `json`: the request body the device sends (proofs are base64 in JSON);
//! - `ohttp`: that request as Binary HTTP, padded to whole OHTTP buckets (320 KiB each; a BabyBear⁸ device pads
//!   every request to 2 buckets). The encapsulation adds the KEM's `enc` and a tag (X-Wing: ~1.1 KB);
//! - for the ballot proof, `item`: the published Arweave item, and its number of chunks (at most 100,000
//!   bytes each).
//!
//! Then the published ballot proofs of 64, 256 and 1,024 ballots: what a full recount downloads. The voting
//! tree has depth 10, the largest an election may use; the size of a proof hardly depends on the depth.
//!
//! `cargo run --release -p zk-pqc-voting-devtool --example proof_sizes [runs]` (default 5 proofs of each
//! kind). Prints one JSON object per line.

use serde::Serialize;
use zkv_api::publication::MAX_CHUNK_BYTES;
use zkv_api::{API_VERSION, ProofBytes};
use zkv_circuits::{stark, stark_bb8};
use zkv_core::derive::Secret;
use zkv_core::election::{ElectionId, Vote};
use zkv_core::field::{Digest, WideDigest};
use zkv_core::merkle::{MerklePath, root_from_path};
use zkv_ohttp::padding::{BABYBEAR8_REQUEST_BUCKETS, REQUEST_BUCKET, encode_request_padded};

const DEPTH: usize = 10;
const CHOICES: u32 = 4;
/// Elections whose recount download is shown.
const ELECTIONS: [usize; 3] = [64, 256, 1_024];

/// The sizes of one proof and what carries it.
#[derive(Clone, Copy, Default)]
struct Sizes {
    raw: usize,
    json: usize,
    ohttp: usize,
    /// The published Arweave item (ballot proofs only).
    item: usize,
}

/// Smallest, median and largest of a series.
#[derive(Serialize)]
struct Spread {
    min: usize,
    median: usize,
    max: usize,
}

fn spread(mut v: Vec<usize>) -> Spread {
    v.sort_unstable();
    Spread {
        min: v[0],
        median: v[v.len() / 2],
        max: v[v.len() - 1],
    }
}

/// One line of output: one proof kind of one profile.
#[derive(Serialize)]
struct Line {
    profile: &'static str,
    proof: &'static str,
    runs: usize,
    raw_bytes: Spread,
    json_bytes: Spread,
    ohttp_bytes: Spread,
    ohttp_buckets: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    item_bytes: Option<Spread>,
    #[serde(skip_serializing_if = "Option::is_none")]
    item_chunks: Option<usize>,
}

/// One election's published ballot proofs, with the largest measured item.
#[derive(Serialize)]
struct Recount {
    profile: &'static str,
    ballots: usize,
    bytes: usize,
    megabytes: f64,
    chunks: usize,
}

/// The device's request: `body` as JSON to `path` of `authority`, padded as the profile pads it.
fn request(authority: &str, path: &str, body: &impl Serialize, buckets: usize) -> (usize, usize) {
    let json = serde_json::to_vec(body).unwrap();
    let padded = encode_request_padded(authority, path, &json, buckets).unwrap();
    (json.len(), padded.len())
}

/// Measures `runs` proofs of one kind and prints their line. `one` makes one proof and returns its sizes.
fn measure(
    profile: &'static str,
    proof: &'static str,
    runs: usize,
    mut one: impl FnMut() -> Sizes,
) -> Option<usize> {
    let all: Vec<Sizes> = (0..runs).map(|_| one()).collect();
    let item = (all[0].item > 0).then(|| spread(all.iter().map(|s| s.item).collect()));
    let largest_item = item.as_ref().map(|s| s.max);
    let ohttp = spread(all.iter().map(|s| s.ohttp).collect());
    let line = Line {
        profile,
        proof,
        runs,
        raw_bytes: spread(all.iter().map(|s| s.raw).collect()),
        json_bytes: spread(all.iter().map(|s| s.json).collect()),
        ohttp_buckets: ohttp.max / REQUEST_BUCKET,
        ohttp_bytes: ohttp,
        item_chunks: largest_item.map(|b| b.div_ceil(MAX_CHUNK_BYTES)),
        item_bytes: item,
    };
    println!("{}", serde_json::to_string(&line).unwrap());
    largest_item
}

/// A random path of `DEPTH` levels (siblings are random digests: only the shape matters).
fn narrow_path(e: &ElectionId) -> MerklePath<Digest> {
    MerklePath {
        siblings: (0..DEPTH)
            .map(|_| Secret::random().unwrap().commitment(e).0)
            .collect(),
        bits: (0..DEPTH).map(|i| i % 3 == 1).collect(),
    }
}

fn wide_path(e: &ElectionId) -> MerklePath<WideDigest> {
    MerklePath {
        siblings: (0..DEPTH)
            .map(|_| Secret::random().unwrap().commitment_wide(e).0)
            .collect(),
        bits: (0..DEPTH).map(|i| i % 3 == 1).collect(),
    }
}

/// The BabyBear⁴ profile: requests padded to one bucket at least.
fn babybear4(runs: usize, e: &ElectionId) -> usize {
    use zkv_api::edevlet::PermitRequest;
    use zkv_api::publication::BallotProofItem;
    use zkv_api::voting::{BallotRequest, SurveyAnswer, SurveyRequest};
    const P: &str = "babybear4";

    measure(P, "permit", runs, || {
        let s = Secret::random().unwrap();
        let path = narrow_path(e);
        let leaf = s.registration_key().eligibility_leaf(e).0;
        let root = root_from_path(&leaf, &path).unwrap();
        let (proof, _) = stark::prove_permit(&stark::PermitInput {
            secret: &s,
            election_id: e,
            path: &path,
            eligibility_root: root,
        })
        .unwrap();
        let raw = stark::serialize(&proof);
        let body = PermitRequest {
            v: API_VERSION,
            election_id: *e,
            commitment: s.commitment(e),
            proof: ProofBytes(raw.clone()),
        };
        let (json, ohttp) = request("edevlet", "/v1/permits", &body, 1);
        Sizes {
            raw: raw.len(),
            json,
            ohttp,
            item: 0,
        }
    });
    let item = measure(P, "ballot", runs, || {
        let s = Secret::random().unwrap();
        let path = narrow_path(e);
        let root = root_from_path(&s.commitment(e).0, &path).unwrap();
        let (proof, public) = stark::prove_ballot(&stark::BallotInput {
            secret: &s,
            election_id: e,
            path: &path,
            voting_root: root,
            vote: Vote(1),
            choices: CHOICES,
        })
        .unwrap();
        let raw = stark::serialize(&proof);
        let body = BallotRequest {
            v: API_VERSION,
            election_id: *e,
            nullifier: public.nullifier,
            vote: Vote(1),
            proof: ProofBytes(raw.clone()),
        };
        let (json, ohttp) = request("voting", "/v1/ballots", &body, 1);
        let item = BallotProofItem {
            v: API_VERSION,
            election_id: *e,
            nullifier: public.nullifier,
            vote: Vote(1),
            proof: ProofBytes(raw.clone()),
        };
        Sizes {
            raw: raw.len(),
            json,
            ohttp,
            item: item.to_bytes().len(),
        }
    });
    measure(P, "survey", runs, || {
        let s = Secret::random().unwrap();
        let path = narrow_path(e);
        let root = root_from_path(&s.commitment(e).0, &path).unwrap();
        let (proof, public) = stark::prove_survey(&stark::SurveyInput {
            secret: &s,
            election_id: e,
            path: &path,
            voting_root: root,
            choices: CHOICES,
            answer: stark::SurveyAnswer::Confirm,
        })
        .unwrap();
        let raw = stark::serialize(&proof);
        let body = SurveyRequest {
            v: API_VERSION,
            election_id: *e,
            nullifier: public.nullifier,
            answer: SurveyAnswer::Confirm,
            proof: ProofBytes(raw.clone()),
        };
        let (json, ohttp) = request("voting", "/v1/survey", &body, 1);
        Sizes {
            raw: raw.len(),
            json,
            ohttp,
            item: 0,
        }
    });
    item.expect("ballot items measured")
}

/// The BabyBear⁸ profile: every request padded to [`BABYBEAR8_REQUEST_BUCKETS`].
fn babybear8(runs: usize, e: &ElectionId) -> usize {
    use zkv_api::voting::SurveyAnswer;
    use zkv_api::wide::{BallotProofItem, BallotRequest, PermitRequest, SurveyRequest};
    const P: &str = "babybear8";
    const B: usize = BABYBEAR8_REQUEST_BUCKETS;

    measure(P, "permit", runs, || {
        let s = Secret::random().unwrap();
        let path = wide_path(e);
        let leaf = s.registration_key_wide().eligibility_leaf(e).0;
        let root = root_from_path(&leaf, &path).unwrap();
        let (proof, _) = stark_bb8::prove_permit(&stark_bb8::PermitInput {
            secret: &s,
            election_id: e,
            path: &path,
            eligibility_root: root,
        })
        .unwrap();
        let raw = stark_bb8::serialize(&proof);
        let body = PermitRequest {
            v: API_VERSION,
            election_id: *e,
            commitment: s.commitment_wide(e),
            proof: ProofBytes(raw.clone()),
        };
        let (json, ohttp) = request("edevlet", "/v1/permits", &body, B);
        Sizes {
            raw: raw.len(),
            json,
            ohttp,
            item: 0,
        }
    });
    let item = measure(P, "ballot", runs, || {
        let s = Secret::random().unwrap();
        let path = wide_path(e);
        let root = root_from_path(&s.commitment_wide(e).0, &path).unwrap();
        let (proof, public) = stark_bb8::prove_ballot(&stark_bb8::BallotInput {
            secret: &s,
            election_id: e,
            path: &path,
            voting_root: root,
            vote: Vote(1),
            choices: CHOICES,
        })
        .unwrap();
        let raw = stark_bb8::serialize(&proof);
        let body = BallotRequest {
            v: API_VERSION,
            election_id: *e,
            nullifier: public.nullifier,
            vote: Vote(1),
            proof: ProofBytes(raw.clone()),
        };
        let (json, ohttp) = request("voting", "/v1/ballots", &body, B);
        let item = BallotProofItem {
            v: API_VERSION,
            election_id: *e,
            nullifier: public.nullifier,
            vote: Vote(1),
            proof: ProofBytes(raw.clone()),
        };
        Sizes {
            raw: raw.len(),
            json,
            ohttp,
            item: item.to_bytes().len(),
        }
    });
    measure(P, "survey", runs, || {
        let s = Secret::random().unwrap();
        let path = wide_path(e);
        let root = root_from_path(&s.commitment_wide(e).0, &path).unwrap();
        let (proof, public) = stark_bb8::prove_survey(&stark_bb8::SurveyInput {
            secret: &s,
            election_id: e,
            path: &path,
            voting_root: root,
            choices: CHOICES,
            answer: stark::SurveyAnswer::Confirm,
        })
        .unwrap();
        let raw = stark_bb8::serialize(&proof);
        let body = SurveyRequest {
            v: API_VERSION,
            election_id: *e,
            nullifier: public.nullifier,
            answer: SurveyAnswer::Confirm,
            proof: ProofBytes(raw.clone()),
        };
        let (json, ohttp) = request("voting", "/v1/survey", &body, B);
        Sizes {
            raw: raw.len(),
            json,
            ohttp,
            item: 0,
        }
    });
    item.expect("ballot items measured")
}

fn main() {
    let runs: usize = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(5)
        .max(1);
    let e = ElectionId::random().unwrap();
    let items = [
        ("babybear4", babybear4(runs, &e)),
        ("babybear8", babybear8(runs, &e)),
    ];
    // What a full recount downloads: every published ballot proof, at the largest measured item.
    for (profile, item) in items {
        for ballots in ELECTIONS {
            let bytes = ballots * item;
            let recount = Recount {
                profile,
                ballots,
                bytes,
                megabytes: (bytes as f64 / 1e6 * 10.0).round() / 10.0,
                chunks: ballots * item.div_ceil(MAX_CHUNK_BYTES),
            };
            println!("{}", serde_json::to_string(&recount).unwrap());
        }
    }
}
