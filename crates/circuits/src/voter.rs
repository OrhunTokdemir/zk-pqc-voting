// SPDX-License-Identifier: MIT OR Apache-2.0

//! A voter's three proofs in both proof profiles behind one interface: [`VoterProofs`] is implemented for the
//! hash suites of `zkv_core::suite`, [`Narrow`] (BabyBear⁴, [`crate::stark`]) and [`Wide`] (BabyBear⁸,
//! [`crate::stark_bb8`]).
//!
//! It is the proof half of `zkv_api::profile::VoterProfile` (that crate does not depend on this one): a
//! device's steps, written once over the profile, prove through these functions and send the bytes. Each
//! function only calls the profile's own prover or verifier; nothing about the circuits changes.
//!
//! The `verify_*` functions take the public values as digests and decode the proof bytes exactly as the
//! services do ([`crate::stark::decode_canonical`], [`crate::stark_bb8::decode_canonical`]). They are for the
//! in-memory services of the device tests; the services themselves keep their own code.

use zkv_core::derive::Secret;
use zkv_core::election::{ElectionId, Vote};
use zkv_core::merkle::MerklePath;
pub use zkv_core::suite::{Narrow, Suite, Wide};

use crate::CircuitError;
use crate::stark::SurveyAnswer;
use crate::{stark, stark_bb8};

/// Proves and checks a voter's permit, ballot and survey proofs in one profile.
pub trait VoterProofs: Suite {
    /// Proof 1: this s's K is a leaf of the eligibility tree with `root` (its path is `path`), and C_e is
    /// its commitment for `election`. Returns the proof's canonical bytes.
    fn prove_permit(
        secret: &Secret,
        election: &ElectionId,
        path: &MerklePath<Self::Digest>,
        root: Self::Digest,
    ) -> Result<Vec<u8>, CircuitError>;

    /// Proof 2: C_e is a leaf of the voting tree with `root`, N_e is this s's, and `vote` is one of
    /// `choices`.
    fn prove_ballot(
        secret: &Secret,
        election: &ElectionId,
        path: &MerklePath<Self::Digest>,
        root: Self::Digest,
        vote: Vote,
        choices: u32,
    ) -> Result<Vec<u8>, CircuitError>;

    /// The survey proof: the ballot circuit, with the answer bound into the transcript.
    fn prove_survey(
        secret: &Secret,
        election: &ElectionId,
        path: &MerklePath<Self::Digest>,
        root: Self::Digest,
        choices: u32,
        answer: SurveyAnswer,
    ) -> Result<Vec<u8>, CircuitError>;

    /// Whether `proof` is a valid permit proof for C_e `commitment` under the eligibility `root`.
    fn verify_permit_proof(
        proof: &[u8],
        root: Self::Digest,
        election: &ElectionId,
        commitment: Self::Digest,
        depth: usize,
    ) -> bool;

    /// Whether `proof` is a valid ballot proof for (`nullifier`, `vote`) under the voting `root`.
    fn verify_ballot_proof(
        proof: &[u8],
        root: Self::Digest,
        election: &ElectionId,
        nullifier: Self::Digest,
        vote: Vote,
        depth: usize,
        choices: u32,
    ) -> bool;

    /// Whether `proof` is a valid survey proof of `answer` for `nullifier` under the voting `root`.
    fn verify_survey_proof(
        proof: &[u8],
        root: Self::Digest,
        election: &ElectionId,
        nullifier: Self::Digest,
        answer: SurveyAnswer,
        depth: usize,
        choices: u32,
    ) -> bool;
}

/// BabyBear⁴: the narrow circuits, [`crate::stark`].
impl VoterProofs for Narrow {
    fn prove_permit(
        secret: &Secret,
        election: &ElectionId,
        path: &MerklePath<Self::Digest>,
        root: Self::Digest,
    ) -> Result<Vec<u8>, CircuitError> {
        let (proof, _) = stark::prove_permit(&stark::PermitInput {
            secret,
            election_id: election,
            path,
            eligibility_root: root,
        })?;
        Ok(stark::serialize(&proof))
    }

    fn prove_ballot(
        secret: &Secret,
        election: &ElectionId,
        path: &MerklePath<Self::Digest>,
        root: Self::Digest,
        vote: Vote,
        choices: u32,
    ) -> Result<Vec<u8>, CircuitError> {
        let (proof, _) = stark::prove_ballot(&stark::BallotInput {
            secret,
            election_id: election,
            path,
            voting_root: root,
            vote,
            choices,
        })?;
        Ok(stark::serialize(&proof))
    }

