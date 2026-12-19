// SPDX-License-Identifier: MIT OR Apache-2.0

//! The BabyBear⁸ profile's voter proofs (docs/decisions.md, "Faz 11b"): the circuits over the wide hash suite
//! compute exactly the reference values (`zkv_core::derive`, wide), honest proofs verify with every inner layer,
//! and the negative cases are rejected: wrong root, wrong election id, C_e of another s, wrong N_e, vote
//! outside the choices, changed public input, corrupted proof bytes, a proof of the other profile.
//!
//! The wide suite has input cells the narrow one does not (s's zero padding, the zeros after the election id,
//! a Merkle node's zero and tag). [`free_cells_are_constrained`] fills each with a non-zero value, recomputes
//! the permutation honestly and moves the public value to the new output: only the zero (or tag) constraint
//! of that cell can then refuse it. Without it a prover could, for example, give a second N_e for the same s.

use std::panic::{AssertUnwindSafe, catch_unwind};

use p3_air::check_all_constraints;
use p3_field::PrimeCharacteristicRing;
use p3_matrix::dense::RowMajorMatrix;
use zk_pqc_voting_circuits::ballot::{BallotAirWide, BallotWitness};
use zk_pqc_voting_circuits::permit::{PermitAirWide, PermitWitness};
use zk_pqc_voting_circuits::rows::{CircuitSuite, P2_COLS_WIDE, TRACE_ROWS, row_outputs_of};
use zk_pqc_voting_circuits::stark::SurveyAnswer;
use zk_pqc_voting_circuits::stark_bb8::{
    self as bb8, BallotInput, BallotPublic, MAX_PROOF_BYTES, PermitInput, PermitPublic,
    SurveyInput, SurveyPublic,
};
use zkv_core::derive::Secret;
use zkv_core::derive::wide::{Commitment, Nullifier};
use zkv_core::election::{ElectionId, Vote};
use zkv_core::field::{F, WideDigest};
use zkv_core::merkle::{MerklePath, MerkleTree};
use zkv_core::poseidon2::Domain;
use zkv_core::suite::{self, Wide};

const CHOICES: u32 = 4; // 3 candidates + blank vote

/// One election of the BabyBear⁸ profile: its eligibility and voting trees over wide values.
struct Election {
    id: ElectionId,
    depth: usize,
    voters: Vec<Secret>,
    eligibility: MerkleTree<WideDigest>,
    voting: MerkleTree<WideDigest>,
}

impl Election {
    fn new(n: usize, depth: usize) -> Self {
        let id = ElectionId::random().unwrap();
        let voters: Vec<Secret> = (0..n).map(|_| Secret::random().unwrap()).collect();
        let leaves = voters
            .iter()
            .map(|s| s.registration_key_wide().eligibility_leaf(&id).0)
            .collect();
        let commitments = voters.iter().map(|s| s.commitment_wide(&id).0).collect();
        Self {
            id,
            depth,
            eligibility: MerkleTree::build_sorted(leaves, depth).unwrap(),
            voting: MerkleTree::build_sorted(commitments, depth).unwrap(),
            voters,
        }
    }

    fn eligibility_path(&self, s: &Secret) -> MerklePath<WideDigest> {
        let leaf = s.registration_key_wide().eligibility_leaf(&self.id).0;
        self.eligibility
            .path(self.eligibility.position(&leaf).unwrap())
            .unwrap()
    }

    fn voting_path(&self, s: &Secret) -> MerklePath<WideDigest> {
        let leaf = s.commitment_wide(&self.id).0;
        self.voting
            .path(self.voting.position(&leaf).unwrap())
            .unwrap()
    }

    fn ballot_public(&self, s: &Secret, vote: Vote) -> BallotPublic {
        BallotPublic {
            voting_root: self.voting.root(),
            election_id: self.id,
            nullifier: s.nullifier_wide(&self.id),
            vote,
        }
    }

    fn permit_public(&self, s: &Secret) -> PermitPublic {
        PermitPublic {
            eligibility_root: self.eligibility.root(),
            election_id: self.id,
            commitment: s.commitment_wide(&self.id),
        }
    }

