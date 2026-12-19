// SPDX-License-Identifier: MIT OR Apache-2.0

//! The voter proofs of both proof profiles side by side (docs/decisions.md, "Faz 11b"; docs/METRICS.md,
//! "Faz 11b ölçümleri"): median prove and verify time and proof size of the ballot proof and the permit proof,
//! each on a tree of depth 10 (the largest an election may use), for BabyBear⁴ and BabyBear⁸. The comparison of
//! the three inner layers that chose SHA-256 was made with an earlier form of this example at commit e00a4df
//! (reports/2026-12-18-babybear8-ic-katman.md).
//!
//! `cargo run --release -p zk-pqc-voting-circuits --no-default-features --example bb8_metrics [runs] [only]`
//!
//! - `runs`: timed repetitions after one warm-up proof (default 11); the medians are printed.
//! - `only`: one of `babybear4-ballot`, `babybear4-permit`, `babybear8-ballot`, `babybear8-permit` measures that
//!   proof alone. The process's peak memory (`VmHWM`) is then that proof's own: run each one in its own process
//!   to read the peak memory of each.
//! - Multi-threaded by default (Plonky3's `parallel` feature); `RAYON_NUM_THREADS=1` for one thread, as in a
//!   browser. Build settings (generic x86-64, AVX2, AVX-512) come from `RUSTFLAGS`, see docs/METRICS.md.
//!
//! Prints one JSON object per measured proof, then one line with the process's peak memory.

use std::time::Instant;

use zk_pqc_voting_circuits::stark;
use zk_pqc_voting_circuits::stark_bb8;
use zkv_core::derive::Secret;
use zkv_core::election::{ElectionId, Vote};
use zkv_core::field::{Digest, WideDigest};
use zkv_core::merkle::{MerklePath, root_from_path};

/// Depth of both trees: the largest an election may use.
const DEPTH: usize = 10;
/// Choices of the ballot proof (the vote must be below this).
const CHOICES: u32 = 4;

/// The middle value of `v` (the upper one of the two middles for an even count).
fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// A random path of `DEPTH` levels with narrow (8-element) digests: siblings are random digests, because only the
/// shape of the path matters for the proof's cost.
fn narrow_path(e: &ElectionId) -> MerklePath<Digest> {
    MerklePath {
        siblings: (0..DEPTH)
            .map(|_| Secret::random().unwrap().commitment(e).0)
            .collect(),
        bits: (0..DEPTH).map(|i| i % 3 == 1).collect(),
    }
}

/// The same with wide (15-element) digests, for the BabyBear⁸ profile.
fn wide_path(e: &ElectionId) -> MerklePath<WideDigest> {
    MerklePath {
        siblings: (0..DEPTH)
            .map(|_| Secret::random().unwrap().commitment_wide(e).0)
            .collect(),
        bits: (0..DEPTH).map(|i| i % 3 == 1).collect(),
    }
}

/// Times one proof kind: `run` proves and verifies once and returns (prove ms, verify ms, size in bytes). One
/// warm-up call is not counted; the sizes of all counted proofs give the smallest and largest (they vary by a few
/// hundred bytes, because postcard writes numbers with a variable length).
fn measure(name: &str, runs: usize, mut run: impl FnMut() -> (f64, f64, usize)) {
    run(); // warm-up, not counted
    let (mut prove, mut verify, mut sizes) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..runs {
        let (p, v, s) = run();
        prove.push(p);
        verify.push(v);
        sizes.push(s);
    }
    let (profile, proof) = name.split_once('-').unwrap();
    println!(
        "{{\"profile\":\"{profile}\",\"proof\":\"{proof}\",\"depth\":{DEPTH},\"runs\":{runs},\
         \"prove_ms\":{:.1},\"verify_ms\":{:.2},\"size_bytes_median\":{},\"size_bytes_min\":{},\
         \"size_bytes_max\":{}}}",
        median(prove),
        median(verify),
        median(sizes.iter().map(|&s| s as f64).collect()) as usize,
        sizes.iter().min().unwrap(),
        sizes.iter().max().unwrap(),
    );
}

/// One measurement of one proof: (prove ms, verify ms, size in bytes).
type Sample = (f64, f64, usize);

