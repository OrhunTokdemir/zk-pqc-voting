// SPDX-License-Identifier: MIT OR Apache-2.0

//! Voting server (phase 5; docs/decisions.md, "Faz 5").
//!
//! - **Voter endpoints** go through the relay (phase 6) and carry no identity. A voter asks for the
//!   state of a commitment or a ballot with C_e or N_e in a `POST` body, never in a URL (access logs,
//!   proxies and browser history would keep it).
//! - **Administration endpoints** (publishing a manifest, handing in the signed voting root) are
//!   authorized by the administration's ML-DSA signature on the content itself; there is no session.
//! - Every request type refuses unknown fields; digests are lowercase hex only.
//! - The `verify_*` / `check_*` functions are the device-side (and admin-tool) checks of what the
//!   server returns: a receipt, and a voting tree whose every leaf carries e-Devlet's permit.

use serde::{Deserialize, Serialize};
use zkv_core::manifest::SignedManifest;
use zkv_core::statement::{ElectionResult, Permit, PreparationEnd, Receipt, Signed, VotingRoot};
use zkv_core::{Commitment, ElectionId, Nullifier, Vote};

#[cfg(any(feature = "aws-lc", feature = "libcrux"))]
use crate::ClientCheckError;
use crate::ProofBytes;
use crate::publication::Kind;

/// Where an election is, by the manifest's schedule and the administration's gates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElectionPhase {
    /// Published; registration open until the cutoff.
    Registration,
    /// Permits and commitments; then the voting tree is frozen and waits for the admin signature.
    Preparation,
    /// Voting tree frozen and signed; ballots accepted.
    Voting,
    /// Closed; group proofs and aggregation running.
    Counting,
    /// Result signed and published.
    Final,
}

impl ElectionPhase {
    /// The name stored in the database (`elections.phase`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Registration => "registration",
            Self::Preparation => "preparation",
            Self::Voting => "voting",
            Self::Counting => "counting",
            Self::Final => "final",
        }
    }

    /// The phase with this database name.
    pub fn from_name(name: &str) -> Option<Self> {
        [
            Self::Registration,
            Self::Preparation,
            Self::Voting,
            Self::Counting,
            Self::Final,
        ]
        .into_iter()
        .find(|p| p.as_str() == name)
    }
}

/// `GET /v1/elections/{election_id}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElectionInfo {
    pub v: u16,
    pub manifest: SignedManifest,
    pub phase: ElectionPhase,
    /// The administration's order to end the preparation early, if it gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preparation_end: Option<Signed<PreparationEnd>>,
}

/// Most elections one `GET /v1/elections` answer lists.
pub const MAX_LISTED_ELECTIONS: usize = 100;

/// `GET /v1/elections`: the elections whose voting ends last come first, at most
/// [`MAX_LISTED_ELECTIONS`]. The same answer for everyone. A device shows an election only after it
/// checked the administration's signature on its manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElectionList {
    pub v: u16,
    pub elections: Vec<ListedElection>,
}

/// One election of an [`ElectionList`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListedElection {
    pub manifest: SignedManifest,
    pub phase: ElectionPhase,
    /// The administration's order to end the preparation early, if it gave one. Devices check it with
    /// [`verify_preparation_end`] and show its time instead of the announced one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preparation_end: Option<Signed<PreparationEnd>>,
}

/// `POST /v1/elections/{election_id}/preparation-end`, on e-Devlet's identified listener and on the
/// voting server: the administration ends the preparation before the announced time (docs/decisions.md,
/// "Faz 10"). Each service checks the signature and the time itself; the administration's tool sends it
/// to e-Devlet first, so that no permit is given that the voting server would no longer take.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparationEndRequest {
    pub v: u16,
    pub end: Signed<PreparationEnd>,
}

/// `POST /v1/commitments` (relay): C_e (inside e-Devlet's permit) with the eligibility proof.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommitmentRequest {
    pub v: u16,
    pub permit: Signed<Permit>,
    pub proof: ProofBytes,
}

/// `POST /v1/commitments/status` (relay).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommitmentStatusRequest {
    pub v: u16,
    pub election_id: ElectionId,
    pub commitment: Commitment,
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

impl CommitmentRejection {
    pub const ALL: [Self; 5] = [
        Self::BadPermit,
        Self::InvalidProof,
        Self::WrongRoot,
        Self::Duplicate,
        Self::Malformed,
    ];