    fn prove_survey(
        secret: &Secret,
        election: &ElectionId,
        path: &MerklePath<Self::Digest>,
        root: Self::Digest,
        choices: u32,
        answer: SurveyAnswer,
    ) -> Result<Vec<u8>, CircuitError> {
        let (proof, _) = stark::prove_survey(&stark::SurveyInput {
            secret,
            election_id: election,
            path,
            voting_root: root,
            choices,
            answer,
        })?;
        Ok(stark::serialize(&proof))
    }

    fn verify_permit_proof(
        proof: &[u8],
        root: Self::Digest,
        election: &ElectionId,
        commitment: Self::Digest,
        depth: usize,
    ) -> bool {
        let public = crate::permit::PermitPublic {
            eligibility_root: root,
            election_id: *election,
            commitment: zkv_core::Commitment(commitment),
        };
        stark::decode_canonical(proof)
            .is_some_and(|p| stark::verify_permit(&p, &public, depth).is_ok())
    }

    fn verify_ballot_proof(
        proof: &[u8],
        root: Self::Digest,
        election: &ElectionId,
        nullifier: Self::Digest,
        vote: Vote,
        depth: usize,
        choices: u32,
    ) -> bool {
        let public = crate::ballot::BallotPublic {
            voting_root: root,
            election_id: *election,
            nullifier: zkv_core::Nullifier(nullifier),
            vote,
        };
        stark::decode_canonical(proof)
            .is_some_and(|p| stark::verify_ballot(&p, &public, depth, choices).is_ok())
    }

    fn verify_survey_proof(
        proof: &[u8],
        root: Self::Digest,
        election: &ElectionId,
        nullifier: Self::Digest,
        answer: SurveyAnswer,
        depth: usize,
        choices: u32,
    ) -> bool {
        let public = stark::SurveyPublic {
            voting_root: root,
            election_id: *election,
            nullifier: zkv_core::Nullifier(nullifier),
            answer,
        };
        stark::decode_canonical(proof)
            .is_some_and(|p| stark::verify_survey(&p, &public, depth, choices).is_ok())
    }
}

/// BabyBear⁸: the wide circuits, [`crate::stark_bb8`].
impl VoterProofs for Wide {
    fn prove_permit(
        secret: &Secret,
        election: &ElectionId,
        path: &MerklePath<Self::Digest>,
        root: Self::Digest,
    ) -> Result<Vec<u8>, CircuitError> {
        let (proof, _) = stark_bb8::prove_permit(&stark_bb8::PermitInput {
            secret,
            election_id: election,
            path,
            eligibility_root: root,
        })?;
        Ok(stark_bb8::serialize(&proof))
    }

    fn prove_ballot(
        secret: &Secret,
        election: &ElectionId,
        path: &MerklePath<Self::Digest>,
        root: Self::Digest,
        vote: Vote,
        choices: u32,
    ) -> Result<Vec<u8>, CircuitError> {
        let (proof, _) = stark_bb8::prove_ballot(&stark_bb8::BallotInput {
            secret,
            election_id: election,
            path,
            voting_root: root,
            vote,
            choices,
        })?;
        Ok(stark_bb8::serialize(&proof))
    }

    fn prove_survey(
        secret: &Secret,
        election: &ElectionId,
        path: &MerklePath<Self::Digest>,
        root: Self::Digest,
        choices: u32,
        answer: SurveyAnswer,
    ) -> Result<Vec<u8>, CircuitError> {
        let (proof, _) = stark_bb8::prove_survey(&stark_bb8::SurveyInput {
            secret,
            election_id: election,
            path,
            voting_root: root,
            choices,
            answer,
        })?;
        Ok(stark_bb8::serialize(&proof))
    }

    fn verify_permit_proof(
        proof: &[u8],
        root: Self::Digest,
        election: &ElectionId,
        commitment: Self::Digest,
        depth: usize,
    ) -> bool {
        let public = stark_bb8::PermitPublic {
            eligibility_root: root,
            election_id: *election,
            commitment: zkv_core::derive::wide::Commitment(commitment),
        };
        stark_bb8::decode_canonical(proof)
            .is_some_and(|p| stark_bb8::verify_permit(&p, &public, depth).is_ok())
    }

    fn verify_ballot_proof(
        proof: &[u8],
        root: Self::Digest,
        election: &ElectionId,
        nullifier: Self::Digest,
        vote: Vote,
        depth: usize,
        choices: u32,
    ) -> bool {
        let public = stark_bb8::BallotPublic {
            voting_root: root,
            election_id: *election,
            nullifier: zkv_core::derive::wide::Nullifier(nullifier),
            vote,
        };
        stark_bb8::decode_canonical(proof)
            .is_some_and(|p| stark_bb8::verify_ballot(&p, &public, depth, choices).is_ok())
    }

