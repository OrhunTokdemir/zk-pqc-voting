// SPDX-License-Identifier: MIT OR Apache-2.0

//! Voting server (phase 5). Every write goes through the relay and carries no identity; a voter
//! asks for the state of a ballot with N_e only.

use serde::{Deserialize, Serialize};
use zkv_core::manifest::SignedManifest;
use zkv_core::statement::{Permit, Receipt, Signed, VotingRoot};
use zkv_core::{Commitment, ElectionId, Nullifier, Vote};

use crate::ProofBytes;

/// Where an election is, by the manifest's schedule and the administration's gates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElectionPhase {
    /// Published; registration open until the cutoff.
    Registration,
    /// Permits and commitments.
    Preparation,
    /// Voting tree frozen and signed; ballots accepted.
    Voting,
    /// Closed; group proofs and aggregation running.
    Counting,
    /// Result signed and published.
    Final,
}

/// `GET /v1/elections/{election_id}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElectionInfo {
    pub v: u16,
    pub manifest: SignedManifest,
    pub phase: ElectionPhase,
}

/// `POST /v1/commitments` (relay): C_e with e-Devlet's permit and the eligibility proof.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitmentRequest {
    pub v: u16,
    pub permit: Signed<Permit>,
    pub proof: ProofBytes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state", content = "reason")]
pub enum CommitmentState {
    Pending,
    Accepted,
    Rejected(CommitmentRejection),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommitmentRejection {
    BadPermit,
    InvalidProof,
    WrongRoot,
    Duplicate,
    Malformed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitmentResponse {
    pub v: u16,
    pub commitment: Commitment,
    pub state: CommitmentState,
}

/// `GET /v1/elections/{election_id}/voting-tree`: frozen at the end of preparation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VotingTree {
    pub v: u16,
    pub root: Signed<VotingRoot>,
    /// Sorted, without padding.
    pub leaves: Vec<Commitment>,
}

/// `POST /v1/ballots` (relay).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BallotRequest {
    pub v: u16,
    pub election_id: ElectionId,
    pub nullifier: Nullifier,
    pub vote: Vote,
    pub proof: ProofBytes,
}

/// `pending → verified → stored → grouped → final`, or `pending → rejected` (task.md §3.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state", content = "reason")]
pub enum BallotState {
    Pending,
    Verified,
    Stored,
    Grouped,
    Final,
    Rejected(BallotRejection),
}

impl BallotState {
    /// Whether `next` may follow `self`.
    pub fn can_become(self, next: Self) -> bool {
        use BallotState::*;
        matches!(
            (self, next),
            (Pending, Verified)
                | (Pending, Rejected(_))
                | (Verified, Stored)
                | (Stored, Grouped)
                | (Grouped, Final)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BallotRejection {
    InvalidProof,
    WrongRoot,
    WrongElection,
    InvalidVote,
    /// Another valid ballot with the same N_e came first; the first valid ballot counts (S2.2).
    Duplicate,
    ElectionClosed,
    Malformed,
}

/// Answer to a ballot, and to `GET /v1/elections/{election_id}/ballots/{nullifier}`. The receipt
/// is present once the ballot is verified, signed by the voting server (S2.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BallotResponse {
    pub v: u16,
    pub state: BallotState,
    pub receipt: Option<Signed<Receipt>>,
}

/// `POST /v1/survey` (relay): only (election id, N_e, answer); no IP or time is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurveyRequest {
    pub v: u16,
    pub election_id: ElectionId,
    pub nullifier: Nullifier,
    pub answer: SurveyAnswer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurveyAnswer {
    Confirm,
    Dispute,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::API_VERSION;
    use zkv_core::Secret;
    use zkv_pq_crypto::mldsa::{Seed, SigningKey};

    #[test]
    fn states_serialize_and_move_forward_only() {
        assert_eq!(
            serde_json::to_string(&BallotState::Pending).unwrap(),
            r#"{"state":"pending"}"#
        );
        assert_eq!(
            serde_json::to_string(&BallotState::Rejected(BallotRejection::Duplicate)).unwrap(),
            r#"{"state":"rejected","reason":"duplicate"}"#
        );
        assert!(BallotState::Pending.can_become(BallotState::Verified));
        assert!(
            BallotState::Pending.can_become(BallotState::Rejected(BallotRejection::InvalidProof))
        );
        assert!(!BallotState::Verified.can_become(BallotState::Pending));
        assert!(!BallotState::Final.can_become(BallotState::Rejected(BallotRejection::Duplicate)));
        assert!(!BallotState::Verified.can_become(BallotState::Final));
    }

    #[test]
    fn ballot_round_trip() {
        let server = SigningKey::from_seed(&Seed::from_bytes([5; 32])).unwrap();
        let e = ElectionId::random().unwrap();
        let n = Secret::from_bytes([3; 32]).nullifier(&e);
        let req = BallotRequest {
            v: API_VERSION,
            election_id: e,
            nullifier: n,
            vote: Vote(1),
            proof: ProofBytes(vec![0; 10]),
        };
        let json = serde_json::to_string(&req).unwrap();
        assert!(json.contains(&format!("\"nullifier\":\"{}\"", n.to_hex())));
        assert_eq!(serde_json::from_str::<BallotRequest>(&json).unwrap(), req);

        let resp = BallotResponse {
            v: API_VERSION,
            state: BallotState::Verified,
            receipt: Some(Signed::sign(Receipt::new(e, n, Vote(1)), &server).unwrap()),
        };
        let back: BallotResponse =
            serde_json::from_str(&serde_json::to_string(&resp).unwrap()).unwrap();
        assert_eq!(back, resp);
        let receipt = back.receipt.unwrap();
        assert!(receipt.verify(server.public_key()).unwrap().is_consistent());
        let other = SigningKey::from_seed(&Seed::from_bytes([6; 32])).unwrap();
        assert!(receipt.verify(other.public_key()).is_err());
    }
}
