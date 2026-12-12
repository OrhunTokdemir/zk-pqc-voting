// SPDX-License-Identifier: MIT OR Apache-2.0

//! Aggregation metrics (docs/METRICS.md): group proof time, merge time, proof sizes, peak memory
//! and the independent verifier's time, for one election of random voters.
//! `cargo run --release -p zk-pqc-voting-circuits --example aggregation_metrics [ballots] [group depth]`
//! (defaults 64 and 5: two full groups of 32, merged). Tree depth 10, 3 choices, one group at a time.

use std::time::Instant;

use zk_pqc_voting_circuits::aggregate::{AggregateVerifier, deserialize_agg, serialize_agg};
use zk_pqc_voting_circuits::ballot::{Ballot, ElectionShape};
use zk_pqc_voting_circuits::election::{Options, aggregate_election, verify_groups};
use zk_pqc_voting_circuits::merge::verify_tree;
use zk_pqc_voting_circuits::stark::{BallotInput, prove_ballot, serialize};
use zkv_core::derive::Secret;
use zkv_core::election::{ElectionId, Vote};
use zkv_core::merkle::MerkleTree;

const DEPTH: usize = 10;
const CHOICES: u32 = 3;

/// Peak resident memory of this process so far (Linux `VmHWM`), MiB.
fn peak_rss_mib() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb: f64 = status
        .lines()
        .find_map(|l| l.strip_prefix("VmHWM:"))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    Some(kb / 1024.0)
}

fn secs(t: Instant) -> f64 {
    t.elapsed().as_secs_f64()
}

fn main() {
    let mut args = std::env::args()
        .skip(1)
        .map(|a| a.parse::<usize>().unwrap());
    let n = args.next().unwrap_or(64);
    let group_depth = args.next().unwrap_or(5);
    let id = ElectionId::random().unwrap();
    let voters: Vec<Secret> = (0..n).map(|_| Secret::random().unwrap()).collect();
    let tree =
        MerkleTree::build_sorted(voters.iter().map(|s| s.commitment(&id).0).collect(), DEPTH)
            .unwrap();
    let t = Instant::now();
    let ballots: Vec<Ballot> = voters
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let vote = Vote(i as u32 % CHOICES);
            let path = tree
                .path(tree.position(&s.commitment(&id).0).unwrap())
                .unwrap();
            let (proof, public) = prove_ballot(&BallotInput {
                secret: s,
                election_id: &id,
                path: &path,
                voting_root: tree.root(),
                vote,
                choices: CHOICES,
            })
            .unwrap();
            Ballot {
                nullifier: public.nullifier,
                vote,
                proof: serialize(&proof),
            }
        })
        .collect();
    println!("ballots: {n}, proved in {:.1} s", secs(t));
    let shape = ElectionShape {
        voting_root: tree.root(),
        election_id: id,
        tree_depth: DEPTH,
        choices: CHOICES,
    };
    let opts = Options {
        max_group_depth: group_depth,
        merge: true,
        ..Options::default()
    };
    let t = Instant::now();
    let agg = aggregate_election(&ballots, &shape, &opts, &|_| {}).unwrap();
    let total = secs(t);
    let group_ms: Vec<f64> = agg.groups.iter().map(|g| g.prove_ms).collect();
    println!(
        "groups: {} of {} slots; prove s per group: {:?}",
        agg.groups.len(),
        1 << agg.plan.group_depth,
        group_ms
            .iter()
            .map(|ms| (ms / 100.0).round() / 10.0)
            .collect::<Vec<_>>()
    );
    println!(
        "group proof bytes: {}",
        serialize_agg(&agg.groups[0].proof).len()
    );
    if let Some(tree) = &agg.merged {
        for (level, nodes) in tree.levels.iter().enumerate().skip(1) {
            for node in nodes {
                if let Some(m) = node.timing {
                    println!(
                        "merge level {level}: build {:.1} s, prove {:.1} s, verify {:.2} s",
                        m.build_ms / 1e3,
                        m.prove_ms / 1e3,
                        m.verify_ms / 1e3
                    );
                }
            }
        }
        println!(
            "merged proof bytes: {}",
            serialize_agg(&tree.root().proof).len()
        );
    }
    println!(
        "aggregator total: {total:.1} s (build {:.1} s, merge {:.1} s); peak RSS {:.0} MiB",
        agg.build_ms / 1e3,
        agg.merge_ms / 1e3,
        peak_rss_mib().unwrap_or(f64::NAN)
    );
    // The independent verifier's side (what verifier-cli does with the proofs, as read from bytes).
    let t = Instant::now();
    let key = AggregateVerifier::derive_group(DEPTH, CHOICES, agg.plan.group_depth).unwrap();
    let derive = secs(t);
    let groups: Vec<_> = agg
        .groups
        .iter()
        .map(|g| {
            (
                deserialize_agg(&serialize_agg(&g.proof)).unwrap(),
                g.statement.clone(),
            )
        })
        .collect();
    let t = Instant::now();
    verify_groups(&key, &groups).unwrap();
    let groups_s = secs(t);
    let mut tree_s = 0.0;
    if let Some(tree) = &agg.merged {
        let levels: Vec<_> = tree
            .levels
            .iter()
            .map(|l| {
                l.iter()
                    .map(|n| (n.proof.clone(), n.statement.clone()))
                    .collect::<Vec<_>>()
            })
            .collect();
        let t = Instant::now();
        verify_tree(&key, &levels).unwrap();
        tree_s = secs(t);
    }
    println!(
        "verifier: derive group key {derive:.1} s, verify groups {groups_s:.2} s, rebuild merge keys and verify tree {tree_s:.1} s"
    );
}