    fn verify_survey_proof(
        proof: &[u8],
        root: Self::Digest,
        election: &ElectionId,
        nullifier: Self::Digest,
        answer: SurveyAnswer,
        depth: usize,
        choices: u32,
    ) -> bool {
        let public = stark_bb8::SurveyPublic {
            voting_root: root,
            election_id: *election,
            nullifier: zkv_core::derive::wide::Nullifier(nullifier),
            answer,
        };
        stark_bb8::decode_canonical(proof)
            .is_some_and(|p| stark_bb8::verify_survey(&p, &public, depth, choices).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use zkv_core::merkle::MerkleTree;

    use super::*;

    const DEPTH: usize = 2;
    const CHOICES: u32 = 3;

    /// One voter's permit and ballot proofs in profile `P` among two other voters: each verifies with its
    /// own public values and with no other. `leaf`, `commitment` and `nullifier` are the profile's values of
    /// an s (K's eligibility leaf, C_e, N_e) as digests.
    fn round_trip<P: VoterProofs>(
        leaf: impl Fn(&Secret, &ElectionId) -> P::Digest,
        commitment: impl Fn(&Secret, &ElectionId) -> P::Digest,
        nullifier: impl Fn(&Secret, &ElectionId) -> P::Digest,
    ) {
        let id = ElectionId::from_bytes(&[3; 28]).unwrap();
        let voters = [1u8, 2, 3].map(|b| Secret::from_bytes([b; 32]));
        let me = &voters[1];
        let tree = |of: &dyn Fn(&Secret, &ElectionId) -> P::Digest| {
            let leaves = voters.iter().map(|s| of(s, &id)).collect();
            MerkleTree::build_sorted(leaves, DEPTH).unwrap()
        };

        let eligibility = tree(&leaf);
        let path = eligibility
            .path(eligibility.position(&leaf(me, &id)).unwrap())
            .unwrap();
        let proof = P::prove_permit(me, &id, &path, eligibility.root()).unwrap();
        let root = eligibility.root();
        assert!(P::verify_permit_proof(
            &proof,
            root,
            &id,
            commitment(me, &id),
            DEPTH
        ));
        // Another voter's C_e, another election, a flipped byte: refused.
        assert!(!P::verify_permit_proof(
            &proof,
            root,
            &id,
            commitment(&voters[0], &id),
            DEPTH
        ));
        let other = ElectionId::from_bytes(&[4; 28]).unwrap();
        assert!(!P::verify_permit_proof(
            &proof,
            root,
            &other,
            commitment(me, &other),
            DEPTH
        ));
        let mut broken = proof.clone();
        let middle = broken.len() / 2;
        broken[middle] ^= 1;
        assert!(!P::verify_permit_proof(
            &broken,
            root,
            &id,
            commitment(me, &id),
            DEPTH
        ));

        let voting = tree(&commitment);
        let path = voting
            .path(voting.position(&commitment(me, &id)).unwrap())
            .unwrap();
        let root = voting.root();
        let proof = P::prove_ballot(me, &id, &path, root, Vote(2), CHOICES).unwrap();
        let n = nullifier(me, &id);
        assert!(P::verify_ballot_proof(
            &proof,
            root,
            &id,
            n,
            Vote(2),
            DEPTH,
            CHOICES
        ));
        assert!(!P::verify_ballot_proof(
            &proof,
            root,
            &id,
            n,
            Vote(1),
            DEPTH,
            CHOICES
        ));
        let theirs = nullifier(&voters[2], &id);
        assert!(!P::verify_ballot_proof(
            &proof,
            root,
            &id,
            theirs,
            Vote(2),
            DEPTH,
            CHOICES
        ));
        // A vote outside the choices is not proved.
        assert!(P::prove_ballot(me, &id, &path, root, Vote(CHOICES), CHOICES).is_err());
    }

    #[test]
    fn babybear4_proofs_verify_with_their_own_values_only() {
        round_trip::<Narrow>(
            |s, id| *s.registration_key().eligibility_leaf(id).digest(),
            |s, id| *s.commitment(id).digest(),
            |s, id| *s.nullifier(id).digest(),
        );
    }

    #[test]
    fn babybear8_proofs_verify_with_their_own_values_only() {
        round_trip::<Wide>(
            |s, id| *s.registration_key_wide().eligibility_leaf(id).digest(),
            |s, id| *s.commitment_wide(id).digest(),
            |s, id| *s.nullifier_wide(id).digest(),
        );
    }
}
