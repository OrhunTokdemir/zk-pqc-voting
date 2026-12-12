// SPDX-License-Identifier: MIT OR Apache-2.0

//! The two voter proofs: honest proofs verify, every value matches the out-of-circuit reference
//! (`zkv_core::derive`), and the phase 2 negative cases are rejected (wrong root, wrong election id,
//! C_e of another s, wrong N_e, vote outside the choices, changed public input).
//!
//! A cheating prover is modelled by running the STARK prover on a trace that does not satisfy the
//! constraints. In debug builds Plonky3 refuses (panics) before proving; in release builds it emits
//! a proof, which must then fail verification. Both count as a rejection.

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use common::{Election, tweak};
use p3_air::check_all_constraints;
use p3_uni_stark::prove;
use zk_pqc_voting_circuits::CircuitError;
use zk_pqc_voting_circuits::ballot::{BallotAir, BallotPublic, BallotWitness, pv as ballot_pv};
use zk_pqc_voting_circuits::permit::{PermitAir, PermitPublic, PermitWitness};
use zk_pqc_voting_circuits::rows::row_outputs;
use zk_pqc_voting_circuits::stark::{
    BallotInput, MAX_PROOF_BYTES, PermitInput, Proof, decode_canonical, deserialize, prove_ballot,
    prove_permit, prover_config, serialize, verify_ballot, verify_permit,
};
use zkv_core::derive::{Nullifier, Secret};
use zkv_core::election::{ElectionId, Vote};
use zkv_core::field::F;
use zkv_core::merkle::MerklePath;

const CHOICES: u32 = 4; // 3 candidates + blank vote

fn permit_constraints_hold(
    depth: usize,
    s: &Secret,
    path: &MerklePath,
    eid: &ElectionId,
    public: &PermitPublic,
) -> bool {
    let air = PermitAir::new(depth).unwrap();
    let secret = s.field();
    let trace = air
        .generate_trace(
            &PermitWitness {
                secret: &secret,
                path,
            },
            eid,
        )
        .unwrap();
    check_all_constraints(&air, &trace, &public.to_fields(), Some(1)).is_ok()
}

/// The STARK pipeline on a possibly invalid witness: does the result verify?
fn permit_stark_accepts(
    depth: usize,
    s: &Secret,
    path: &MerklePath,
    eid: &ElectionId,
    public: &PermitPublic,
) -> bool {
    let air = PermitAir::new(depth).unwrap();
    let secret = s.field();
    let trace = air
        .generate_trace(
            &PermitWitness {
                secret: &secret,
                path,
            },
            eid,
        )
        .unwrap();
    let pis = public.to_fields();
    match catch_unwind(AssertUnwindSafe(|| {
        prove(&prover_config().unwrap(), &air, trace, &pis)
    })) {
        Ok(Ok(proof)) => verify_permit(&proof, public, depth).is_ok(),
        _ => false,
    }
}

fn ballot_trace_ok(
    depth: usize,
    choices: u32,
    s: &Secret,
    path: &MerklePath,
    eid: &ElectionId,
    pis: &[F],
) -> bool {
    let air = BallotAir::new(depth, choices).unwrap();
    let secret = s.field();
    let trace = air
        .generate_trace(
            &BallotWitness {
                secret: &secret,
                path,
            },
            eid,
        )
        .unwrap();
    check_all_constraints(&air, &trace, pis, Some(1)).is_ok()
}

fn ballot_stark_accepts(
    depth: usize,
    s: &Secret,
    path: &MerklePath,
    eid: &ElectionId,
    public: &BallotPublic,
) -> bool {
    let air = BallotAir::new(depth, CHOICES).unwrap();
    let secret = s.field();
    let trace = air
        .generate_trace(
            &BallotWitness {
                secret: &secret,
                path,
            },
            eid,
        )
        .unwrap();
    let pis = public.to_fields();
    match catch_unwind(AssertUnwindSafe(|| {
        prove(&prover_config().unwrap(), &air, trace, &pis)
    })) {
        Ok(Ok(proof)) => verify_ballot(&proof, public, depth, CHOICES).is_ok(),
        _ => false,
    }
}

