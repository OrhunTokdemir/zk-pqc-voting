// SPDX-License-Identifier: MIT OR Apache-2.0

//! The voter's side of the two proof profiles behind one interface (docs/decisions.md, "Faz 11b").
//!
//! [`VoterProfile`] says, for each profile, which values a device derives from s, which bodies it sends and
//! reads, and which checks it runs on every signed answer:
//!
//! | | [`Narrow`] (BabyBear⁴) | [`Wide`] (BabyBear⁸) |
//! |---|---|---|
//! | K, C_e, N_e | 32-byte digests | 60-byte digests |
//! | bodies and checks | [`crate::edevlet`], [`crate::voting`] | [`crate::wide`] |
//! | OHTTP request | 1 bucket | 2 buckets, every request |
//!
//! A device's steps (the voter application's `crates/wasm`, devtool's fake voters) are written once over
//! `P: VoterProfile`, and the election's signed manifest picks `P` (`proof_profile`). Each profile keeps its
//! own types, so a narrow value is never sent in a BabyBear⁸ election's request and a wide permit never passes
//! for a narrow C_e: mixing them does not compile.
//!
//! **Nothing here is a new check.** Every function only selects the profile's existing code; the checks
//! themselves stay in [`crate::edevlet`], [`crate::voting`] and [`crate::wide`], where their tests are.
//!
//! The markers are the hash suites of `zkv_core::suite`: a profile's digests are its suite's.

use core::fmt;
use core::hash::Hash;

use serde::Serialize;
use serde::de::DeserializeOwned;
use zkv_core::derive::Secret;
use zkv_core::manifest::ProofProfile;
use zkv_core::statement::{Signed, Statement};
pub use zkv_core::suite::{Narrow, Suite, Wide};
use zkv_core::{ElectionId, Vote};

#[cfg(any(feature = "aws-lc", feature = "libcrux"))]
use crate::ClientCheckError;
use crate::voting::{BallotState, CommitmentState, SurveyAnswer};
use crate::{API_VERSION, ProofBytes, edevlet, voting, wide};

/// A value a device derives from s (C_e, N_e): copied, compared, sorted, sent as hex.
pub trait Value:
    Copy + Eq + Ord + Hash + fmt::Debug + Serialize + DeserializeOwned + Send + Sync + 'static
{
}

impl<T> Value for T where
    T: Copy + Eq + Ord + Hash + fmt::Debug + Serialize + DeserializeOwned + Send + Sync + 'static
{
}

/// A signed statement a device keeps (a permit, a receipt) or shows (a result).
pub trait Kept: Statement + Clone + PartialEq + Eq + fmt::Debug + Send + Sync + 'static {}

impl<T> Kept for T where T: Statement + Clone + PartialEq + Eq + fmt::Debug + Send + Sync + 'static {}

/// A JSON body of the API, with its version field `v`.
pub trait Body:
    Serialize + DeserializeOwned + Clone + fmt::Debug + PartialEq + Send + Sync + 'static
{
    /// The body's `v`: the device reads an answer only if it is [`API_VERSION`].
    fn version(&self) -> u16;
}

/// Gives each listed body type its [`Body::version`].
macro_rules! bodies {
    ($($t:ty),* $(,)?) => {
        $(impl Body for $t {
            fn version(&self) -> u16 {
                self.v
            }
        })*
    };
}

bodies!(
    edevlet::EligibilityTree,
    edevlet::PermitRequest,
    edevlet::PermitResponse,
    voting::CommitmentRequest,
    voting::CommitmentStatusRequest,
    voting::CommitmentResponse,
    voting::VotingTree,
    voting::BallotRequest,
    voting::BallotStatusRequest,
    voting::BallotResponse,
    voting::SurveyRequest,
    voting::ResultResponse,
    wide::EligibilityTree,
    wide::PermitRequest,
    wide::PermitResponse,
    wide::CommitmentRequest,
    wide::CommitmentStatusRequest,
    wide::CommitmentResponse,
    wide::VotingTree,
    wide::BallotRequest,
    wide::BallotStatusRequest,
    wide::BallotResponse,
    wide::SurveyRequest,
    wide::ResultResponse,
);

