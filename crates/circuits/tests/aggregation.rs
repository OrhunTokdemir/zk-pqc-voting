// SPDX-License-Identifier: MIT OR Apache-2.0

//! Recursive aggregation of ballot proofs in one group, and per-voter receipt checks (adapted from
//! the source repository's `tests/aggregation.rs`). Multi-group chaining and merging are in
//! `tests/groups.rs`.
//!
//! Heavy (one STARK verifier circuit per ballot, ~2.3 GB for 8 ballots): every test is ignored by
//! default and runs with `make test-heavy` (release build) and in `e2e.yml`. All tests share one
//! honest aggregate, and every circuit build/run is serialized through `HEAVY` to bound memory.

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Mutex, OnceLock};

use common::{Election, tweak};
use p3_field::PrimeCharacteristicRing;
use zk_pqc_voting_circuits::aggregate::{
    AggregateBundle, AggregateError, AggregateStatement, AggregateVerifier, Child, GroupProver,
    KEY_END, MAX_GROUP_DEPTH, aggregate, aggregate_unchecked, deserialize_agg, entries_of,
    serialize_agg, sort_ballots,
};
use zk_pqc_voting_circuits::ballot::{Ballot, ElectionShape};
use zk_pqc_voting_circuits::receipts::{receipt_commitment, verify_receipt, verify_receipt_in};
use zk_pqc_voting_circuits::stark::{BallotInput, deserialize, prove_ballot, serialize};
use zkv_core::election::Vote;
use zkv_core::field::F;

const CHOICES: u32 = 4; // 3 candidates + blank vote
const DEPTH: usize = 3;

static HEAVY: Mutex<()> = Mutex::new(());

fn shape(e: &Election) -> ElectionShape {
    ElectionShape {
        voting_root: e.voting.root(),
        election_id: e.id,
        tree_depth: e.depth,
        choices: CHOICES,
    }
}

fn vote_of(i: usize) -> Vote {
    Vote(i as u32 % CHOICES)
}

/// Every voter casts `index % CHOICES`.
fn cast(e: &Election, i: usize, vote: Vote) -> Ballot {
    let s = &e.voters[i];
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
}

fn all_ballots(e: &Election) -> Vec<Ballot> {
    (0..e.voters.len())
        .map(|i| cast(e, i, vote_of(i)))
        .collect()
}

struct Fixture {
    e: Election,
    ballots: Vec<Ballot>,
    bundle: AggregateBundle,
    /// Derived independently from a throwaway proof, not from the aggregator.
    verifier: AggregateVerifier,
}

fn fixture() -> &'static Fixture {
    static FX: OnceLock<Fixture> = OnceLock::new();
    FX.get_or_init(|| {
        let _g = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
        let e = Election::new(8, DEPTH);
        let ballots = all_ballots(&e);
        let t = std::time::Instant::now();
        let bundle = aggregate(&ballots, &shape(&e)).expect("honest aggregate");
        eprintln!("aggregated 8 ballots in {:?}", t.elapsed());
        let verifier = AggregateVerifier::derive_group(DEPTH, CHOICES, 3).expect("verifier key");
        Fixture {
            e,
            ballots,
            bundle,
            verifier,
        }
    })
}

/// Children sorted by nullifier key as an honest aggregator would, so the circuit can only object
/// to what the test changed.
fn children(ballots: &[Ballot], shape: &ElectionShape) -> Vec<Child> {
    let mut sorted: Vec<&Ballot> = ballots.iter().collect();
    sorted.sort_by_key(|b| b.nullifier.0.to_u32s()[..2].to_vec());
    sorted
        .into_iter()
        .map(|b| {
            (
                deserialize(&b.proof).unwrap(),
                shape.public(b.nullifier, b.vote).to_fields(),
            )
        })
        .collect()
}

/// The circuit itself must reject: no proof comes out (an error, or a panic in debug builds).
fn circuit_rejects(children: &[Child], shape: &ElectionShape) -> bool {
    let _g = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
    match catch_unwind(AssertUnwindSafe(|| aggregate_unchecked(children, shape))) {
        Ok(Ok(_)) => false,
        Ok(Err(e)) => {
            eprintln!("circuit rejected: {:.200}", e.to_string());
            true
        }
        Err(_) => true,
    }
}

#[test]
#[ignore = "heavy: make test-heavy"]
fn honest_aggregate_verifies_with_independent_key() {
    let f = fixture();
    let st = &f.bundle.statement;
    let shape = shape(&f.e);
    assert_eq!(f.verifier.verify(&f.bundle.proof, st), Ok(()));
    assert_eq!(st.voting_root(), f.e.voting.root());
    assert_eq!(st.election_id(), f.e.id);
    assert_eq!(st.tally(), vec![2, 2, 2, 2]);
    assert_eq!(st.count, 8);
    st.check_election(&shape).unwrap();
    let entries = entries_of(&children(&f.ballots, &shape)).unwrap();
    assert_eq!(
        *st,
        AggregateStatement::for_single_group(&shape, &entries, 8).unwrap()
    );
}