    fn ballot_trace(&self, s: &Secret) -> (BallotAirWide, RowMajorMatrix<F>) {
        let air = BallotAirWide::new(self.depth, CHOICES).unwrap();
        let secret = s.field();
        let path = self.voting_path(s);
        let trace = air
            .generate_trace(
                &BallotWitness {
                    secret: &secret,
                    path: &path,
                },
                &self.id,
            )
            .unwrap();
        (air, trace)
    }

    fn permit_trace(&self, s: &Secret) -> (PermitAirWide, RowMajorMatrix<F>) {
        let air = PermitAirWide::new(self.depth).unwrap();
        let secret = s.field();
        let path = self.eligibility_path(s);
        let trace = air
            .generate_trace(
                &PermitWitness {
                    secret: &secret,
                    path: &path,
                },
                &self.id,
            )
            .unwrap();
        (air, trace)
    }
}

/// A digest that differs from `d` in one element.
fn tweak(d: &WideDigest) -> WideDigest {
    let mut x = *d;
    x.0[0] += F::ONE;
    x
}

fn ballot_holds(air: &BallotAirWide, trace: &RowMajorMatrix<F>, public: &BallotPublic) -> bool {
    check_all_constraints(air, trace, &public.to_fields(), Some(1)).is_ok()
}

fn permit_holds(air: &PermitAirWide, trace: &RowMajorMatrix<F>, public: &PermitPublic) -> bool {
    check_all_constraints(air, trace, &public.to_fields(), Some(1)).is_ok()
}

#[test]
fn rows_match_the_wide_reference_derivations() {
    let e = Election::new(5, 3);
    let s = &e.voters[2];

    let (air, trace) = e.permit_trace(s);
    let out = row_outputs_of::<Wide>(&trace, air.program().rows.len());
    let k = s.registration_key_wide();
    assert_eq!(out[0], k.0, "row 0 is the wide K");
    assert_eq!(out[1], k.eligibility_leaf(&e.id).0, "row 1 is the leaf");
    assert_eq!(out[4], e.eligibility.root(), "last level is the root");
    assert_eq!(out[5], s.commitment_wide(&e.id).0, "last row is C_e");

    let (air, trace) = e.ballot_trace(s);
    let out = row_outputs_of::<Wide>(&trace, air.program().rows.len());
    assert_eq!(out[0], s.commitment_wide(&e.id).0, "row 0 is C_e");
    assert_eq!(out[3], e.voting.root(), "last level is the root");
    assert_eq!(out[4], s.nullifier_wide(&e.id).0, "last row is N_e");
}

#[test]
fn honest_witnesses_satisfy_the_constraints() {
    let e = Election::new(5, 3);
    for s in &e.voters {
        let (air, trace) = e.permit_trace(s);
        assert!(permit_holds(&air, &trace, &e.permit_public(s)));
        let (air, trace) = e.ballot_trace(s);
        for v in 0..CHOICES {
            assert!(ballot_holds(&air, &trace, &e.ballot_public(s, Vote(v))));
        }
    }
}

#[test]
fn wrong_statements_violate_the_constraints() {
    let e = Election::new(5, 3);
    let (s, other) = (&e.voters[0], &e.voters[1]);

    let (air, trace) = e.permit_trace(s);
    let honest = e.permit_public(s);
    let mut wrong_root = honest;
    wrong_root.eligibility_root = tweak(&honest.eligibility_root);
    let mut wrong_eid = honest;
    wrong_eid.election_id.0[0] += F::ONE;
    let mut others_ce = honest;
    others_ce.commitment = other.commitment_wide(&e.id);
    for bad in [wrong_root, wrong_eid, others_ce] {
        assert!(!permit_holds(&air, &trace, &bad));
    }

    let (air, trace) = e.ballot_trace(s);
    let honest = e.ballot_public(s, Vote(1));
    let mut wrong_root = honest;
    wrong_root.voting_root = tweak(&honest.voting_root);
    let mut wrong_eid = honest;
    wrong_eid.election_id.0[6] += F::ONE;
    let mut wrong_ne = honest;
    wrong_ne.nullifier = Nullifier(tweak(&honest.nullifier.0));
    let mut others_ne = honest;
    others_ne.nullifier = other.nullifier_wide(&e.id);
    let mut outside = honest;
    outside.vote = Vote(CHOICES);
    for bad in [wrong_root, wrong_eid, wrong_ne, others_ne, outside] {
        assert!(!ballot_holds(&air, &trace, &bad));
    }
    // The narrow N_e of the same voter is not the wide one: the profiles' values are their own.
    assert_ne!(
        &s.nullifier_wide(&e.id).0.to_bytes()[..32],
        &s.nullifier(&e.id).0.to_bytes()[..]
    );
}

