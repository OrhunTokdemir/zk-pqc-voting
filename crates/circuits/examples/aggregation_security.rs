// SPDX-License-Identifier: MIT OR Apache-2.0

//! Soundness of the aggregation proofs (`security::batch_estimate`), from the tables their
//! verifiers fix. `cargo run --release -p zk-pqc-voting-circuits --example aggregation_security
//! [choices] [merge ballots]`: group circuits of 2..32 slots at tree depth 10, then, if
//! `merge ballots > 0`, one election of that many ballots in groups of 32, merged, to read the
//! merge circuits (their shape depends on real child proofs) and to check the table shapes against
//! the openings of real proofs.

use zk_pqc_voting_circuits::aggregate::{
    AggProof, AggregateVerifier, MAX_GROUP_DEPTH, opened_shapes, table_shapes,
};
use zk_pqc_voting_circuits::ballot::{Ballot, ElectionShape};
use zk_pqc_voting_circuits::election::{Options, aggregate_election};
use zk_pqc_voting_circuits::security::{MEVCUT, TableShape, batch_estimate, digest_collision_bits};
use zk_pqc_voting_circuits::stark::{BallotInput, prove_ballot, serialize};
use zkv_core::derive::Secret;
use zkv_core::election::{ElectionId, Vote};
use zkv_core::merkle::{MAX_ELECTION_DEPTH, MerkleTree};

fn report(name: &str, tables: &[TableShape]) {
    let e = batch_estimate(&MEVCUT.aggregation, tables);
    println!("\n{name}: {} tables", tables.len());
    for t in tables {
        println!(
            "  2^{:<2} rows  width {:>4} (+{:>2} prep)  constraints {:>5}  degree {}  chunks {}  lookups {:>2} ({} messages, width ≤ {})",
            t.log_rows,
            t.main_width,
            t.preprocessed_width,
            t.num_constraints,
            t.max_constraint_degree,
            t.num_quotient_chunks,
            t.num_lookups,
            t.lookup_messages,
            t.max_message_width
        );
    }
    for (regime, r) in [
        ("legacy", &e.legacy),
        ("conjectured", &e.conjectured),
        ("proven", &e.proven),
    ] {
        let terms: Vec<String> = r.terms.iter().map(|(l, b)| format!("{l} {b:.1}")).collect();
        println!(
            "  {regime:<11} {:.1} bits (binding: {}) — {}",
            r.soundness,
            r.binding,
            terms.join(", ")
        );
    }
    println!(
        "  overall (hash cap {:.1}): {:.1} conjectured, {:.1} proven; quantum heuristic {:.1}",
        digest_collision_bits(),
        e.conjectured.total(),
        e.proven.total(),
        e.conjectured.quantum_soundness()
    );
}

/// The shapes agree with what a real proof opens.
fn check(tables: &[TableShape], proof: &AggProof) {
    let opened = opened_shapes(proof);
    assert_eq!(opened.len(), tables.len(), "table count");
    for (t, o) in tables.iter().zip(opened) {
        // Permutation columns are extension-field columns, opened coordinate by coordinate.
        let permutation = if t.num_lookups > 0 {
            (t.num_lookups + 1) * MEVCUT.aggregation.extension_degree
        } else {
            0
        };
        assert_eq!(
            o,
            (
                t.log_rows,
                t.main_width,
                t.main_next,
                t.preprocessed_width,
                t.preprocessed_next && t.preprocessed_width > 0,
                t.num_quotient_chunks,
                permutation
            ),
            "opened shape of a table"
        );
    }
}

fn main() {
    let mut args = std::env::args()
        .skip(1)
        .map(|a| a.parse::<usize>().unwrap());
    let choices = args.next().unwrap_or(3) as u32;
    let ballots = args.next().unwrap_or(0);
    let depth = MAX_ELECTION_DEPTH;
    println!(
        "aggregation proof: BabyBear^4, non-hiding, blowup 8, 40 queries, arity 2, 16-bit grinding"
    );
    for g in 1..=MAX_GROUP_DEPTH {
        let key = AggregateVerifier::derive_group(depth, choices, g).unwrap();
        let tables = table_shapes(key.circuit_verifier()).unwrap();
        report(
            &format!(
                "group of {} (tree depth {depth}, {choices} choices)",
                1 << g
            ),
            &tables,
        );
    }
    if ballots == 0 {
        return;
    }
    let id = ElectionId::random().unwrap();
    let voters: Vec<Secret> = (0..ballots).map(|_| Secret::random().unwrap()).collect();
    let tree =
        MerkleTree::build_sorted(voters.iter().map(|s| s.commitment(&id).0).collect(), depth)
            .unwrap();
    let ballots: Vec<Ballot> = voters
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let vote = Vote(i as u32 % choices);
            let path = tree
                .path(tree.position(&s.commitment(&id).0).unwrap())
                .unwrap();
            let (proof, public) = prove_ballot(&BallotInput {
                secret: s,
                election_id: &id,
                path: &path,
                voting_root: tree.root(),
                vote,
                choices,
            })
            .unwrap();
            Ballot {
                nullifier: public.nullifier,
                vote,
                proof: serialize(&proof),
            }
        })
        .collect();
    let shape = ElectionShape {
        voting_root: tree.root(),
        election_id: id,
        tree_depth: depth,
        choices,
    };
    let opts = Options {
        max_group_depth: MAX_GROUP_DEPTH,
        merge: true,
        ..Options::default()
    };
    let agg = aggregate_election(&ballots, &shape, &opts, &|_| {}).unwrap();
    let group = table_shapes(agg.group_key.circuit_verifier()).unwrap();
    check(&group, &agg.groups[0].proof);
    let tree = agg.merged.as_ref().expect("more than one group");
    for (level, nodes) in tree.levels.iter().enumerate().skip(1) {
        for (i, node) in nodes.iter().enumerate() {
            if node.timing.is_none() {
                continue;
            }
            let tables = table_shapes(tree.keys[node.shape].circuit_verifier()).unwrap();
            check(&tables, &node.proof);
            report(&format!("merge level {level}, node {i}"), &tables);
        }
    }
    println!("\ntable shapes match the openings of real group and merge proofs");
}