/// What a voter's device does differently in the two proof profiles. See the module documentation.
pub trait VoterProfile: Suite {
    /// OHTTP buckets every anonymous request of this profile's elections is padded to
    /// (`zkv_ohttp::padding::encode_request_padded`): within a profile all requests look the same.
    const REQUEST_BUCKETS: usize;

    /// C_e: the voter's commitment for one election, a leaf of the voting tree.
    type Commitment: Value;
    /// N_e: the nullifier, one per voter and election.
    type Nullifier: Value;
    /// e-Devlet's permit on a C_e.
    type Permit: Kept;
    /// The voting server's receipt for a counted ballot.
    type Receipt: Kept;
    /// The result the administration signs.
    type ElectionResult: Kept + Serialize;

    type EligibilityTree: Body;
    type PermitRequest: Body;
    type PermitResponse: Body;
    type CommitmentRequest: Body;
    type CommitmentStatusRequest: Body;
    type CommitmentResponse: Body;
    type VotingTree: Body;
    type BallotRequest: Body;
    type BallotStatusRequest: Body;
    type BallotResponse: Body;
    type SurveyRequest: Body;
    type ResultResponse: Body;

    /// Whether an election that signed `profile` is one of this profile.
    fn is_profile_of(profile: ProofProfile) -> bool;

    // --- Values from s ---------------------------------------------------------------------------------------

    fn commitment(secret: &Secret, election: &ElectionId) -> Self::Commitment;
    fn nullifier(secret: &Secret, election: &ElectionId) -> Self::Nullifier;
    /// This voter's eligibility-tree leaf: H(K ‖ election_id ‖ ELIGIBILITY) with this profile's K.
    fn eligibility_leaf(secret: &Secret, election: &ElectionId) -> Self::Digest;
    /// C_e as a voting-tree leaf.
    fn commitment_digest(commitment: &Self::Commitment) -> Self::Digest;
    /// N_e as the hex text of receipts, links and the published list (64 or 120 characters).
    fn nullifier_hex(nullifier: &Self::Nullifier) -> String;

    // --- Requests ----------------------------------------------------------------------------------------------

    /// `POST /v1/permits` (e-Devlet, through the relay).
    fn permit_request(
        election: ElectionId,
        commitment: Self::Commitment,
        proof: ProofBytes,
    ) -> Self::PermitRequest;
    /// `POST /v1/commitments` (voting server, through the relay).
    fn commitment_request(
        permit: Signed<Self::Permit>,
        proof: ProofBytes,
    ) -> Self::CommitmentRequest;
    /// `POST /v1/commitments/status`.
    fn commitment_status_request(
        election: ElectionId,
        commitment: Self::Commitment,
    ) -> Self::CommitmentStatusRequest;
    /// `POST /v1/ballots`.
    fn ballot_request(
        election: ElectionId,
        nullifier: Self::Nullifier,
        vote: Vote,
        proof: ProofBytes,
    ) -> Self::BallotRequest;
    /// `POST /v1/ballots/status`.
    fn ballot_status_request(
        election: ElectionId,
        nullifier: Self::Nullifier,
    ) -> Self::BallotStatusRequest;
    /// `POST /v1/survey`.
    fn survey_request(
        election: ElectionId,
        nullifier: Self::Nullifier,
        answer: SurveyAnswer,
        proof: ProofBytes,
    ) -> Self::SurveyRequest;

    // --- Reading answers (after their checks) ----------------------------------------------------------------

    /// The permit of a checked [`VoterProfile::verify_permit`] answer.
    fn permit_of(response: Self::PermitResponse) -> Signed<Self::Permit>;
    /// Which C_e the answer is about, and the server's word on it.
    fn commitment_state(response: &Self::CommitmentResponse)
    -> (Self::Commitment, CommitmentState);
    /// The server's word on an N_e, with the receipt once the ballot counts (check it with
    /// [`VoterProfile::verify_receipt`]).
    fn ballot_state(
        response: &Self::BallotResponse,
    ) -> (BallotState, Option<&Signed<Self::Receipt>>);
    fn receipt_vote(receipt: &Self::Receipt) -> Vote;
    fn receipt_nullifier(receipt: &Self::Receipt) -> Self::Nullifier;