/// A proof kind by name, with the function that proves and verifies one of it.
type Kind = (&'static str, fn(&ElectionId) -> Sample);

/// Milliseconds since `t`.
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

/// The process's peak resident memory in KiB (`VmHWM` in /proc/self/status; Linux only, `None` elsewhere).
fn peak_rss_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

/// One BabyBear⁴ ballot proof (the default profile, the baseline).
fn bb4_ballot(e: &ElectionId) -> (f64, f64, usize) {
    let s = Secret::random().unwrap();
    let path = narrow_path(e);
    let root = root_from_path(&s.commitment(e).0, &path).unwrap();
    let t = Instant::now();
    let (proof, public) = stark::prove_ballot(&stark::BallotInput {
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
    stark::verify_ballot(&proof, &public, DEPTH, CHOICES).unwrap();
    (p, ms(t), stark::serialize(&proof).len())
}

/// One BabyBear⁴ permit proof.
fn bb4_permit(e: &ElectionId) -> (f64, f64, usize) {
    let s = Secret::random().unwrap();
    let path = narrow_path(e);
    let leaf = s.registration_key().eligibility_leaf(e).0;
    let root = root_from_path(&leaf, &path).unwrap();
    let t = Instant::now();
    let (proof, public) = stark::prove_permit(&stark::PermitInput {
        secret: &s,
        election_id: e,
        path: &path,
        eligibility_root: root,
    })
    .unwrap();
    let p = ms(t);
    let t = Instant::now();
    stark::verify_permit(&proof, &public, DEPTH).unwrap();
    (p, ms(t), stark::serialize(&proof).len())
}

/// One BabyBear⁸ ballot proof.
fn bb8_ballot(e: &ElectionId) -> (f64, f64, usize) {
    let s = Secret::random().unwrap();
    let path = wide_path(e);
    let root = root_from_path(&s.commitment_wide(e).0, &path).unwrap();
    let t = Instant::now();
    let (proof, public) = stark_bb8::prove_ballot(&stark_bb8::BallotInput {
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
    stark_bb8::verify_ballot(&proof, &public, DEPTH, CHOICES).unwrap();
    (p, ms(t), stark_bb8::serialize(&proof).len())
}

/// One BabyBear⁸ permit proof.
fn bb8_permit(e: &ElectionId) -> (f64, f64, usize) {
    let s = Secret::random().unwrap();
    let path = wide_path(e);
    let leaf = s.registration_key_wide().eligibility_leaf(e).0;
    let root = root_from_path(&leaf, &path).unwrap();
    let t = Instant::now();
    let (proof, public) = stark_bb8::prove_permit(&stark_bb8::PermitInput {
        secret: &s,
        election_id: e,
        path: &path,
        eligibility_root: root,
    })
    .unwrap();
    let p = ms(t);
    let t = Instant::now();
    stark_bb8::verify_permit(&proof, &public, DEPTH).unwrap();
    (p, ms(t), stark_bb8::serialize(&proof).len())
}

fn main() {
    let mut args = std::env::args().skip(1);
    let runs: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(11);
    let only = args.next();
    let e = ElectionId::random().unwrap();

    // Every proof kind, by the name `only` selects it with.
    let kinds: [Kind; 4] = [
        ("babybear4-ballot", bb4_ballot),
        ("babybear4-permit", bb4_permit),
        ("babybear8-ballot", bb8_ballot),
        ("babybear8-permit", bb8_permit),
    ];
    if let Some(name) = &only {
        assert!(
            kinds.iter().any(|(k, _)| k == name),
            "unknown proof kind {name}: one of babybear4-ballot, babybear4-permit, babybear8-ballot, babybear8-permit"
        );
    }
    for (name, run) in kinds {
        if only.as_deref().is_none_or(|o| o == name) {
            measure(name, runs, || run(&e));
        }
    }
    // The peak of the whole process: with `only`, that of one proof kind (proving and verifying it).
    let threads = std::env::var("RAYON_NUM_THREADS").unwrap_or_else(|_| "default".into());
    match peak_rss_kib() {
        Some(kib) => println!(
            "{{\"only\":\"{}\",\"rayon_threads\":\"{threads}\",\"peak_rss_mib\":{:.1}}}",
            only.as_deref().unwrap_or("all"),
            kib as f64 / 1024.0
        ),
        None => println!("{{\"peak_rss_mib\":null}}"),
    }
}
