// SPDX-License-Identifier: MIT OR Apache-2.0

//! Voter proof metrics (docs/METRICS.md): median prove and verify time and proof size of the permit
//! and ballot proofs, native, single process. `cargo run --release -p zk-pqc-voting-circuits
//! --no-default-features --example voter_metrics [runs]`.

use std::time::Instant;

use zk_pqc_voting_circuits::stark::{
    BallotInput, PermitInput, prove_ballot, prove_permit, serialize, verify_ballot, verify_permit,
};
use zkv_core::derive::Secret;
use zkv_core::election::{ElectionId, Vote};
use zkv_core::merkle::{MerklePath, root_from_path};

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// A random path of `depth` levels (siblings are random digests: only the shape matters).
fn path(depth: usize, election: &ElectionId) -> MerklePath {
    MerklePath {
        siblings: (0..depth)
            .map(|_| Secret::random().unwrap().commitment(election).0)
            .collect(),
        bits: (0..depth).map(|i| i % 3 == 1).collect(),
    }
}

fn main() {
    let runs: usize = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(11);
    let e = ElectionId::random().unwrap();
    println!("proof | tree depth | choices | prove ms (median) | verify ms (median) | size bytes");
    for depth in [10, 16] {
        let (mut prove, mut verify, mut size) = (Vec::new(), Vec::new(), 0);
        for _ in 0..runs {
            let s = Secret::random().unwrap();
            let p = path(depth, &e);
            let root = root_from_path(&s.registration_key().eligibility_leaf(&e).0, &p).unwrap();
            let t = Instant::now();
            let (proof, public) = prove_permit(&PermitInput {
                secret: &s,
                election_id: &e,
                path: &p,
                eligibility_root: root,
            })
            .unwrap();
            prove.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            verify_permit(&proof, &public, depth).unwrap();
            verify.push(t.elapsed().as_secs_f64() * 1e3);
            size = serialize(&proof).len();
        }
        println!(
            "permit | {depth} | – | {:.1} | {:.1} | {size}",
            median(prove),
            median(verify)
        );
    }
    for (depth, choices) in [(10, 4), (10, 256)] {
        let (mut prove, mut verify, mut size) = (Vec::new(), Vec::new(), 0);
        for _ in 0..runs {
            let s = Secret::random().unwrap();
            let p = path(depth, &e);
            let root = root_from_path(&s.commitment(&e).0, &p).unwrap();
            let t = Instant::now();
            let (proof, public) = prove_ballot(&BallotInput {
                secret: &s,
                election_id: &e,
                path: &p,
                voting_root: root,
                vote: Vote(1),
                choices,
            })
            .unwrap();
            prove.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            verify_ballot(&proof, &public, depth, choices).unwrap();
            verify.push(t.elapsed().as_secs_f64() * 1e3);
            size = serialize(&proof).len();
        }
        println!(
            "ballot | {depth} | {choices} | {:.1} | {:.1} | {size}",
            median(prove),
            median(verify)
        );
    }
}