    // --- Checks of signed answers ------------------------------------------------------------------------------

    /// e-Devlet's signed eligibility tree for `election`; returns its leaves (sorted, as published).
    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    fn verify_eligibility_tree(
        tree: &Self::EligibilityTree,
        edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
        election: &ElectionId,
        depth: u8,
    ) -> Result<Vec<Self::Digest>, ClientCheckError>;
    /// e-Devlet signed exactly `commitment` for `election`.
    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    fn verify_permit(
        response: &Self::PermitResponse,
        edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
        election: &ElectionId,
        commitment: &Self::Commitment,
    ) -> Result<(), ClientCheckError>;
    /// The administration's signed voting tree, every leaf with e-Devlet's permit; returns its leaves (sorted).
    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    fn verify_voting_tree(
        tree: &Self::VotingTree,
        admin_key: &zkv_pq_crypto::mldsa::PublicKey,
        election: &ElectionId,
        depth: u8,
        edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
    ) -> Result<Vec<Self::Digest>, ClientCheckError>;
    /// The voting server signed a receipt for exactly this election, N_e and vote.
    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    fn verify_receipt(
        response: &Self::BallotResponse,
        server_key: &zkv_pq_crypto::mldsa::PublicKey,
        election: &ElectionId,
        nullifier: &Self::Nullifier,
        vote: Vote,
    ) -> Result<(), ClientCheckError>;
    /// The administration signed a result that fits `manifest`.
    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    fn verify_result<'a>(
        response: &'a Self::ResultResponse,
        admin_key: &zkv_pq_crypto::mldsa::PublicKey,
        manifest: &zkv_core::manifest::Manifest,
    ) -> Result<&'a Self::ElectionResult, ClientCheckError>;
}

/// The BabyBear⁴ profile: the narrow values, [`crate::edevlet`] and [`crate::voting`].
impl VoterProfile for Narrow {
    const REQUEST_BUCKETS: usize = 1;

    type Commitment = zkv_core::Commitment;
    type Nullifier = zkv_core::Nullifier;
    type Permit = zkv_core::statement::Permit;
    type Receipt = zkv_core::statement::Receipt;
    type ElectionResult = zkv_core::statement::ElectionResult;

    type EligibilityTree = edevlet::EligibilityTree;
    type PermitRequest = edevlet::PermitRequest;
    type PermitResponse = edevlet::PermitResponse;
    type CommitmentRequest = voting::CommitmentRequest;
    type CommitmentStatusRequest = voting::CommitmentStatusRequest;
    type CommitmentResponse = voting::CommitmentResponse;
    type VotingTree = voting::VotingTree;
    type BallotRequest = voting::BallotRequest;
    type BallotStatusRequest = voting::BallotStatusRequest;
    type BallotResponse = voting::BallotResponse;
    type SurveyRequest = voting::SurveyRequest;
    type ResultResponse = voting::ResultResponse;

    fn is_profile_of(profile: ProofProfile) -> bool {
        matches!(profile, ProofProfile::BabyBear4 { .. })
    }

    fn commitment(secret: &Secret, election: &ElectionId) -> Self::Commitment {
        secret.commitment(election)
    }

    fn nullifier(secret: &Secret, election: &ElectionId) -> Self::Nullifier {
        secret.nullifier(election)
    }

    fn eligibility_leaf(secret: &Secret, election: &ElectionId) -> Self::Digest {
        *secret
            .registration_key()
            .eligibility_leaf(election)
            .digest()
    }

    fn commitment_digest(commitment: &Self::Commitment) -> Self::Digest {
        *commitment.digest()
    }

    fn nullifier_hex(nullifier: &Self::Nullifier) -> String {
        nullifier.to_hex()
    }

    fn permit_request(
        election: ElectionId,
        commitment: Self::Commitment,
        proof: ProofBytes,
    ) -> Self::PermitRequest {
        edevlet::PermitRequest {
            v: API_VERSION,
            election_id: election,
            commitment,
            proof,
        }
    }