#[test]
#[ignore = "heavy: make test-heavy"]
fn every_voter_receipt_verifies() {
    let f = fixture();
    let root = f.bundle.receipts.root();
    let commitment = f.bundle.statement.receipt_commitment();
    assert_eq!(receipt_commitment(&[root]), commitment);
    for (i, s) in f.e.voters.iter().enumerate() {
        // Voter side: recompute own nullifier, ask the aggregator for the path.
        let nf = s.nullifier(&f.e.id);
        let index = f.bundle.receipts.index_of(&nf).expect("ballot included");
        let path = f.bundle.receipts.path(index).unwrap();
        assert!(
            verify_receipt_in(&nf, vote_of(i), &path, 0, &[root], &commitment),
            "voter {i}"
        );
        assert!(!verify_receipt(
            &nf,
            Vote((vote_of(i).0 + 1) % CHOICES),
            &path,
            &root
        ));
        let mut bad = path.clone();
        bad.siblings[1] = tweak(&bad.siblings[1]);
        assert!(!verify_receipt(&nf, vote_of(i), &bad, &root));
        let mut bad = path.clone();
        bad.bits[2] = !bad.bits[2];
        assert!(!verify_receipt(&nf, vote_of(i), &bad, &root));
    }
    // A group root list that does not fold to the proven commitment.
    let nf = f.e.voters[0].nullifier(&f.e.id);
    let path = f
        .bundle
        .receipts
        .path(f.bundle.receipts.index_of(&nf).unwrap())
        .unwrap();
    assert!(!verify_receipt_in(
        &nf,
        vote_of(0),
        &path,
        0,
        &[tweak(&root)],
        &commitment
    ));
}

#[test]
#[ignore = "heavy: make test-heavy"]
fn wrong_statement_rejected() {
    let f = fixture();
    let ok = &f.bundle.statement;
    let mut cases = Vec::new();
    let mut s = ok.clone();
    s.fin.acc = tweak(&s.fin.acc);
    cases.push(("receipt commitment", s));
    let mut s = ok.clone();
    s.fin.tally[0] += 1;
    s.fin.tally[1] -= 1;
    cases.push(("tally moved between choices", s));
    let mut s = ok.clone();
    s.fin.tally[3] += 1;
    cases.push(("tally inflated", s));
    let mut s = ok.clone();
    s.initial.tally[0] += 1;
    cases.push(("initial tally", s));
    let mut s = ok.clone();
    s.fin.root = tweak(&s.fin.root);
    cases.push(("voting root", s));
    let mut s = ok.clone();
    s.fin.election_id.0[6] += F::ONE;
    cases.push(("election id", s));
    let mut s = ok.clone();
    s.count -= 1;
    cases.push(("count", s));
    let mut s = ok.clone();
    s.initial.key[1] += F::ONE;
    cases.push(("first nullifier key", s));
    let mut s = ok.clone();
    s.fin.key[0] = F::ZERO;
    cases.push(("next key below the last nullifier", s));
    for (what, s) in cases {
        assert!(f.verifier.verify(&f.bundle.proof, &s).is_err(), "{what}");
    }
    // A statement with another choice count is refused before verifying.
    let mut s = ok.clone();
    s.initial.tally.push(0);
    s.fin.tally.push(0);
    assert!(f.verifier.verify(&f.bundle.proof, &s).is_err());
}

#[test]
#[ignore = "heavy: make test-heavy"]
fn tampered_aggregate_proof_rejected() {
    let f = fixture();
    let bytes = serialize_agg(&f.bundle.proof);
    eprintln!("aggregate proof: {} KiB", bytes.len() / 1024);
    assert_eq!(
        f.verifier
            .verify(&deserialize_agg(&bytes).unwrap(), &f.bundle.statement),
        Ok(())
    );
    // The STARK (commitments, openings, FRI) is serialized first; the remaining fields are shape
    // metadata the verifier re-derives from its own key.
    let stark_len = postcard::to_allocvec(&f.bundle.proof.proof).unwrap().len();
    let mut rejected = 0;
    for pos in [
        stark_len / 5,
        stark_len / 2,
        4 * stark_len / 5,
        stark_len - 20,
    ] {
        let mut bad = bytes.clone();
        bad[pos] ^= 1;
        match deserialize_agg(&bad) {
            None => rejected += 1,
            Some(p) => rejected += usize::from(f.verifier.verify(&p, &f.bundle.statement).is_err()),
        }
    }
    assert_eq!(rejected, 4);
    assert!(deserialize_agg(b"not a proof").is_none());
}