fn permit(e: &Election, s: &Secret) -> (Proof, PermitPublic) {
    prove_permit(&PermitInput {
        secret: s,
        election_id: &e.id,
        path: &e.eligibility_path(s),
        eligibility_root: e.eligibility.root(),
    })
    .unwrap()
}

fn ballot(e: &Election, s: &Secret, vote: u32) -> (Proof, BallotPublic) {
    prove_ballot(&BallotInput {
        secret: s,
        election_id: &e.id,
        path: &e.voting_path(s),
        voting_root: e.voting.root(),
        vote: Vote(vote),
        choices: CHOICES,
    })
    .unwrap()
}

// --- Reference values -------------------------------------------------------------------------

#[test]
fn permit_rows_match_the_reference_derivations() {
    let e = Election::new(5, 3);
    let s = &e.voters[2];
    let air = PermitAir::new(3).unwrap();
    let secret = s.field();
    let path = e.eligibility_path(s);
    let trace = air
        .generate_trace(
            &PermitWitness {
                secret: &secret,
                path: &path,
            },
            &e.id,
        )
        .unwrap();
    let out = row_outputs(&trace, air.program().rows.len());
    let k = s.registration_key();
    assert_eq!(out[0], k.0, "row 0 is K");
    assert_eq!(out[1], k.eligibility_leaf(&e.id).0, "row 1 is the leaf");
    assert_eq!(out[4], e.eligibility.root(), "last level is the root");
    assert_eq!(out[5], s.commitment(&e.id).0, "last row is C_e");
}

#[test]
fn ballot_rows_match_the_reference_derivations() {
    let e = Election::new(5, 3);
    let s = &e.voters[4];
    let air = BallotAir::new(3, CHOICES).unwrap();
    let secret = s.field();
    let path = e.voting_path(s);
    let trace = air
        .generate_trace(
            &BallotWitness {
                secret: &secret,
                path: &path,
            },
            &e.id,
        )
        .unwrap();
    let out = row_outputs(&trace, air.program().rows.len());
    assert_eq!(out[0], s.commitment(&e.id).0, "row 0 is C_e");
    assert_eq!(out[3], e.voting.root(), "last level is the root");
    assert_eq!(out[4], s.nullifier(&e.id).0, "last row is N_e");
}

#[test]
fn honest_traces_satisfy_the_constraints() {
    let e = Election::new(6, 3);
    for s in &e.voters {
        let public = PermitPublic {
            eligibility_root: e.eligibility.root(),
            election_id: e.id,
            commitment: e.commitment(s),
        };
        assert!(permit_constraints_hold(
            3,
            s,
            &e.eligibility_path(s),
            &e.id,
            &public
        ));
        for vote in 0..CHOICES {
            let public = BallotPublic {
                voting_root: e.voting.root(),
                election_id: e.id,
                nullifier: s.nullifier(&e.id),
                vote: Vote(vote),
            };
            assert!(ballot_trace_ok(
                3,
                CHOICES,
                s,
                &e.voting_path(s),
                &e.id,
                &public.to_fields()
            ));
        }
    }
}

// --- Honest proofs ----------------------------------------------------------------------------

#[test]
fn honest_proofs_verify_and_round_trip() {
    let e = Election::new(3, 3);
    let s = &e.voters[1];
    let (p, public) = permit(&e, s);
    assert_eq!(public.commitment, s.commitment(&e.id));
    assert_eq!(verify_permit(&p, &public, 3), Ok(()));
    let bytes = serialize(&p);
    assert!(bytes.len() < MAX_PROOF_BYTES);
    assert_eq!(
        verify_permit(&deserialize(&bytes).unwrap(), &public, 3),
        Ok(())
    );

    let (b, public) = ballot(&e, s, 3);
    assert_eq!(public.nullifier, s.nullifier(&e.id));
    assert_eq!(verify_ballot(&b, &public, 3, CHOICES), Ok(()));
    let bytes = serialize(&b);
    assert_eq!(
        verify_ballot(&deserialize(&bytes).unwrap(), &public, 3, CHOICES),
        Ok(())
    );
    assert_eq!(BallotPublic::from_fields(&public.to_fields()), Some(public));
    assert!(deserialize(&bytes[..bytes.len() / 2]).is_none());
}