    fn commitment_request(
        permit: Signed<Self::Permit>,
        proof: ProofBytes,
    ) -> Self::CommitmentRequest {
        voting::CommitmentRequest {
            v: API_VERSION,
            permit,
            proof,
        }
    }

    fn commitment_status_request(
        election: ElectionId,
        commitment: Self::Commitment,
    ) -> Self::CommitmentStatusRequest {
        voting::CommitmentStatusRequest {
            v: API_VERSION,
            election_id: election,
            commitment,
        }
    }

    fn ballot_request(
        election: ElectionId,
        nullifier: Self::Nullifier,
        vote: Vote,
        proof: ProofBytes,
    ) -> Self::BallotRequest {
        voting::BallotRequest {
            v: API_VERSION,
            election_id: election,
            nullifier,
            vote,
            proof,
        }
    }

    fn ballot_status_request(
        election: ElectionId,
        nullifier: Self::Nullifier,
    ) -> Self::BallotStatusRequest {
        voting::BallotStatusRequest {
            v: API_VERSION,
            election_id: election,
            nullifier,
        }
    }

    fn survey_request(
        election: ElectionId,
        nullifier: Self::Nullifier,
        answer: SurveyAnswer,
        proof: ProofBytes,
    ) -> Self::SurveyRequest {
        voting::SurveyRequest {
            v: API_VERSION,
            election_id: election,
            nullifier,
            answer,
            proof,
        }
    }

    fn permit_of(response: Self::PermitResponse) -> Signed<Self::Permit> {
        response.permit
    }

    fn commitment_state(
        response: &Self::CommitmentResponse,
    ) -> (Self::Commitment, CommitmentState) {
        (response.commitment, response.state)
    }

    fn ballot_state(
        response: &Self::BallotResponse,
    ) -> (BallotState, Option<&Signed<Self::Receipt>>) {
        (response.state, response.receipt.as_ref())
    }

    fn receipt_vote(receipt: &Self::Receipt) -> Vote {
        receipt.vote
    }

    fn receipt_nullifier(receipt: &Self::Receipt) -> Self::Nullifier {
        receipt.nullifier
    }

    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    fn verify_eligibility_tree(
        tree: &Self::EligibilityTree,
        edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
        election: &ElectionId,
        depth: u8,
    ) -> Result<Vec<Self::Digest>, ClientCheckError> {
        edevlet::verify_eligibility_tree(tree, edevlet_key, election, depth)?;
        Ok(tree.leaves.iter().map(|l| *l.digest()).collect())
    }

    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    fn verify_permit(
        response: &Self::PermitResponse,
        edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
        election: &ElectionId,
        commitment: &Self::Commitment,
    ) -> Result<(), ClientCheckError> {
        edevlet::verify_permit(response, edevlet_key, election, commitment)
    }

    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    fn verify_voting_tree(
        tree: &Self::VotingTree,
        admin_key: &zkv_pq_crypto::mldsa::PublicKey,
        election: &ElectionId,
        depth: u8,
        edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
    ) -> Result<Vec<Self::Digest>, ClientCheckError> {
        voting::verify_voting_tree(tree, admin_key, election, depth, edevlet_key)?;
        Ok(tree.leaves.iter().map(|l| *l.commitment.digest()).collect())
    }

    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    fn verify_receipt(
        response: &Self::BallotResponse,
        server_key: &zkv_pq_crypto::mldsa::PublicKey,
        election: &ElectionId,
        nullifier: &Self::Nullifier,
        vote: Vote,
    ) -> Result<(), ClientCheckError> {
        voting::verify_receipt(response, server_key, election, nullifier, vote)
    }

    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    fn verify_result<'a>(
        response: &'a Self::ResultResponse,
        admin_key: &zkv_pq_crypto::mldsa::PublicKey,
        manifest: &zkv_core::manifest::Manifest,
    ) -> Result<&'a Self::ElectionResult, ClientCheckError> {
        voting::verify_result(response, admin_key, manifest)
    }
}