    /// The name stored in the database (`commitments.reject_reason`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BadPermit => "bad_permit",
            Self::InvalidProof => "invalid_proof",
            Self::WrongRoot => "wrong_root",
            Self::Duplicate => "duplicate",
            Self::Malformed => "malformed",
        }
    }

    /// The reason with this database name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == name)
    }
}

impl CommitmentState {
    /// The state of a database row (`commitments.state`, `commitments.reject_reason`).
    pub fn from_row(state: &str, reason: Option<&str>) -> Option<Self> {
        match (state, reason) {
            ("pending", None) => Some(Self::Pending),
            ("accepted", None) => Some(Self::Accepted),
            ("rejected", Some(r)) => CommitmentRejection::from_name(r).map(Self::Rejected),
            _ => None,
        }
    }
}

/// Answer to a commitment and to its status query.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommitmentResponse {
    pub v: u16,
    pub commitment: Commitment,
    pub state: CommitmentState,
}

/// One leaf of the voting tree with e-Devlet's permit for it, so that anyone can check that every
/// leaf is a commitment e-Devlet approved (docs/decisions.md, "Faz 5", "Oylama ağacı yayını").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VotingLeaf {
    pub commitment: Commitment,
    pub permit: Signed<Permit>,
}

/// `GET /v1/elections/{election_id}/voting-tree/draft`: the tree frozen at the end of preparation,
/// before the administration signs its root. The administration's tool rebuilds the root from the
/// leaves and checks every permit ([`check_voting_tree`]) before signing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VotingTreeDraft {
    pub v: u16,
    pub root: VotingRoot,
    /// Sorted by commitment, without padding.
    pub leaves: Vec<VotingLeaf>,
}

/// `POST /v1/elections/{election_id}/voting-root`: the administration's signature on the draft root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VotingRootRequest {
    pub v: u16,
    pub root: Signed<VotingRoot>,
}

/// `GET /v1/elections/{election_id}/voting-tree`: the signed tree, once the administration signed it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VotingTree {
    pub v: u16,
    pub root: Signed<VotingRoot>,
    /// Sorted by commitment, without padding.
    pub leaves: Vec<VotingLeaf>,
}

/// `GET /v1/elections/{election_id}/result/draft`: the result the aggregator proved, before the
/// administration signs it. The administration's tool checks it against the aggregator's result folder
/// (verifier-cli: every proof, the receipt commitment) before signing (docs/decisions.md, "Faz 8").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultDraft {
    pub v: u16,
    pub result: ElectionResult,
}

/// `POST /v1/elections/{election_id}/result`: the administration's signature on exactly the draft. The
/// result is then written to Ethereum (`chain_write` job) and published on Arweave.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultRequest {
    pub v: u16,
    pub result: Signed<ElectionResult>,
}

/// `GET /v1/elections/{election_id}/result`: the result the administration signed. A device checks the
/// signature with the administration's key ([`verify_result`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultResponse {
    pub v: u16,
    pub result: Signed<ElectionResult>,
}

/// `GET /v1/elections/{election_id}/publication`: what of the election is published outside the voting
/// server, and where. Only counts for the ballot proofs: their items are named by N_e, and an answer
/// that listed them would put every N_e in caches and logs on the way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Publication {
    pub v: u16,
    /// The result packet is on Ethereum (the manifest names the contracts and the writing account).
    pub on_ethereum: bool,
    /// Every item except the ballot proofs and the layer proofs, in the order of [`Kind::ALL`].
    pub items: Vec<PublishedItem>,
    pub ballot_proofs: PublishedCount,
    /// The proofs below the final one; none in an election of one group.
    pub layer_proofs: PublishedCount,
}

/// One logical item of a [`Publication`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublishedItem {
    pub kind: Kind,
    /// SHA-256 of the item's canonical bytes, lowercase hex.
    pub sha256: String,
    /// The Arweave data item id of its index (base64url, 43 characters); absent until it is uploaded.
    pub arweave_id: Option<String>,
}

/// How many of the ballot proofs, or of the layer proofs, are on Arweave.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublishedCount {
    pub total: u32,
    pub uploaded: u32,
}

/// `POST /v1/ballots` (relay).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BallotRequest {
    pub v: u16,
    pub election_id: ElectionId,
    pub nullifier: Nullifier,
    pub vote: Vote,
    pub proof: ProofBytes,
}