#[test]
#[ignore = "heavy: make test-heavy"]
fn wrong_ballot_count_rejected() {
    let f = fixture();
    let shape = shape(&f.e);
    assert_eq!(
        aggregate(&[], &shape).err(),
        Some(AggregateError::WrongCount(0))
    );
    let template = deserialize(&f.ballots[0].proof).unwrap();
    assert!(matches!(
        GroupProver::new(&template, &shape, MAX_GROUP_DEPTH + 1),
        Err(AggregateError::WrongCount(_))
    ));
}

#[test]
#[ignore = "heavy: make test-heavy"]
fn invalid_child_rejected() {
    let f = fixture();
    let shape = shape(&f.e);
    let mut ballots = f.ballots.clone();
    // Claim a different vote than the one proven.
    ballots[4].vote = Vote((ballots[4].vote.0 + 1) % CHOICES);
    assert!(matches!(
        aggregate(&ballots, &shape),
        Err(AggregateError::InvalidChild(4, _))
    ));
    assert!(circuit_rejects(&children(&ballots, &shape), &shape));
}

#[test]
#[ignore = "heavy: make test-heavy"]
fn mixed_elections_rejected() {
    let f = fixture();
    let shape = shape(&f.e);
    // A valid ballot of another election (other id, other voting tree).
    let other = Election::new(8, DEPTH);
    let foreign = cast(&other, 6, Vote(1));
    let mut ballots = f.ballots.clone();
    ballots[6] = foreign.clone();
    assert!(matches!(
        aggregate(&ballots, &shape),
        Err(AggregateError::InvalidChild(6, _))
    ));
    // The foreign child verifies against its own statement, but the circuit demands one root and
    // one election id.
    let mut kids = children(&f.ballots, &shape);
    kids[6] = children(&[foreign], &self::shape(&other)).remove(0);
    assert!(circuit_rejects(&kids, &shape));
}

#[test]
#[ignore = "heavy: make test-heavy"]
fn duplicate_nullifier_rejected() {
    let f = fixture();
    let shape = shape(&f.e);
    // A malicious aggregator: voter 2 appears twice (a second, differently voted ballot), voter 3
    // not at all.
    let again = cast(&f.e, 2, Vote((vote_of(2).0 + 1) % CHOICES));
    let mut ballots = f.ballots.clone();
    ballots[3] = again;
    assert_eq!(
        sort_ballots(&ballots).err(),
        Some(AggregateError::DuplicateNullifier(2, 3))
    );
    assert_eq!(
        aggregate(&ballots, &shape).err(),
        Some(AggregateError::DuplicateNullifier(2, 3))
    );
    // Bypassing the native check, the circuit rejects (keys must strictly increase).
    assert!(circuit_rejects(&children(&ballots, &shape), &shape));
}

#[test]
#[ignore = "heavy: make test-heavy"]
fn verifier_key_does_not_depend_on_template() {
    let f = fixture();
    let _g = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
    let other = Election::new(2, DEPTH);
    let template = deserialize(&cast(&other, 1, Vote(2)).proof).unwrap();
    let key = AggregateVerifier::from_template(&template, DEPTH, CHOICES, 3).unwrap();
    assert_eq!(key.verify(&f.bundle.proof, &f.bundle.statement), Ok(()));
    // A key for another choice count does not accept it.
    let key5 = AggregateVerifier::from_template(&template, DEPTH, CHOICES + 1, 3).unwrap();
    let mut st = f.bundle.statement.clone();
    st.initial.tally.push(0);
    st.fin.tally.push(0);
    assert!(key5.verify(&f.bundle.proof, &st).is_err());
}

#[test]
#[ignore = "heavy: make test-heavy"]
fn partly_filled_group_verifies() {
    let f = fixture();
    let _g = HEAVY.lock().unwrap_or_else(|e| e.into_inner());
    let shape = shape(&f.e);
    // 5 ballots in a group of 8 slots: inactive slots add nothing.
    let bundle = aggregate(&f.ballots[..5], &shape).unwrap();
    assert_eq!(bundle.statement.count, 5);
    assert_eq!(bundle.statement.tally(), vec![2, 1, 1, 1]);
    assert_eq!(bundle.statement.fin.key, KEY_END);
    assert_eq!(f.verifier.verify(&bundle.proof, &bundle.statement), Ok(()));
    bundle.statement.check_election(&shape).unwrap();
}