/// The BabyBear⁸ profile: the wide values and [`crate::wide`].
impl VoterProfile for Wide {
    const REQUEST_BUCKETS: usize = zkv_ohttp::padding::BABYBEAR8_REQUEST_BUCKETS;

    type Commitment = zkv_core::derive::wide::Commitment;
    type Nullifier = zkv_core::derive::wide::Nullifier;
    type Permit = zkv_core::statement::wide::Permit;
    type Receipt = zkv_core::statement::wide::Receipt;
    type ElectionResult = zkv_core::statement::wide::ElectionResult;

    type EligibilityTree = wide::EligibilityTree;
    type PermitRequest = wide::PermitRequest;
    type PermitResponse = wide::PermitResponse;
    type CommitmentRequest = wide::CommitmentRequest;
    type CommitmentStatusRequest = wide::CommitmentStatusRequest;
    type CommitmentResponse = wide::CommitmentResponse;
    type VotingTree = wide::VotingTree;
    type BallotRequest = wide::BallotRequest;
    type BallotStatusRequest = wide::BallotStatusRequest;
    type BallotResponse = wide::BallotResponse;
    type SurveyRequest = wide::SurveyRequest;
    type ResultResponse = wide::ResultResponse;

    fn is_profile_of(profile: ProofProfile) -> bool {
        profile == ProofProfile::BabyBear8
    }

    fn commitment(secret: &Secret, election: &ElectionId) -> Self::Commitment {
        secret.commitment_wide(election)
    }

    fn nullifier(secret: &Secret, election: &ElectionId) -> Self::Nullifier {
        secret.nullifier_wide(election)
    }

    fn eligibility_leaf(secret: &Secret, election: &ElectionId) -> Self::Digest {
        *secret
            .registration_key_wide()
            .eligibility_leaf(election)
            .digest()
    }

    fn commitment_digest(commitment: &Self::Commitment) -> Self::Digest {
        *commitment.digest()
    }

    fn nullifier_hex(nullifier: &Self::Nullifier) -> String {
        nullifier.to_hex()
    }

    fn permit_request(
        election: ElectionId,
        commitment: Self::Commitment,
        proof: ProofBytes,
    ) -> Self::PermitRequest {
        wide::PermitRequest {
            v: API_VERSION,
            election_id: election,
            commitment,
            proof,
        }
    }

    fn commitment_request(
        permit: Signed<Self::Permit>,
        proof: ProofBytes,
    ) -> Self::CommitmentRequest {
        wide::CommitmentRequest {
            v: API_VERSION,
            permit,
            proof,
        }
    }

    fn commitment_status_request(
        election: ElectionId,
        commitment: Self::Commitment,
    ) -> Self::CommitmentStatusRequest {
        wide::CommitmentStatusRequest {
            v: API_VERSION,
            election_id: election,
            commitment,
        }
    }

    fn ballot_request(
        election: ElectionId,
        nullifier: Self::Nullifier,
        vote: Vote,
        proof: ProofBytes,
    ) -> Self::BallotRequest {
        wide::BallotRequest {
            v: API_VERSION,
            election_id: election,
            nullifier,
            vote,
            proof,
        }
    }

    fn ballot_status_request(
        election: ElectionId,
        nullifier: Self::Nullifier,
    ) -> Self::BallotStatusRequest {
        wide::BallotStatusRequest {
            v: API_VERSION,
            election_id: election,
            nullifier,
        }
    }

    fn survey_request(
        election: ElectionId,
        nullifier: Self::Nullifier,
        answer: SurveyAnswer,
        proof: ProofBytes,
    ) -> Self::SurveyRequest {
        wide::SurveyRequest {
            v: API_VERSION,
            election_id: election,
            nullifier,
            answer,
            proof,
        }
    }

    fn permit_of(response: Self::PermitResponse) -> Signed<Self::Permit> {
        response.permit
    }

    fn commitment_state(
        response: &Self::CommitmentResponse,
    ) -> (Self::Commitment, CommitmentState) {
        (response.commitment, response.state)
    }

    fn ballot_state(
        response: &Self::BallotResponse,
    ) -> (BallotState, Option<&Signed<Self::Receipt>>) {
        (response.state, response.receipt.as_ref())
    }