#[test]
fn only_canonical_proof_bytes_decode() {
    // The services accept proof bytes only through `decode_canonical`: one spelling per proof.
    let e = Election::new(3, 3);
    let (b, public) = ballot(&e, &e.voters[0], 1);
    let bytes = serialize(&b);
    let decoded = decode_canonical(&bytes).expect("honest bytes are canonical");
    assert_eq!(verify_ballot(&decoded, &public, 3, CHOICES), Ok(()));

    // postcard ignores trailing bytes; the canonical check does not.
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(
        deserialize(&trailing).is_some(),
        "plain decoding accepts it"
    );
    assert!(decode_canonical(&trailing).is_none());
    // Truncated or oversized input is refused.
    assert!(decode_canonical(&bytes[..bytes.len() - 1]).is_none());
    assert!(decode_canonical(&vec![0; MAX_PROOF_BYTES + 1]).is_none());
}

#[test]
fn largest_election_depth_proves() {
    let depth = zkv_core::merkle::MAX_ELECTION_DEPTH;
    let e = Election::new(4, depth);
    let s = &e.voters[0];
    let (p, public) = permit(&e, s);
    assert_eq!(verify_permit(&p, &public, depth), Ok(()));
    let (b, public) = ballot(&e, s, 0);
    assert_eq!(verify_ballot(&b, &public, depth, CHOICES), Ok(()));
    // A proof does not verify under another depth (the manifest's depth selects the AIR).
    assert!(verify_ballot(&b, &public, depth - 1, CHOICES).is_err());
    assert!(verify_permit(&p, &public_permit(&e, s), depth - 1).is_err());
}

fn public_permit(e: &Election, s: &Secret) -> PermitPublic {
    PermitPublic {
        eligibility_root: e.eligibility.root(),
        election_id: e.id,
        commitment: e.commitment(s),
    }
}

// --- Permit proof: negative cases ---------------------------------------------------------------

#[test]
fn permit_wrong_root_rejected() {
    let e = Election::new(4, 3);
    let s = &e.voters[0];
    let (p, public) = permit(&e, s);
    let mut bad = public;
    bad.eligibility_root = tweak(&public.eligibility_root);
    assert!(verify_permit(&p, &bad, 3).is_err());
    // Proving against a root the leaf is not under fails too.
    assert!(!permit_constraints_hold(
        3,
        s,
        &e.eligibility_path(s),
        &e.id,
        &bad
    ));
    assert!(!permit_stark_accepts(
        3,
        s,
        &e.eligibility_path(s),
        &e.id,
        &bad
    ));
}

#[test]
fn permit_wrong_election_id_rejected() {
    let e = Election::new(4, 3);
    let s = &e.voters[1];
    let (p, public) = permit(&e, s);
    let mut bad = public;
    bad.election_id = ElectionId::random().unwrap();
    assert!(verify_permit(&p, &bad, 3).is_err());
    // A voter cannot reuse their eligibility for another election's commitment.
    let other = ElectionId::random().unwrap();
    let cross = PermitPublic {
        commitment: s.commitment(&other),
        ..public
    };
    assert!(!permit_constraints_hold(
        3,
        s,
        &e.eligibility_path(s),
        &e.id,
        &cross
    ));
    assert!(!permit_stark_accepts(
        3,
        s,
        &e.eligibility_path(s),
        &e.id,
        &cross
    ));
}

#[test]
fn permit_commitment_of_another_secret_rejected() {
    let e = Election::new(4, 3);
    let s = &e.voters[2];
    let outsider = Secret::random().unwrap();
    // Eligible s, but C_e from another s (e.g. to hand a permit to an unregistered person).
    let public = PermitPublic {
        commitment: outsider.commitment(&e.id),
        ..public_permit(&e, s)
    };
    assert!(!permit_constraints_hold(
        3,
        s,
        &e.eligibility_path(s),
        &e.id,
        &public
    ));
    assert!(!permit_stark_accepts(
        3,
        s,
        &e.eligibility_path(s),
        &e.id,
        &public
    ));
    // And the honest proof does not verify for the other commitment.
    let (p, _) = permit(&e, s);
    assert!(verify_permit(&p, &public, 3).is_err());
}