/// `POST /v1/ballots/status` (relay).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BallotStatusRequest {
    pub v: u16,
    pub election_id: ElectionId,
    pub nullifier: Nullifier,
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

    /// The state of a database row (`ballots.state`, `ballots.reject_reason`).
    pub fn from_row(state: &str, reason: Option<&str>) -> Option<Self> {
        match (state, reason) {
            ("pending", None) => Some(Self::Pending),
            ("verified", None) => Some(Self::Verified),
            ("stored", None) => Some(Self::Stored),
            ("grouped", None) => Some(Self::Grouped),
            ("final", None) => Some(Self::Final),
            ("rejected", Some(r)) => BallotRejection::from_name(r).map(Self::Rejected),
            _ => None,
        }
    }

    /// Whether the ballot counts (verified or any later state).
    pub fn is_counted(self) -> bool {
        matches!(
            self,
            Self::Verified | Self::Stored | Self::Grouped | Self::Final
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

impl BallotRejection {
    pub const ALL: [Self; 7] = [
        Self::InvalidProof,
        Self::WrongRoot,
        Self::WrongElection,
        Self::InvalidVote,
        Self::Duplicate,
        Self::ElectionClosed,
        Self::Malformed,
    ];

    /// The reason with this database name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == name)
    }

    /// The name stored in the database (`ballots.reject_reason`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidProof => "invalid_proof",
            Self::WrongRoot => "wrong_root",
            Self::WrongElection => "wrong_election",
            Self::InvalidVote => "invalid_vote",
            Self::Duplicate => "duplicate",
            Self::ElectionClosed => "election_closed",
            Self::Malformed => "malformed",
        }
    }
}

/// Answer to a ballot and to its status query. The receipt is present once the ballot counts, signed
/// by the voting server (S2.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BallotResponse {
    pub v: u16,
    pub state: BallotState,
    pub receipt: Option<Signed<Receipt>>,
}

/// `POST /v1/survey` (relay), once the result is final: a counted ballot's owner says whether it was counted
/// as cast. After the result every N_e is public, so the answer carries a survey proof
/// (`zkv_circuits::stark::prove_survey`): the ballot circuit proven again with the answer bound into it, which
/// only the one who knows the s behind the N_e can make (docs/decisions.md, "Ankette başkasının adına
/// yanıt"). The server verifies the proof and keeps only (election, N_e, answer): no proof, IP or time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurveyRequest {
    pub v: u16,
    pub election_id: ElectionId,
    pub nullifier: Nullifier,
    pub answer: SurveyAnswer,
    pub proof: ProofBytes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurveyAnswer {
    /// "My ballot is counted as I cast it."
    Confirm,
    /// "It is not."
    Dispute,
}

impl SurveyAnswer {
    /// The name stored in the database (`poll_responses.answer`), the same as in JSON.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Confirm => "confirm",
            Self::Dispute => "dispute",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "confirm" => Some(Self::Confirm),
            "dispute" => Some(Self::Dispute),
            _ => None,
        }
    }
}

/// Answer to `POST /v1/survey`: the answer that stands for this N_e. The first valid answer is final, so
/// `first` is false when an earlier one stood (and `answer` is that one). Only the N_e's owner, whose proof
/// was just verified, learns it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurveyResponse {
    pub v: u16,
    pub answer: SurveyAnswer,
    pub first: bool,
}

/// `GET /v1/elections/{election_id}/survey`, once the result is final: how many owners of counted ballots
/// answered each way. Only totals are ever published. They rest on the voting server's word: the survey is
/// not part of the result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurveyTotals {
    pub v: u16,
    pub confirm: u32,
    pub dispute: u32,
}

/// Device-side check of a ballot answer that should carry a receipt: the voting server signed exactly
/// this election, N_e and vote, and the receipt leaf (what the aggregate proof commits to) matches them.
#[cfg(any(feature = "aws-lc", feature = "libcrux"))]
pub fn verify_receipt(
    response: &BallotResponse,
    server_key: &zkv_pq_crypto::mldsa::PublicKey,
    election_id: &ElectionId,
    nullifier: &Nullifier,
    vote: Vote,
) -> Result<(), ClientCheckError> {
    let signed = response.receipt.as_ref().ok_or(ClientCheckError::Missing)?;
    let receipt = signed
        .verify(server_key)
        .map_err(|_| ClientCheckError::BadSignature)?;
    if &receipt.election_id != election_id
        || &receipt.nullifier != nullifier
        || receipt.vote != vote
        || !receipt.is_consistent()
    {
        return Err(ClientCheckError::WrongValue);
    }
    Ok(())
}

