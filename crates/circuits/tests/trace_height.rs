// SPDX-License-Identifier: MIT OR Apache-2.0

//! The verifiers accept one trace height only (docs/decisions.md, "Faz 15", "İz yüksekliği").
//!
//! A STARK proof carries the height of its trace (`degree_bits`), so its prover chooses it. An eligible voter
//! can build a proof of a true statement over a trace of another height by repeating the padding rows, and
//! Plonky3's own verifier accepts it. Such a ballot must not be counted: the aggregation circuit is built for
//! one shape, so a single one would make the aggregation of the whole election fail after the voting closed.
//!
//! Each test first shows that Plonky3 accepts the proof (so it is refused for its height and nothing else),
//! then that our verifier does not.

mod common;

use common::Election;
use p3_matrix::Matrix;
use p3_matrix::dense::RowMajorMatrix;
use p3_uni_stark::{prove, verify};
use zk_pqc_voting_circuits::CircuitError;
use zk_pqc_voting_circuits::ballot::{
    Ballot, BallotAir, BallotAirWide, BallotPublic, BallotWitness, ElectionShape,
};
use zk_pqc_voting_circuits::permit::{PermitAir, PermitPublic, PermitWitness};
use zk_pqc_voting_circuits::rows::TRACE_ROWS;
use zk_pqc_voting_circuits::stark::{self, SurveyAnswer};
use zk_pqc_voting_circuits::stark_bb8 as bb8;
use zkv_core::election::Vote;
use zkv_core::field::F;
use zkv_core::merkle::MerkleTree;

const CHOICES: u32 = 4; // 3 candidates + blank vote
const DEPTH: usize = 3;

/// `trace` cut or extended to `rows` rows. Its last rows are padding (no row of the program), so repeating the
/// last one keeps every constraint satisfied.
fn resized(trace: RowMajorMatrix<F>, rows: usize) -> RowMajorMatrix<F> {
    let width = trace.width();
    let mut values = trace.values;
    let padding = values[(TRACE_ROWS - 1) * width..].to_vec();
    values.truncate(rows.min(TRACE_ROWS) * width);
    while values.len() < rows * width {
        values.extend_from_slice(&padding);
    }
    RowMajorMatrix::new(values, width)
}

/// Whether `result` refuses the proof because of its height.
fn wrong_height(result: Result<(), CircuitError>) -> bool {
    matches!(result, Err(CircuitError::Height(_)))
}

#[test]
fn a_babybear4_ballot_of_another_height_is_refused() {
    let e = Election::new(2, DEPTH);
    let s = &e.voters[0];
    let vote = Vote(1);
    let air = BallotAir::new(DEPTH, CHOICES).unwrap();
    let public = BallotPublic {
        voting_root: e.voting.root(),
        election_id: e.id,
        nullifier: s.nullifier(&e.id),
        vote,
    };
    let shape = ElectionShape {
        voting_root: e.voting.root(),
        election_id: e.id,
        tree_depth: DEPTH,
        choices: CHOICES,
    };
    // 128 rows is the least the hiding PCS takes with this profile's queries.
    for rows in [128, TRACE_ROWS, 512, 1024] {
        let secret = s.field();
        let path = e.voting_path(s);
        let witness = BallotWitness {
            secret: &secret,
            path: &path,
        };
        let trace = resized(air.generate_trace(&witness, &e.id).unwrap(), rows);
        let config = stark::prover_config().unwrap();
        let proof = prove(&config, &air, trace, &public.to_fields()).unwrap();
        verify(&stark::verifier_config(), &air, &proof, &public.to_fields())
            .unwrap_or_else(|e| panic!("Plonky3 accepts {rows} rows: {e:?}"));

        // The proof itself, and the published bytes as the worker, the aggregator and a recount check them.
        let direct = stark::verify_ballot(&proof, &public, DEPTH, CHOICES);
        let ballot = Ballot {
            nullifier: public.nullifier,
            vote,
            proof: stark::serialize(&proof),
        };
        let published = ballot.verify(&shape).map(drop);
        if rows == TRACE_ROWS {
            direct.unwrap();
            published.unwrap();
        } else {
            assert!(wrong_height(direct), "{rows} rows");
            assert!(wrong_height(published), "{rows} rows, published bytes");
        }
    }
}