#[test]
fn permit_unregistered_secret_rejected() {
    let e = Election::new(4, 3);
    let outsider = Secret::random().unwrap();
    // Any path of the real tree: the outsider's leaf is not under the root.
    let path = e.eligibility.path(0).unwrap();
    let public = public_permit(&e, &outsider);
    assert!(!permit_constraints_hold(
        3, &outsider, &path, &e.id, &public
    ));
    assert!(!permit_stark_accepts(3, &outsider, &path, &e.id, &public));
}

#[test]
fn permit_flipped_direction_bit_rejected() {
    let e = Election::new(8, 3);
    let s = &e.voters[5];
    let mut path = e.eligibility_path(s);
    path.bits[1] = !path.bits[1];
    let public = public_permit(&e, s);
    assert!(!permit_constraints_hold(3, s, &path, &e.id, &public));
    assert!(!permit_stark_accepts(3, s, &path, &e.id, &public));
}

// --- Ballot proof: negative cases ---------------------------------------------------------------

#[test]
fn ballot_wrong_root_rejected() {
    let e = Election::new(4, 3);
    let s = &e.voters[0];
    let (b, public) = ballot(&e, s, 1);
    let mut bad = public;
    bad.voting_root = tweak(&public.voting_root);
    assert!(verify_ballot(&b, &bad, 3, CHOICES).is_err());
    assert!(!ballot_stark_accepts(3, s, &e.voting_path(s), &e.id, &bad));
}

#[test]
fn ballot_wrong_election_id_rejected() {
    let e = Election::new(4, 3);
    let s = &e.voters[1];
    let (b, public) = ballot(&e, s, 1);
    let mut bad = public;
    bad.election_id = ElectionId::random().unwrap();
    assert!(verify_ballot(&b, &bad, 3, CHOICES).is_err());
    // The nullifier of another election does not fit this election's statement.
    let other = ElectionId::random().unwrap();
    let cross = BallotPublic {
        nullifier: s.nullifier(&other),
        ..public
    };
    assert!(!ballot_trace_ok(
        3,
        CHOICES,
        s,
        &e.voting_path(s),
        &e.id,
        &cross.to_fields()
    ));
    assert!(!ballot_stark_accepts(
        3,
        s,
        &e.voting_path(s),
        &e.id,
        &cross
    ));
}

#[test]
fn ballot_wrong_nullifier_rejected() {
    let e = Election::new(4, 3);
    let s = &e.voters[2];
    let (b, public) = ballot(&e, s, 2);
    // Another voter's N_e, or one derived from K instead of s (what e-Devlet could compute).
    for nf in [
        e.voters[3].nullifier(&e.id),
        Nullifier(tweak(&public.nullifier.0)),
        Nullifier(zkv_core::poseidon2::hash(
            zkv_core::poseidon2::nullifier_input(&s.registration_key().0.0, e.id.elements()),
        )),
    ] {
        let bad = BallotPublic {
            nullifier: nf,
            ..public
        };
        assert!(verify_ballot(&b, &bad, 3, CHOICES).is_err());
        assert!(!ballot_trace_ok(
            3,
            CHOICES,
            s,
            &e.voting_path(s),
            &e.id,
            &bad.to_fields()
        ));
    }
    let bad = BallotPublic {
        nullifier: e.voters[3].nullifier(&e.id),
        ..public
    };
    assert!(!ballot_stark_accepts(3, s, &e.voting_path(s), &e.id, &bad));
}

#[test]
fn ballot_commitment_not_in_tree_rejected() {
    let e = Election::new(4, 3);
    let outsider = Secret::random().unwrap();
    let path = e.voting.path(0).unwrap();
    let public = BallotPublic {
        voting_root: e.voting.root(),
        election_id: e.id,
        nullifier: outsider.nullifier(&e.id),
        vote: Vote(0),
    };
    assert!(!ballot_trace_ok(
        3,
        CHOICES,
        &outsider,
        &path,
        &e.id,
        &public.to_fields()
    ));
    assert!(!ballot_stark_accepts(3, &outsider, &path, &e.id, &public));
}

