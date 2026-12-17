// SPDX-License-Identifier: MIT OR Apache-2.0

//! Group proofs of a whole election (adapted from the source repository's `tests/groups.rs`):
//! chaining, merging, a double vote across a group border, independent verification.
//!
//! Small elections (tree depth 2, groups of 2 slots) keep these affordable, but they are still
//! heavy: ignored by default, run with `make test-heavy` and in `e2e.yml`.

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use common::Election;
use zk_pqc_voting_circuits::aggregate::{
    AggProof, AggregateError, AggregateStatement, AggregateVerifier, GroupProver, KEY_END,
    deserialize_agg, nullifier_key, serialize_agg, verified_sorted_children,
};
use zk_pqc_voting_circuits::ballot::{Ballot, ElectionShape};
use zk_pqc_voting_circuits::election::{
    ElectionAggregate, Event, Options, aggregate_election, verify_groups,
};
use zk_pqc_voting_circuits::merge::{Place, final_key, layers, samples, verify_final, verify_tree};
use zk_pqc_voting_circuits::receipts::verify_receipt_in;
use zk_pqc_voting_circuits::stark::{BallotInput, prove_ballot, serialize};
use zkv_core::election::Vote;
use zkv_core::field::Digest;

const CHOICES: u32 = 3; // 3 candidates, no blank vote
const DEPTH: usize = 2;

static HEAVY: Mutex<()> = Mutex::new(());

fn shape(e: &Election) -> ElectionShape {
    ElectionShape {
        voting_root: e.voting.root(),
        election_id: e.id,
        tree_depth: e.depth,
        choices: CHOICES,
    }
}