/// The trace with one input cell of one row changed and every Poseidon2 column recomputed honestly, and the
/// new output of that row: what a cheating prover would build.
fn with_input_cell(
    trace: &RowMajorMatrix<F>,
    row: usize,
    cell: usize,
    value: F,
) -> (RowMajorMatrix<F>, WideDigest) {
    let width = trace.width;
    let mut inputs: Vec<[F; 32]> = (0..TRACE_ROWS)
        .map(|r| {
            let row = &trace.values[r * width..r * width + P2_COLS_WIDE];
            Wide::inputs(row).try_into().unwrap()
        })
        .collect();
    inputs[row][cell] = value;
    let out = suite::hash::<Wide>(inputs[row]);
    let p2 = Wide::generate_p2(inputs);
    let mut values = trace.values.clone();
    for r in 0..TRACE_ROWS {
        values[r * width..r * width + P2_COLS_WIDE]
            .copy_from_slice(&p2.values[r * P2_COLS_WIDE..(r + 1) * P2_COLS_WIDE]);
    }
    (RowMajorMatrix::new(values, width), out)
}

#[test]
fn free_cells_are_constrained() {
    let depth = 3;
    let e = Election::new(4, depth);
    let s = &e.voters[0];
    let (air, trace) = e.ballot_trace(s);
    let honest = e.ballot_public(s, Vote(2));
    let ne_row = depth + 1; // N_e = H(s ‖ 0 ‖ election id ‖ 0 ‖ NULLIFIER)
    let root_row = depth; // the last Merkle level

    // Rewriting a cell with its own value changes nothing: the helper is faithful.
    let (same, out) = with_input_cell(&trace, ne_row, 8, F::ZERO);
    assert_eq!(out, honest.nullifier.0);
    assert!(ballot_holds(&air, &same, &honest));

    // A second N_e for the same s: s's zero padding (cells 8..15) or the zeros after the election id
    // (22..31) made non-zero. The permutation is honest and N_e is moved to its output.
    for cell in [8, 14, 22, 30] {
        let (bad, out) = with_input_cell(&trace, ne_row, cell, F::ONE);
        let mut public = honest;
        public.nullifier = Nullifier(out);
        assert_ne!(out, honest.nullifier.0);
        assert!(
            !ballot_holds(&air, &bad, &public),
            "N_e row cell {cell} must be constrained"
        );
    }

    // The tag itself: an N_e row hashed under another domain (e.g. as a commitment).
    let (bad, out) = with_input_cell(&trace, ne_row, 31, Domain::Commitment.tag());
    let mut public = honest;
    public.nullifier = Nullifier(out);
    assert!(
        !ballot_holds(&air, &bad, &public),
        "the tag must be constrained"
    );

    // A Merkle node: the zero at 30 and the MERKLE tag at 31 (the root row; the root moves with it).
    for (cell, value) in [(30, F::ONE), (31, F::ZERO), (31, Domain::Nullifier.tag())] {
        let (bad, out) = with_input_cell(&trace, root_row, cell, value);
        let mut public = honest;
        public.voting_root = out;
        assert!(
            !ballot_holds(&air, &bad, &public),
            "Merkle node cell {cell} must be constrained"
        );
    }

    // The permit's K row (s, its padding, zeros up to the tag): its output is private, so the eligibility
    // leaf and the root move with it. Refused all the same.
    let (air, trace) = e.permit_trace(s);
    let honest = e.permit_public(s);
    for cell in [10, 25] {
        let (bad, _) = with_input_cell(&trace, 0, cell, F::ONE);
        assert!(!permit_holds(&air, &bad, &honest), "K row cell {cell}");
    }
}

// --- STARK proofs -------------------------------------------------------------------------------------------