/// Device-side check of a signed result: the administration signed it, it is for `manifest`'s election,
/// it has one count per choice of the ballot, and the counts add up to the valid ballots, which are no
/// more than the commitments, which are no more than the eligible voters.
#[cfg(any(feature = "aws-lc", feature = "libcrux"))]
pub fn verify_result<'a>(
    response: &'a ResultResponse,
    admin_key: &zkv_pq_crypto::mldsa::PublicKey,
    manifest: &zkv_core::manifest::Manifest,
) -> Result<&'a ElectionResult, ClientCheckError> {
    let result = response
        .result
        .verify(admin_key)
        .map_err(|_| ClientCheckError::BadSignature)?;
    let sum: u64 = result.tally.iter().map(|&n| u64::from(n)).sum();
    if result.election_id != manifest.election_id
        || result.tally.len() != manifest.choice_count() as usize
        || sum != u64::from(result.valid_ballots)
        || result.valid_ballots > result.commitments
        || result.commitments > result.eligible
    {
        return Err(ClientCheckError::WrongValue);
    }
    Ok(result)
}

/// Checks the administration's order to end `manifest`'s preparation early and returns its time: signed
/// with the administration's key, for this election, strictly inside the announced preparation. The
/// services run it on what arrives, devices on what the voting server lists.
#[cfg(any(feature = "aws-lc", feature = "libcrux"))]
pub fn verify_preparation_end(
    end: &Signed<PreparationEnd>,
    admin_key: &zkv_pq_crypto::mldsa::PublicKey,
    manifest: &zkv_core::manifest::Manifest,
) -> Result<u64, ClientCheckError> {
    let order = end
        .verify(admin_key)
        .map_err(|_| ClientCheckError::BadSignature)?;
    if !order.check(manifest) {
        return Err(ClientCheckError::WrongValue);
    }
    Ok(order.ends_at)
}

/// Checks a voting tree against its (unsigned) root: the root is for `election_id` at the manifest's
/// `depth`, the leaves are sorted without duplicates and as many as the root says, every leaf carries
/// e-Devlet's valid permit for exactly that C_e and election, and rebuilding the tree gives the root.
/// The administration's tool runs this on the draft before signing; devices and verifiers run it
/// through [`verify_voting_tree`].
#[cfg(any(feature = "aws-lc", feature = "libcrux"))]
pub fn check_voting_tree(
    root: &VotingRoot,
    leaves: &[VotingLeaf],
    election_id: &ElectionId,
    depth: u8,
    edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
) -> Result<(), ClientCheckError> {
    if &root.election_id != election_id || root.tree_depth != depth {
        return Err(ClientCheckError::WrongValue);
    }
    if usize::try_from(root.leaf_count).ok() != Some(leaves.len()) {
        return Err(ClientCheckError::WrongTree);
    }
    if leaves
        .windows(2)
        .any(|w| w[0].commitment.digest() >= w[1].commitment.digest())
    {
        return Err(ClientCheckError::WrongTree);
    }
    for leaf in leaves {
        let permit = leaf
            .permit
            .verify(edevlet_key)
            .map_err(|_| ClientCheckError::BadSignature)?;
        if &permit.election_id != election_id || permit.commitment != leaf.commitment {
            return Err(ClientCheckError::WrongValue);
        }
    }
    let digests = leaves.iter().map(|l| *l.commitment.digest()).collect();
    let tree = zkv_core::merkle::MerkleTree::build_sorted(digests, usize::from(depth))
        .map_err(|_| ClientCheckError::WrongTree)?;
    if tree.root() != root.root {
        return Err(ClientCheckError::WrongTree);
    }
    Ok(())
}