fn ballots(e: &Election, n: usize) -> Vec<Ballot> {
    (0..n)
        .map(|i| {
            let s = &e.voters[i];
            let vote = Vote(i as u32 % CHOICES);
            let (proof, public) = prove_ballot(&BallotInput {
                secret: s,
                election_id: &e.id,
                path: &e.voting_path(s),
                voting_root: e.voting.root(),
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
        .collect()
}

fn quiet(_: Event<'_>) {}

#[test]
#[ignore = "heavy: make test-heavy"]
fn two_groups_chain() {
    let _g = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
    let e = Election::new(4, DEPTH);
    let shape = shape(&e);
    let b = ballots(&e, 4);
    let children = verified_sorted_children(&b, &shape).unwrap();
    let group = GroupProver::new(&children[0].0, &shape, 1).unwrap();
    let entries = zk_pqc_voting_circuits::aggregate::entries_of(&children).unwrap();
    let key1 = nullifier_key(&entries[2].0);
    let (p0, s0) = group
        .prove(&children[..2], vec![0; 3], Digest::ZERO, key1)
        .unwrap();
    let (p1, s1) = group
        .prove(&children[2..], s0.fin.tally.clone(), s0.fin.acc, KEY_END)
        .unwrap();
    let v = group.verifier();
    v.verify(&p0, &s0).unwrap();
    v.verify(&p1, &s1).unwrap();
    let all = AggregateStatement::chain(&[s0.clone(), s1.clone()]).unwrap();
    all.check_election(&shape).unwrap();
    assert_eq!(all.count, 4);
    assert_eq!(all.tally(), vec![2, 1, 1]);
    // Out of order, the chain breaks; a lone first group is not a whole election.
    assert!(AggregateStatement::chain(&[s1, s0.clone()]).is_err());
    assert!(s0.check_election(&shape).is_err());
}

/// The first `n` ballots with the one whose nullifier key is largest copied over another one:
/// sorted, the two copies come last, so with groups of 2 slots and an odd count they land in two
/// different groups.
fn with_duplicate_at_group_border(e: &Election, n: usize) -> Vec<Ballot> {
    let mut b = ballots(e, n);
    let key = |x: &Ballot| x.nullifier.0.to_u32s()[..2].to_vec();
    let top = (0..n).max_by_key(|&i| key(&b[i])).unwrap();
    let victim = usize::from(top == 0);
    b[victim] = b[top].clone();
    b
}

#[test]
#[ignore = "heavy: make test-heavy"]
fn duplicate_across_groups_rejected() {
    let _g = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
    let e = Election::new(4, DEPTH);
    let shape = shape(&e);
    let b = with_duplicate_at_group_border(&e, 3);
    let opts = Options {
        max_group_depth: 1,
        ..Options::default()
    };
    // Native pre-check.
    let err = aggregate_election(&b, &shape, &opts, &quiet).err();
    assert!(
        matches!(err, Some(AggregateError::DuplicateNullifier(..))),
        "{err:?}"
    );
    // The circuit alone, [x, top | top]: group 0 must end below the next group's first key.
    let alone = Options {
        skip_prechecks: true,
        ..opts
    };
    let err = aggregate_election(&b, &shape, &alone, &quiet).err();
    assert!(
        matches!(err, Some(AggregateError::Circuit(_))),
        "the group circuit accepted a double vote across groups: {err:?}"
    );
}

#[test]
#[ignore = "heavy: make test-heavy"]
fn odd_turnout_merges_and_verifies_independently() {
    let _g = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
    let e = Election::new(4, DEPTH);
    let shape = shape(&e);
    let b = ballots(&e, 3);
    let opts = Options {
        max_group_depth: 1,
        merge: true,
        ..Options::default()
    };
    let agg = aggregate_election(&b, &shape, &opts, &quiet).expect("honest election");
    assert_eq!(agg.groups.len(), 2);
    assert_eq!(agg.statement.count, 3);
    assert_eq!(agg.statement.tally(), vec![1, 1, 1]);
    agg.statement.check_election(&shape).unwrap();

    // Independent verifier: its own group key, the chain, then the merge tree.
    let key = AggregateVerifier::derive_group(DEPTH, CHOICES, 1).unwrap();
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
    assert_eq!(verify_groups(&key, &groups).unwrap(), agg.statement);
    let tree = agg.merged.as_ref().expect("merged");
    let levels: Vec<Vec<_>> = tree
        .levels
        .iter()
        .map(|l| {
            l.iter()
                .map(|n| (n.proof.clone(), n.statement.clone()))
                .collect()
        })
        .collect();
    assert_eq!(verify_tree(&key, &levels).unwrap(), agg.statement);
    eprintln!(
        "merged proof: {} KiB",
        serialize_agg(&tree.root().proof).len() / 1024
    );

    // A forged final statement on the merged proof is rejected.
    let mut forged = tree.root().statement.clone();
    forged.fin.tally[0] += 1;
    assert!(tree.root_key().verify(&tree.root().proof, &forged).is_err());
    // Dropping a group breaks the tree.
    let short = vec![levels[0][1..].to_vec()];
    assert!(!matches!(verify_tree(&key, &short), Ok(st) if st == agg.statement));

    // Every voter finds their receipt: group path + group roots → proven commitment.
    let roots = agg.group_roots();
    let commitment = agg.statement.receipt_commitment();
    for x in &b {
        let (g, path) = agg.receipt(&x.nullifier).expect("receipt");
        assert!(verify_receipt_in(
            &x.nullifier,
            x.vote,
            &path,
            g,
            &roots,
            &commitment
        ));
        assert!(!verify_receipt_in(
            &x.nullifier,
            Vote((x.vote.0 + 1) % CHOICES),
            &path,
            g,
            &roots,
            &commitment
        ));
    }
}

type Sample = HashMap<Place, (Arc<AggProof>, AggregateStatement)>;

/// The proofs of `agg` at `places`, as a verifier that downloaded them holds them.
fn proofs_at(agg: &ElectionAggregate, places: &[Place]) -> Sample {
    let levels = &agg.merged.as_ref().expect("merged").levels;
    places
        .iter()
        .map(|&(level, i)| {
            let node = &levels[level][i];
            ((level, i), (node.proof.clone(), node.statement.clone()))
        })
        .collect()
}

/// The short check of the final proof builds its keys from a few published proofs. This is sound only if
/// those proofs cannot steer the key: here the key built from one election's proofs is the other's.
#[test]
#[ignore = "heavy: make test-heavy"]
fn the_final_key_comes_from_the_shape_and_not_from_the_sample() {
    let _g = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
    let opts = Options {
        max_group_depth: 1,
        merge: true,
        ..Options::default()
    };
    // Two elections with other voters, votes and ids; both have two groups (4 and 3 ballots).
    let elections: Vec<(ElectionShape, ElectionAggregate)> = [4, 3]
        .map(|n| {
            let e = Election::new(4, DEPTH);
            let shape = shape(&e);
            let agg = aggregate_election(&ballots(&e, n), &shape, &opts, &quiet).unwrap();
            (shape, agg)
        })
        .into();
    let key = AggregateVerifier::derive_group(DEPTH, CHOICES, 1).unwrap();
    let (a, b) = (&elections[0].1, &elections[1].1);
    let root = |agg: &ElectionAggregate| {
        let root = agg.merged.as_ref().unwrap().root();
        (root.proof.clone(), root.statement.clone())
    };
    let places = samples(2);
    assert_eq!(places, layers(2));

    for (from, other) in [(a, b), (b, a)] {
        let sample = proofs_at(from, &places);
        let (proof, statement) = root(from);
        verify_final(&key, 2, &sample, &proof, &statement).unwrap();
        // The key made from `from`'s proofs accepts the other election's final proof, and refuses it under
        // any other statement.
        let key = final_key(&key, 2, &sample).unwrap();
        let (proof, theirs) = root(other);
        key.verify(&proof, &theirs).unwrap();
        assert!(key.verify(&proof, &statement).is_err());
    }

    // A sample that is missing, that is not a valid proof of its statement, or that mixes two elections.
    let (proof, statement) = root(a);
    let refused = |sample: &Sample| verify_final(&key, 2, sample, &proof, &statement).is_err();
    let good = proofs_at(a, &places);
    let mut missing = good.clone();
    missing.remove(&(0, 1));
    assert!(refused(&missing));
    let mut forged = good.clone();
    forged.get_mut(&(0, 0)).unwrap().1.fin.tally[0] += 1;
    assert!(refused(&forged));
    let mut swapped = good.clone();
    let first = good[&(0, 0)].clone();
    swapped.insert((0, 1), first);
    assert!(refused(&swapped));
    let mut mixed = good;
    mixed.insert((0, 1), proofs_at(b, &places)[&(0, 1)].clone());
    assert!(refused(&mixed));
    // A group's proof is not a final proof.
    let (group, stated) = &proofs_at(a, &places)[&(0, 0)];
    assert!(verify_final(&key, 2, &proofs_at(a, &places), group, stated).is_err());
}