/// Prove and verify both voter proofs and a survey answer, and check the negative cases that need a real proof
/// (changed public input, corrupted bytes, a survey proof as a ballot and the other way round).
#[test]
fn proofs_verify_and_wrong_ones_do_not() {
    {
        {
            let e = Election::new(3, 3);
            let s = &e.voters[1];

            let (proof, public) = bb8::prove_permit(&PermitInput {
                secret: s,
                election_id: &e.id,
                path: &e.eligibility_path(s),
                eligibility_root: e.eligibility.root(),
            })
            .unwrap();
            assert_eq!(public, e.permit_public(s));
            bb8::verify_permit(&proof, &public, e.depth).unwrap();
            let mut other = public;
            other.commitment = Commitment(tweak(&public.commitment.0));
            assert!(bb8::verify_permit(&proof, &other, e.depth).is_err());

            let (proof, public) = bb8::prove_ballot(&BallotInput {
                secret: s,
                election_id: &e.id,
                path: &e.voting_path(s),
                voting_root: e.voting.root(),
                vote: Vote(3),
                choices: CHOICES,
            })
            .unwrap();
            bb8::verify_ballot(&proof, &public, e.depth, CHOICES).unwrap();
            let bytes = bb8::serialize(&proof);
            assert!(bytes.len() <= MAX_PROOF_BYTES);
            let decoded = bb8::decode_canonical(&bytes).expect("canonical bytes");
            bb8::verify_ballot(&decoded, &public, e.depth, CHOICES).unwrap();
            // Changed vote, wrong depth, too few choices, trailing byte, flipped bytes.
            let mut changed = public;
            changed.vote = Vote(0);
            assert!(bb8::verify_ballot(&proof, &changed, e.depth, CHOICES).is_err());
            assert!(bb8::verify_ballot(&proof, &public, e.depth + 1, CHOICES).is_err());
            // Fewer choices than the vote needs: refused (natively, and by the circuit's range constraint).
            assert!(bb8::verify_ballot(&proof, &public, e.depth, 3).is_err());
            let mut longer = bytes.clone();
            longer.push(0);
            assert!(bb8::decode_canonical(&longer).is_none());
            for at in [bytes.len() / 3, bytes.len() / 2, bytes.len() - 5] {
                let mut flipped = bytes.clone();
                flipped[at] ^= 0x01;
                let accepted = bb8::decode_canonical(&flipped)
                    .is_some_and(|p| bb8::verify_ballot(&p, &public, e.depth, CHOICES).is_ok());
                assert!(!accepted, "flipped byte {at}");
            }

            // The survey: bound to the answer, not a ballot, and a ballot proof is not an answer.
            let (survey, sp) = bb8::prove_survey(&SurveyInput {
                secret: s,
                election_id: &e.id,
                path: &e.voting_path(s),
                voting_root: e.voting.root(),
                choices: CHOICES,
                answer: SurveyAnswer::Dispute,
            })
            .unwrap();
            bb8::verify_survey(&survey, &sp, e.depth, CHOICES).unwrap();
            let flipped = SurveyPublic {
                answer: SurveyAnswer::Confirm,
                ..sp.clone()
            };
            assert!(bb8::verify_survey(&survey, &flipped, e.depth, CHOICES).is_err());
            let as_ballot = BallotPublic {
                vote: Vote(0),
                ..public
            };
            assert!(bb8::verify_ballot(&survey, &as_ballot, e.depth, CHOICES).is_err());
            let ballot_as_answer = SurveyPublic {
                voting_root: public.voting_root,
                election_id: public.election_id,
                nullifier: public.nullifier,
                answer: SurveyAnswer::Confirm,
            };
            assert!(bb8::verify_survey(&proof, &ballot_as_answer, e.depth, CHOICES).is_err());
        }
    }
}