/// [`check_voting_tree`] on a published tree, after checking the administration's signature on its
/// root.
#[cfg(any(feature = "aws-lc", feature = "libcrux"))]
pub fn verify_voting_tree(
    tree: &VotingTree,
    admin_key: &zkv_pq_crypto::mldsa::PublicKey,
    election_id: &ElectionId,
    depth: u8,
    edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
) -> Result<(), ClientCheckError> {
    let root = tree
        .root
        .verify(admin_key)
        .map_err(|_| ClientCheckError::BadSignature)?;
    check_voting_tree(root, &tree.leaves, election_id, depth, edevlet_key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::API_VERSION;
    use zkv_core::Secret;
    #[cfg(feature = "aws-lc")]
    use zkv_pq_crypto::mldsa::{Seed, SigningKey};

    #[cfg(feature = "aws-lc")]
    fn key(b: u8) -> SigningKey {
        SigningKey::from_seed(&Seed::from_bytes([b; 32])).unwrap()
    }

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
        assert!(BallotState::Stored.is_counted());
        assert!(!BallotState::Pending.is_counted());
    }

    #[test]
    fn database_names_match_serde_names() {
        // The CHECK lists of the migrations use these names; serde writes the same ones.
        for r in BallotRejection::ALL {
            assert_eq!(serde_json::to_value(r).unwrap(), r.as_str());
            assert_eq!(BallotRejection::from_name(r.as_str()), Some(r));
            assert_eq!(
                BallotState::from_row("rejected", Some(r.as_str())),
                Some(BallotState::Rejected(r))
            );
        }
        for r in CommitmentRejection::ALL {
            assert_eq!(serde_json::to_value(r).unwrap(), r.as_str());
            assert_eq!(CommitmentRejection::from_name(r.as_str()), Some(r));
            assert_eq!(
                CommitmentState::from_row("rejected", Some(r.as_str())),
                Some(CommitmentState::Rejected(r))
            );
        }
        // Row states: a reason exactly when rejected, as the CHECK of the migration says.
        assert_eq!(
            BallotState::from_row("stored", None),
            Some(BallotState::Stored)
        );
        assert_eq!(BallotState::from_row("verified", Some("duplicate")), None);
        assert_eq!(BallotState::from_row("rejected", None), None);
        assert_eq!(
            CommitmentState::from_row("accepted", None),
            Some(CommitmentState::Accepted)
        );
        assert_eq!(CommitmentState::from_row("verified", None), None);
        for name in ["registration", "preparation", "voting", "counting", "final"] {
            let phase = ElectionPhase::from_name(name).unwrap();
            assert_eq!(phase.as_str(), name);
            assert_eq!(serde_json::to_value(phase).unwrap(), name);
        }
        assert_eq!(ElectionPhase::from_name("Voting"), None);
    }

    #[test]
    fn unknown_fields_are_refused() {
        let e = ElectionId::random().unwrap();
        let n = Secret::from_bytes([3; 32]).nullifier(&e);
        let req = BallotStatusRequest {
            v: API_VERSION,
            election_id: e,
            nullifier: n,
        };
        let mut json = serde_json::to_value(&req).unwrap();
        assert!(serde_json::from_value::<BallotStatusRequest>(json.clone()).is_ok());
        json["seq"] = 1.into();
        assert!(serde_json::from_value::<BallotStatusRequest>(json).is_err());
    }

    #[cfg(feature = "aws-lc")]
    #[test]
    fn ballot_round_trip_and_receipt_check() {
        let server = key(5);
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

        let answer = |key: &SigningKey, receipt: Receipt| BallotResponse {
            v: API_VERSION,
            state: BallotState::Verified,
            receipt: Some(Signed::sign(receipt, key).unwrap()),
        };
        let resp = answer(&server, Receipt::new(e, n, Vote(1)));
        let back: BallotResponse =
            serde_json::from_str(&serde_json::to_string(&resp).unwrap()).unwrap();
        assert_eq!(back, resp);
        let public = server.public_key();
        assert_eq!(verify_receipt(&back, public, &e, &n, Vote(1)), Ok(()));

        // Another vote, another N_e, another key, no receipt, an inconsistent leaf.
        assert_eq!(
            verify_receipt(&back, public, &e, &n, Vote(0)),
            Err(ClientCheckError::WrongValue)
        );
        let other_n = Secret::from_bytes([4; 32]).nullifier(&e);
        assert_eq!(
            verify_receipt(&back, public, &e, &other_n, Vote(1)),
            Err(ClientCheckError::WrongValue)
        );
        let forged = answer(&key(6), Receipt::new(e, n, Vote(1)));
        assert_eq!(
            verify_receipt(&forged, public, &e, &n, Vote(1)),
            Err(ClientCheckError::BadSignature)
        );
        let pending = BallotResponse {
            v: API_VERSION,
            state: BallotState::Pending,
            receipt: None,
        };
        assert_eq!(
            verify_receipt(&pending, public, &e, &n, Vote(1)),
            Err(ClientCheckError::Missing)
        );
        let mut leaf_off = Receipt::new(e, n, Vote(1));
        leaf_off.vote = Vote(0);
        let inconsistent = answer(&server, leaf_off);
        assert_eq!(
            verify_receipt(&inconsistent, public, &e, &n, Vote(0)),
            Err(ClientCheckError::WrongValue)
        );
    }

    /// A tree of `count` permitted commitments at depth 3, and its root.
    #[cfg(feature = "aws-lc")]
    fn tree(edevlet: &SigningKey, e: ElectionId, count: u8) -> (VotingRoot, Vec<VotingLeaf>) {
        let mut leaves: Vec<VotingLeaf> = (0..count)
            .map(|i| {
                let c = Secret::from_bytes([i + 10; 32]).commitment(&e);
                VotingLeaf {
                    commitment: c,
                    permit: Signed::sign(
                        Permit {
                            election_id: e,
                            commitment: c,
                        },
                        edevlet,
                    )
                    .unwrap(),
                }
            })
            .collect();
        leaves.sort_by(|a, b| a.commitment.digest().cmp(b.commitment.digest()));
        let digests = leaves.iter().map(|l| *l.commitment.digest()).collect();
        let root = VotingRoot {
            election_id: e,
            root: zkv_core::merkle::MerkleTree::build_sorted(digests, 3)
                .unwrap()
                .root(),
            leaf_count: u32::from(count),
            tree_depth: 3,
        };
        (root, leaves)
    }

    #[cfg(feature = "aws-lc")]
    #[test]
    fn voting_tree_check() {
        let edevlet = key(1);
        let admin = key(2);
        let ek = edevlet.public_key();
        let e = ElectionId::random().unwrap();
        let (root, leaves) = tree(&edevlet, e, 5);
        assert_eq!(check_voting_tree(&root, &leaves, &e, 3, ek), Ok(()));

        // Signed by the administration: the published form checks too, and only with its key.
        let published = VotingTree {
            v: API_VERSION,
            root: Signed::sign(root.clone(), &admin).unwrap(),
            leaves: leaves.clone(),
        };
        assert_eq!(
            verify_voting_tree(&published, admin.public_key(), &e, 3, ek),
            Ok(())
        );
        assert_eq!(
            verify_voting_tree(&published, ek, &e, 3, ek),
            Err(ClientCheckError::BadSignature)
        );

        // Wrong election or depth.
        let other = ElectionId::random().unwrap();
        assert_eq!(
            check_voting_tree(&root, &leaves, &other, 3, ek),
            Err(ClientCheckError::WrongValue)
        );
        assert_eq!(
            check_voting_tree(&root, &leaves, &e, 4, ek),
            Err(ClientCheckError::WrongValue)
        );
        // A leaf left out, two leaves swapped, a leaf repeated.
        assert_eq!(
            check_voting_tree(&root, &leaves[1..], &e, 3, ek),
            Err(ClientCheckError::WrongTree)
        );
        let mut swapped = leaves.clone();
        swapped.swap(0, 1);
        assert_eq!(
            check_voting_tree(&root, &swapped, &e, 3, ek),
            Err(ClientCheckError::WrongTree)
        );
        let mut repeated = leaves.clone();
        repeated[1] = repeated[0].clone();
        assert_eq!(
            check_voting_tree(&root, &repeated, &e, 3, ek),
            Err(ClientCheckError::WrongTree)
        );
        // A stuffed leaf: the server's own commitment with a permit e-Devlet never gave.
        let mut stuffed = leaves.clone();
        stuffed[4].permit = Signed::sign(stuffed[4].permit.statement.clone(), &key(9)).unwrap();
        assert_eq!(
            check_voting_tree(&root, &stuffed, &e, 3, ek),
            Err(ClientCheckError::BadSignature)
        );
        // A genuine permit, but for another commitment than the leaf.
        let mut mismatched = leaves.clone();
        mismatched[2].permit = leaves[3].permit.clone();
        assert_eq!(
            check_voting_tree(&root, &mismatched, &e, 3, ek),
            Err(ClientCheckError::WrongValue)
        );
        // The root does not match the leaves.
        let (other_root, _) = tree(&edevlet, e, 6);
        let mut wrong_root = other_root;
        wrong_root.leaf_count = 5;
        assert_eq!(
            check_voting_tree(&wrong_root, &leaves, &e, 3, ek),
            Err(ClientCheckError::WrongTree)
        );
    }
}
