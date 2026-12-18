// SPDX-License-Identifier: MIT OR Apache-2.0

//! The BabyBear⁸ profile's voter proofs with each STARK inner layer (docs/decisions.md, "Faz 11b"): median
//! prove and verify time and proof size of the ballot proof (voting tree of depth 10, the largest an election
//! may use) and the permit proof (same depth), against the BabyBear⁴ profile as the baseline.
//!
//! `cargo run --release -p zk-pqc-voting-circuits --no-default-features --example bb8_metrics [runs]`
//! (multi-threaded; `RAYON_NUM_THREADS=1` for one thread, as in a browser). Prints one JSON object per line.

use std::time::Instant;

use zk_pqc_voting_circuits::stark;
use zk_pqc_voting_circuits::stark_bb8::{self, blake3, poseidon2, sha256};
use zkv_core::derive::Secret;
use zkv_core::election::{ElectionId, Vote};
use zkv_core::field::{Digest, WideDigest};
use zkv_core::merkle::{MerklePath, root_from_path};

const DEPTH: usize = 10;
const CHOICES: u32 = 4;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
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

/// Times one proof kind: `run` proves and verifies once and returns (prove ms, verify ms, size).
fn measure(profile: &str, proof: &str, runs: usize, mut run: impl FnMut() -> (f64, f64, usize)) {
    run(); // warm-up, not counted
    let (mut prove, mut verify, mut size) = (Vec::new(), Vec::new(), 0);
    for _ in 0..runs {
        let (p, v, s) = run();
        prove.push(p);
        verify.push(v);
        size = s;
    }
    println!(
        "{{\"profile\":\"{profile}\",\"proof\":\"{proof}\",\"depth\":{DEPTH},\"runs\":{runs},\
         \"prove_ms\":{:.1},\"verify_ms\":{:.2},\"size_bytes\":{size}}}",
        median(prove),
        median(verify)
    );
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

/// The BabyBear⁸ measurements of one inner layer (the modules have the same items).
macro_rules! bb8 {
    ($name:literal, $layer:ident, $runs:expr, $e:expr) => {{
        let e = $e;
        measure($name, "ballot", $runs, || {
            let s = Secret::random().unwrap();
            let path = wide_path(e);
            let root = root_from_path(&s.commitment_wide(e).0, &path).unwrap();
            let t = Instant::now();
            let (proof, public) = $layer::prove_ballot(&stark_bb8::BallotInput {
                secret: &s,
                election_id: e,
                path: &path,
                voting_root: root,
                vote: Vote(1),
                choices: CHOICES,
            })
            .unwrap();
            let p = ms(t);
            let t = Instant::now();
            $layer::verify_ballot(&proof, &public, DEPTH, CHOICES).unwrap();
            (p, ms(t), $layer::serialize(&proof).len())
        });
        measure($name, "permit", $runs, || {
            let s = Secret::random().unwrap();
            let path = wide_path(e);
            let leaf = s.registration_key_wide().eligibility_leaf(e).0;
            let root = root_from_path(&leaf, &path).unwrap();
            let t = Instant::now();
            let (proof, public) = $layer::prove_permit(&stark_bb8::PermitInput {
                secret: &s,
                election_id: e,
                path: &path,
                eligibility_root: root,
            })
            .unwrap();
            let p = ms(t);
            let t = Instant::now();
            $layer::verify_permit(&proof, &public, DEPTH).unwrap();
            (p, ms(t), $layer::serialize(&proof).len())
        });
    }};
}

fn main() {
    let runs: usize = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(11);
    let e = ElectionId::random().unwrap();

    // Baseline: the BabyBear⁴ profile.
    measure("babybear4", "ballot", runs, || {
        let s = Secret::random().unwrap();
        let path = narrow_path(&e);
        let root = root_from_path(&s.commitment(&e).0, &path).unwrap();
        let t = Instant::now();
        let (proof, public) = stark::prove_ballot(&stark::BallotInput {
            secret: &s,
            election_id: &e,
            path: &path,
            voting_root: root,
            vote: Vote(1),
            choices: CHOICES,
        })
        .unwrap();
        let p = ms(t);
        let t = Instant::now();
        stark::verify_ballot(&proof, &public, DEPTH, CHOICES).unwrap();
        (p, ms(t), stark::serialize(&proof).len())
    });

    bb8!("babybear8-poseidon2", poseidon2, runs, &e);
    bb8!("babybear8-sha256", sha256, runs, &e);
    bb8!("babybear8-blake3", blake3, runs, &e);
}