/// A cheating prover on a wrong witness: Plonky3 refuses in debug builds, and in release builds the proof it
/// emits does not verify. Both count as a rejection.
#[test]
fn stark_refuses_a_wrong_ballot_statement() {
    let e = Election::new(3, 2);
    let (s, other) = (&e.voters[0], &e.voters[2]);
    let (air, trace) = e.ballot_trace(s);
    let mut public = e.ballot_public(s, Vote(0));
    public.nullifier = other.nullifier_wide(&e.id);
    let pis = public.to_fields();
    let accepted = match catch_unwind(AssertUnwindSafe(|| {
        p3_uni_stark::prove(&bb8::prover_config().unwrap(), &air, trace, &pis)
    })) {
        Ok(Ok(proof)) => bb8::verify_ballot(&proof, &public, e.depth, CHOICES).is_ok(),
        _ => false,
    };
    assert!(!accepted);
}

/// The two profiles' proofs are not interchangeable.
#[test]
fn proofs_of_the_other_profile_are_refused() {
    use zk_pqc_voting_circuits::stark;

    // A BabyBear⁴ ballot proof is not a BabyBear⁸ one.
    let narrow = common_narrow_ballot();
    assert!(bb8::decode_canonical(&narrow).is_none());

    // A BabyBear⁸ proof is not a BabyBear⁴ one.
    let e = Election::new(2, 2);
    let s = &e.voters[0];
    let (proof, _) = bb8::prove_ballot(&BallotInput {
        secret: s,
        election_id: &e.id,
        path: &e.voting_path(s),
        voting_root: e.voting.root(),
        vote: Vote(1),
        choices: CHOICES,
    })
    .unwrap();
    assert!(stark::decode_canonical(&bb8::serialize(&proof)).is_none());
}

/// The count of a BabyBear⁸ election ([`bb8::verify_ballots`]): every honest ballot passes, and each ballot that
/// does not hold is named in its place (another vote, another N_e, broken bytes, a proof of another election's
/// root).
#[test]
fn the_count_verifies_every_ballot_on_its_own() {
    let e = Election::new(3, 2);
    let shape = bb8::ElectionShape {
        voting_root: e.voting.root(),
        election_id: e.id,
        tree_depth: e.depth,
        choices: CHOICES,
    };
    let honest: Vec<bb8::Ballot> = e
        .voters
        .iter()
        .zip([0u32, 1, 3])
        .map(|(s, vote)| {
            let (proof, public) = bb8::prove_ballot(&BallotInput {
                secret: s,
                election_id: &e.id,
                path: &e.voting_path(s),
                voting_root: e.voting.root(),
                vote: Vote(vote),
                choices: CHOICES,
            })
            .unwrap();
            bb8::Ballot {
                nullifier: public.nullifier,
                vote: public.vote,
                proof: bb8::serialize(&proof),
            }
        })
        .collect();
    assert!(
        bb8::verify_ballots(&honest, &shape)
            .iter()
            .all(Result::is_ok)
    );

    let mut wrong = honest.clone();
    wrong[0].vote = Vote(2); // another vote than the proof's
    wrong[1].nullifier = honest[2].nullifier; // another voter's N_e
    wrong[2].proof.push(0); // not the canonical bytes
    let results = bb8::verify_ballots(&wrong, &shape);
    assert!(results.iter().all(Result::is_err), "{results:?}");

    // The same ballots against another voting root (another election's tree).
    let other = bb8::ElectionShape {
        voting_root: tweak(&shape.voting_root),
        ..shape
    };
    assert!(
        bb8::verify_ballots(&honest, &other)
            .iter()
            .all(Result::is_err)
    );
}

/// The bytes of an honest BabyBear⁴ ballot proof.
fn common_narrow_ballot() -> Vec<u8> {
    use zk_pqc_voting_circuits::stark::{BallotInput as NarrowInput, prove_ballot, serialize};
    let id = ElectionId::random().unwrap();
    let voters: Vec<Secret> = (0..2).map(|_| Secret::random().unwrap()).collect();
    let tree =
        MerkleTree::build_sorted(voters.iter().map(|s| s.commitment(&id).0).collect(), 2).unwrap();
    let s = &voters[0];
    let path = tree
        .path(tree.position(&s.commitment(&id).0).unwrap())
        .unwrap();
    let (proof, _) = prove_ballot(&NarrowInput {
        secret: s,
        election_id: &id,
        path: &path,
        voting_root: tree.root(),
        vote: Vote(1),
        choices: CHOICES,
    })
    .unwrap();
    serialize(&proof)
}