#[test]
fn ballot_vote_outside_the_choices_rejected() {
    let e = Election::new(4, 3);
    let s = &e.voters[3];
    let path = e.voting_path(s);
    // The honest prover refuses.
    let input = BallotInput {
        secret: s,
        election_id: &e.id,
        path: &path,
        voting_root: e.voting.root(),
        vote: Vote(CHOICES),
        choices: CHOICES,
    };
    assert_eq!(
        prove_ballot(&input).err(),
        Some(CircuitError::Vote(CHOICES))
    );
    // The constraints reject it, for the first invalid value and a large one.
    for vote in [CHOICES, CHOICES + 1, 1_000_000] {
        let public = BallotPublic {
            voting_root: e.voting.root(),
            election_id: e.id,
            nullifier: s.nullifier(&e.id),
            vote: Vote(vote),
        };
        assert!(!ballot_trace_ok(
            3,
            CHOICES,
            s,
            &path,
            &e.id,
            &public.to_fields()
        ));
    }
    // A cheating prover's proof does not verify, even where the native range check is skipped.
    let bad = BallotPublic {
        voting_root: e.voting.root(),
        election_id: e.id,
        nullifier: s.nullifier(&e.id),
        vote: Vote(CHOICES),
    };
    assert!(!ballot_stark_accepts(3, s, &path, &e.id, &bad));
    // A vote that is valid with more choices is not valid with fewer.
    let (b, public) = ballot(&e, s, 3);
    assert_eq!(verify_ballot(&b, &public, 3, 3), Err(CircuitError::Vote(3)));
}

#[test]
fn changed_public_input_rejected() {
    let e = Election::new(4, 3);
    let s = &e.voters[0];
    let (b, public) = ballot(&e, s, 1);
    // Another valid vote: every constraint would still hold, but the statement is in the
    // Fiat–Shamir transcript.
    for vote in [0, 2, 3] {
        let bad = BallotPublic {
            vote: Vote(vote),
            ..public
        };
        assert!(verify_ballot(&b, &bad, 3, CHOICES).is_err(), "vote {vote}");
    }
    // Any single public element changed.
    let fields = public.to_fields();
    for i in 0..ballot_pv::VOTE {
        let mut f = fields.clone();
        f[i] += <F as p3_field::PrimeCharacteristicRing>::ONE;
        let bad = BallotPublic::from_fields(&f).unwrap();
        assert!(verify_ballot(&b, &bad, 3, CHOICES).is_err(), "element {i}");
    }
    // A permit proof is not a ballot proof.
    let (p, _) = permit(&e, s);
    assert!(verify_ballot(&p, &public, 3, CHOICES).is_err());
}

#[test]
fn tampered_proof_bytes_rejected() {
    let e = Election::new(4, 3);
    let s = &e.voters[1];
    let (b, public) = ballot(&e, s, 0);
    let bytes = serialize(&b);
    let mut rejected = 0;
    let positions = [
        bytes.len() / 7,
        bytes.len() / 3,
        bytes.len() / 2,
        bytes.len() - 9,
    ];
    for &i in &positions {
        let mut t = bytes.clone();
        t[i] ^= 0x01;
        match deserialize(&t) {
            None => rejected += 1,
            Some(p) => rejected += usize::from(verify_ballot(&p, &public, 3, CHOICES).is_err()),
        }
    }
    assert_eq!(rejected, positions.len());
}

#[test]
fn unsupported_shapes_are_errors() {
    assert_eq!(PermitAir::new(0).err(), Some(CircuitError::Depth(0)));
    assert_eq!(PermitAir::new(17).err(), Some(CircuitError::Depth(17)));
    assert_eq!(BallotAir::new(3, 1).err(), Some(CircuitError::Choices(1)));
    assert_eq!(
        BallotAir::new(3, 257).err(),
        Some(CircuitError::Choices(257))
    );
    assert!(BallotAir::new(3, 256).is_ok());
}