    fn receipt_vote(receipt: &Self::Receipt) -> Vote {
        receipt.vote
    }

    fn receipt_nullifier(receipt: &Self::Receipt) -> Self::Nullifier {
        receipt.nullifier
    }

    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    fn verify_eligibility_tree(
        tree: &Self::EligibilityTree,
        edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
        election: &ElectionId,
        depth: u8,
    ) -> Result<Vec<Self::Digest>, ClientCheckError> {
        wide::verify_eligibility_tree(tree, edevlet_key, election, depth)?;
        Ok(tree.leaves.iter().map(|l| *l.digest()).collect())
    }

    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    fn verify_permit(
        response: &Self::PermitResponse,
        edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
        election: &ElectionId,
        commitment: &Self::Commitment,
    ) -> Result<(), ClientCheckError> {
        wide::verify_permit(response, edevlet_key, election, commitment)
    }

    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    fn verify_voting_tree(
        tree: &Self::VotingTree,
        admin_key: &zkv_pq_crypto::mldsa::PublicKey,
        election: &ElectionId,
        depth: u8,
        edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
    ) -> Result<Vec<Self::Digest>, ClientCheckError> {
        wide::verify_voting_tree(tree, admin_key, election, depth, edevlet_key)?;
        Ok(tree.leaves.iter().map(|l| *l.commitment.digest()).collect())
    }

    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    fn verify_receipt(
        response: &Self::BallotResponse,
        server_key: &zkv_pq_crypto::mldsa::PublicKey,
        election: &ElectionId,
        nullifier: &Self::Nullifier,
        vote: Vote,
    ) -> Result<(), ClientCheckError> {
        wide::verify_receipt(response, server_key, election, nullifier, vote)
    }

    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    fn verify_result<'a>(
        response: &'a Self::ResultResponse,
        admin_key: &zkv_pq_crypto::mldsa::PublicKey,
        manifest: &zkv_core::manifest::Manifest,
    ) -> Result<&'a Self::ElectionResult, ClientCheckError> {
        wide::verify_result(response, admin_key, manifest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each marker is exactly its signed profile, and pads as the gateway expects.
    #[test]
    fn each_profile_is_its_manifests_and_pads_its_requests() {
        let bb4 = ProofProfile::BabyBear4 { group_size: 2 };
        assert!(Narrow::is_profile_of(bb4) && !Narrow::is_profile_of(ProofProfile::BabyBear8));
        assert!(Wide::is_profile_of(ProofProfile::BabyBear8) && !Wide::is_profile_of(bb4));
        assert_eq!(Narrow::REQUEST_BUCKETS, 1);
        assert_eq!(Wide::REQUEST_BUCKETS, 2);
    }

    /// The values are the profile's own derivations of the same s.
    #[test]
    fn the_values_are_the_profiles_own() {
        let s = Secret::from_bytes([7; 32]);
        let e = ElectionId::from_bytes(&[3; 28]).unwrap();
        assert_eq!(Narrow::commitment(&s, &e), s.commitment(&e));
        assert_eq!(Wide::commitment(&s, &e), s.commitment_wide(&e));
        assert_eq!(Narrow::nullifier_hex(&Narrow::nullifier(&s, &e)).len(), 64);
        assert_eq!(Wide::nullifier_hex(&Wide::nullifier(&s, &e)).len(), 120);
        assert_eq!(
            Wide::eligibility_leaf(&s, &e),
            *s.registration_key_wide().eligibility_leaf(&e).digest()
        );
        // A request carries the profile's value: its JSON is the profile's body.
        let proof = ProofBytes(vec![1]);
        let narrow = Narrow::ballot_request(e, Narrow::nullifier(&s, &e), Vote(1), proof.clone());
        let wide = Wide::ballot_request(e, Wide::nullifier(&s, &e), Vote(1), proof);
        assert_eq!(narrow.version(), API_VERSION);
        let json = serde_json::to_string(&wide).unwrap();
        assert!(serde_json::from_str::<voting::BallotRequest>(&json).is_err());
        assert!(serde_json::from_str::<wide::BallotRequest>(&json).is_ok());
    }
}