#[test]
fn a_babybear4_permit_of_another_height_is_refused() {
    let e = Election::new(2, DEPTH);
    let s = &e.voters[0];
    let air = PermitAir::new(DEPTH).unwrap();
    let public = PermitPublic {
        eligibility_root: e.eligibility.root(),
        election_id: e.id,
        commitment: s.commitment(&e.id),
    };
    for rows in [128, TRACE_ROWS, 512] {
        let secret = s.field();
        let path = e.eligibility_path(s);
        let witness = PermitWitness {
            secret: &secret,
            path: &path,
        };
        let trace = resized(air.generate_trace(&witness, &e.id).unwrap(), rows);
        let config = stark::prover_config().unwrap();
        let proof = prove(&config, &air, trace, &public.to_fields()).unwrap();
        verify(&stark::verifier_config(), &air, &proof, &public.to_fields())
            .unwrap_or_else(|e| panic!("Plonky3 accepts {rows} rows: {e:?}"));
        let ours = stark::verify_permit(&proof, &public, DEPTH);
        if rows == TRACE_ROWS {
            ours.unwrap();
        } else {
            assert!(wrong_height(ours), "{rows} rows");
        }
    }
}

#[test]
fn a_babybear8_ballot_of_another_height_is_refused() {
    let e = Election::new(2, DEPTH);
    let s = &e.voters[0];
    let leaves = e
        .voters
        .iter()
        .map(|s| s.commitment_wide(&e.id).0)
        .collect();
    let voting = MerkleTree::build_sorted(leaves, DEPTH).unwrap();
    let path = voting
        .path(voting.position(&s.commitment_wide(&e.id).0).unwrap())
        .unwrap();
    let air = BallotAirWide::new(DEPTH, CHOICES).unwrap();
    let public = bb8::BallotPublic {
        voting_root: voting.root(),
        election_id: e.id,
        nullifier: s.nullifier_wide(&e.id),
        vote: Vote(1),
    };
    for rows in [TRACE_ROWS, 512] {
        let secret = s.field();
        let witness = BallotWitness {
            secret: &secret,
            path: &path,
        };
        let trace = resized(air.generate_trace(&witness, &e.id).unwrap(), rows);
        let config = bb8::prover_config().unwrap();
        let proof = prove(&config, &air, trace, &public.to_fields()).unwrap();
        verify(&bb8::verifier_config(), &air, &proof, &public.to_fields())
            .unwrap_or_else(|e| panic!("Plonky3 accepts {rows} rows: {e:?}"));
        let ours = bb8::verify_ballot(&proof, &public, DEPTH, CHOICES);
        if rows == TRACE_ROWS {
            ours.unwrap();
        } else {
            assert!(wrong_height(ours), "{rows} rows");
        }
    }
}

/// The other verifiers make the same check: an honest proof passes, and the same proof claiming another height is
/// refused for that height, before the STARK verifier sees it.
#[test]
fn every_verifier_checks_the_claimed_height() {
    let e = Election::new(2, DEPTH);
    let s = &e.voters[0];

    let (mut survey, public) = stark::prove_survey(&stark::SurveyInput {
        secret: s,
        election_id: &e.id,
        path: &e.voting_path(s),
        voting_root: e.voting.root(),
        choices: CHOICES,
        answer: SurveyAnswer::Confirm,
    })
    .unwrap();
    stark::verify_survey(&survey, &public, DEPTH, CHOICES).unwrap();
    survey.degree_bits += 1;
    assert!(wrong_height(stark::verify_survey(
        &survey, &public, DEPTH, CHOICES
    )));

    // The BabyBear⁸ profile, over trees of the same voters' wide values.
    let tree = |leaves| MerkleTree::build_sorted(leaves, DEPTH).unwrap();
    let leaf = |s: &zkv_core::Secret| s.registration_key_wide().eligibility_leaf(&e.id).0;
    let eligibility = tree(e.voters.iter().map(leaf).collect());
    let voting = tree(
        e.voters
            .iter()
            .map(|s| s.commitment_wide(&e.id).0)
            .collect(),
    );

    let (mut permit, public) = bb8::prove_permit(&bb8::PermitInput {
        secret: s,
        election_id: &e.id,
        path: &eligibility
            .path(eligibility.position(&leaf(s)).unwrap())
            .unwrap(),
        eligibility_root: eligibility.root(),
    })
    .unwrap();
    bb8::verify_permit(&permit, &public, DEPTH).unwrap();
    permit.degree_bits += 1;
    assert!(wrong_height(bb8::verify_permit(&permit, &public, DEPTH)));

    let (mut survey, public) = bb8::prove_survey(&bb8::SurveyInput {
        secret: s,
        election_id: &e.id,
        path: &voting
            .path(voting.position(&s.commitment_wide(&e.id).0).unwrap())
            .unwrap(),
        voting_root: voting.root(),
        choices: CHOICES,
        answer: SurveyAnswer::Dispute,
    })
    .unwrap();
    bb8::verify_survey(&survey, &public, DEPTH, CHOICES).unwrap();
    survey.degree_bits += 1;
    assert!(wrong_height(bb8::verify_survey(
        &survey, &public, DEPTH, CHOICES
    )));
}
