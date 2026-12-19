// SPDX-License-Identifier: MIT OR Apache-2.0

//! Bodies of the **BabyBear⁸ profile** (docs/decisions.md, "Faz 11b"): the same endpoints and the same fields
//! as [`crate::edevlet`] and [`crate::voting`], with the wide values (60-byte digests) and the BabyBear⁸
//! statements (`zkv_core::statement::wide`) where the narrow bodies have the narrow ones. Proofs stay opaque
//! bytes.
//!
//! An endpoint that takes either profile's body parses it as [`Profiled`]: the narrow body first, then the
//! wide one. A digest's hex length tells them apart (64 or 120 characters), so a body is never read as the
//! other profile's; the server then checks that the variant is the election's profile. The `verify_*` and
//! `check_*` functions are the device-side (and admin-tool) checks, exactly those of the narrow modules.

use serde::{Deserialize, Serialize};
use zkv_core::derive::wide::{Commitment, EligibilityLeaf, Nullifier};
use zkv_core::statement::Signed;
use zkv_core::statement::wide::{ElectionResult, EligibilityRoot, Permit, Receipt, VotingRoot};
use zkv_core::{ElectionId, Vote};

#[cfg(any(feature = "aws-lc", feature = "libcrux"))]
use crate::ClientCheckError;
use crate::ProofBytes;
use crate::voting::{BallotState, CommitmentState, SurveyAnswer};

/// A body of either profile: the narrow one if it parses, else the wide one. Only for JSON bodies (serde's
/// untagged enums need a self-describing format).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Profiled<N, W> {
    /// The BabyBear⁴ profile's body.
    Narrow(N),
    /// The BabyBear⁸ profile's body.
    Wide(W),
}

impl<N, W> Profiled<N, W> {
    /// Whether this is the BabyBear⁸ profile's body.
    pub fn is_wide(&self) -> bool {
        matches!(self, Self::Wide(_))
    }
}

// --- e-Devlet (anonymous listener) -------------------------------------------------------------------------

/// `GET /v1/elections/{election_id}/eligibility` of a BabyBear⁸ election: the tree over the wide leaves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EligibilityTree {
    pub v: u16,
    pub root: Signed<EligibilityRoot>,
    /// Sorted, without padding.
    pub leaves: Vec<EligibilityLeaf>,
}

/// `POST /v1/permits` (relay) for a BabyBear⁸ election: the BabyBear⁸ eligibility proof for the wide C_e.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PermitRequest {
    pub v: u16,
    pub election_id: ElectionId,
    pub commitment: Commitment,
    pub proof: ProofBytes,
}

/// The same C_e always gets the same permit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PermitResponse {
    pub v: u16,
    pub permit: Signed<Permit>,
}

// --- Voting server -------------------------------------------------------------------------------------------

/// `POST /v1/commitments` (relay): the wide C_e (inside e-Devlet's permit) with the eligibility proof.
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

/// Answer to a commitment and to its status query.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommitmentResponse {
    pub v: u16,
    pub commitment: Commitment,
    pub state: CommitmentState,
}

/// One leaf of the voting tree with e-Devlet's permit for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VotingLeaf {
    pub commitment: Commitment,
    pub permit: Signed<Permit>,
}

/// `GET /v1/elections/{election_id}/voting-tree/draft`: the frozen tree before the administration signs.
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

/// `GET /v1/elections/{election_id}/voting-tree`: the signed tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VotingTree {
    pub v: u16,
    pub root: Signed<VotingRoot>,
    /// Sorted by commitment, without padding.
    pub leaves: Vec<VotingLeaf>,
}

/// `GET /v1/elections/{election_id}/result/draft`: the result of the count (every ballot proof verified),
/// before the administration signs it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultDraft {
    pub v: u16,
    pub result: ElectionResult,
}

/// `POST /v1/elections/{election_id}/result`: the administration's signature on exactly the draft.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultRequest {
    pub v: u16,
    pub result: Signed<ElectionResult>,
}

/// `GET /v1/elections/{election_id}/result`: the result the administration signed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultResponse {
    pub v: u16,
    pub result: Signed<ElectionResult>,
}

/// `POST /v1/ballots` (relay): the wide N_e, the vote and the BabyBear⁸ ballot proof.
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

/// Answer to a ballot and to its status query; the receipt once the ballot counts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BallotResponse {
    pub v: u16,
    pub state: BallotState,
    pub receipt: Option<Signed<Receipt>>,
}

/// `POST /v1/survey` (relay): a counted ballot's owner answers, with a BabyBear⁸ survey proof.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurveyRequest {
    pub v: u16,
    pub election_id: ElectionId,
    pub nullifier: Nullifier,
    pub answer: SurveyAnswer,
    pub proof: ProofBytes,
}

// --- Publication (Arweave) ------------------------------------------------------------------------------

/// One counted ballot of a BabyBear⁸ election, as published (`ballot-proof`): what anyone needs to verify
/// the BabyBear⁸ proof against the voting root. No receipt, no sequence number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BallotProofItem {
    pub v: u16,
    pub election_id: ElectionId,
    pub nullifier: Nullifier,
    pub vote: Vote,
    pub proof: ProofBytes,
}

impl BallotProofItem {
    /// Canonical bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        zkv_core::codec::to_canonical_bytes(self).unwrap_or_default()
    }

    /// Decodes canonical bytes of the current version.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, crate::publication::PublicationError> {
        use crate::publication::PublicationError;
        let item: Self =
            zkv_core::codec::from_canonical_bytes(bytes).map_err(|_| PublicationError::Codec)?;
        if item.v != crate::API_VERSION {
            return Err(PublicationError::Version);
        }
        Ok(item)
    }
}

/// One entry of a BabyBear⁸ election's ballot list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BallotEntry {
    pub nullifier: Nullifier,
    pub vote: Vote,
}

/// Every counted (N_e, vote) of a BabyBear⁸ election (`ballot-list`), strictly ascending by N_e. Unsigned on
/// purpose, as [`crate::publication::BallotList`]: the result's receipt commitment rebuilt from it, and the
/// N_e record on Ethereum (SHA-256 of each N_e), must match it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BallotList {
    pub v: u16,
    pub election_id: ElectionId,
    pub entries: Vec<BallotEntry>,
}

impl BallotList {
    /// A list of `entries` in any order; refuses a duplicate N_e.
    pub fn new(
        election_id: ElectionId,
        mut entries: Vec<BallotEntry>,
    ) -> Result<Self, crate::publication::PublicationError> {
        entries.sort_by_key(|e| e.nullifier);
        let list = Self {
            v: crate::API_VERSION,
            election_id,
            entries,
        };
        list.check()?;
        Ok(list)
    }

    /// The version is known and the entries are strictly ascending by N_e.
    pub fn check(&self) -> Result<(), crate::publication::PublicationError> {
        use crate::publication::PublicationError;
        if self.v != crate::API_VERSION {
            return Err(PublicationError::Version);
        }
        if self
            .entries
            .windows(2)
            .any(|w| w[0].nullifier >= w[1].nullifier)
        {
            return Err(PublicationError::Order);
        }
        Ok(())
    }

    /// Canonical bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        zkv_core::codec::to_canonical_bytes(self).unwrap_or_default()
    }

    /// Decodes canonical bytes and checks the order.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, crate::publication::PublicationError> {
        let list: Self = zkv_core::codec::from_canonical_bytes(bytes)
            .map_err(|_| crate::publication::PublicationError::Codec)?;
        list.check()?;
        Ok(list)
    }

    /// The vote counted for `nullifier`, if it is in the list (binary search).
    pub fn vote_of(&self, nullifier: &Nullifier) -> Option<Vote> {
        self.entries
            .binary_search_by(|e| e.nullifier.cmp(nullifier))
            .ok()
            .map(|i| self.entries[i].vote)
    }

    /// The list's record on Ethereum: the SHA-256 of each N_e, ascending ([`nullifier_record`]).
    pub fn nullifier_record(&self) -> Vec<[u8; 32]> {
        nullifier_record(self.entries.iter().map(|e| &e.nullifier))
    }
}

/// What a BabyBear⁸ election records in `NullifierRegistry` (docs/decisions.md, "Faz 11b", "Zincir"): a 60-byte
/// N_e does not fit the contract's `bytes32`, so each N_e is recorded as the SHA-256 of its canonical bytes,
/// in ascending order of these values. The aggregator writes this record (`nullifiers.bin`) and every verifier
/// rebuilds it from the published list.
pub fn nullifier_record<'a>(nullifiers: impl IntoIterator<Item = &'a Nullifier>) -> Vec<[u8; 32]> {
    let mut record: Vec<[u8; 32]> = nullifiers
        .into_iter()
        .map(|n| zkv_pq_crypto::hash::sha256(&n.0.to_bytes()))
        .collect();
    record.sort_unstable();
    record
}

// --- Checks ----------------------------------------------------------------------------------------------------

/// [`crate::edevlet::verify_eligibility_tree`] for a BabyBear⁸ election's tree.
#[cfg(any(feature = "aws-lc", feature = "libcrux"))]
pub fn verify_eligibility_tree(
    tree: &EligibilityTree,
    edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
    election_id: &ElectionId,
    depth: u8,
) -> Result<(), ClientCheckError> {
    let root = tree
        .root
        .verify(edevlet_key)
        .map_err(|_| ClientCheckError::BadSignature)?;
    if &root.election_id != election_id || root.tree_depth != depth {
        return Err(ClientCheckError::WrongValue);
    }
    if usize::try_from(root.leaf_count).ok() != Some(tree.leaves.len())
        || tree
            .leaves
            .windows(2)
            .any(|w| w[0].digest() >= w[1].digest())
    {
        return Err(ClientCheckError::WrongTree);
    }
    let digests = tree.leaves.iter().map(|l| *l.digest()).collect();
    let rebuilt = zkv_core::merkle::MerkleTree::build_sorted(digests, usize::from(depth))
        .map_err(|_| ClientCheckError::WrongTree)?;
    if rebuilt.root() != root.root {
        return Err(ClientCheckError::WrongTree);
    }
    Ok(())
}

/// [`crate::edevlet::verify_permit`]: e-Devlet signed this device's wide C_e for this election.
#[cfg(any(feature = "aws-lc", feature = "libcrux"))]
pub fn verify_permit(
    response: &PermitResponse,
    edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
    election_id: &ElectionId,
    commitment: &Commitment,
) -> Result<(), ClientCheckError> {
    let permit = response
        .permit
        .verify(edevlet_key)
        .map_err(|_| ClientCheckError::BadSignature)?;
    if &permit.election_id != election_id || &permit.commitment != commitment {
        return Err(ClientCheckError::WrongValue);
    }
    Ok(())
}

/// [`crate::voting::verify_receipt`]: the voting server signed exactly this election, wide N_e and vote,
/// and the receipt leaf matches them.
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

/// [`crate::voting::verify_result`] for a BabyBear⁸ election's result.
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

/// [`crate::voting::check_voting_tree`] for a BabyBear⁸ election's tree: every leaf carries e-Devlet's wide
/// permit for exactly that C_e, and rebuilding the tree gives the root.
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

/// [`check_voting_tree`] on a published tree, after checking the administration's signature on its root.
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

#[cfg(all(test, feature = "aws-lc"))]
mod tests {
    use zkv_core::derive::Secret;
    use zkv_pq_crypto::mldsa::{Seed, SigningKey};

    use super::*;
    use crate::API_VERSION;

    fn key(b: u8) -> SigningKey {
        SigningKey::from_seed(&Seed::from_bytes([b; 32])).unwrap()
    }

    /// Either profile's body parses as itself and never as the other's.
    #[test]
    fn profiled_bodies_are_told_apart_by_their_digests() {
        let e = ElectionId::random().unwrap();
        let s = Secret::from_bytes([7; 32]);
        let proof = ProofBytes(vec![1, 2, 3]);
        let narrow = crate::voting::BallotRequest {
            v: API_VERSION,
            election_id: e,
            nullifier: s.nullifier(&e),
            vote: Vote(1),
            proof: proof.clone(),
        };
        let wide = BallotRequest {
            v: API_VERSION,
            election_id: e,
            nullifier: s.nullifier_wide(&e),
            vote: Vote(1),
            proof,
        };
        type Either = Profiled<crate::voting::BallotRequest, BallotRequest>;
        let back: Either = serde_json::from_str(&serde_json::to_string(&narrow).unwrap()).unwrap();
        assert_eq!(back, Profiled::Narrow(narrow.clone()));
        assert!(!back.is_wide());
        let back: Either = serde_json::from_str(&serde_json::to_string(&wide).unwrap()).unwrap();
        assert_eq!(back, Profiled::Wide(wide.clone()));
        assert!(
            serde_json::from_str::<BallotRequest>(&serde_json::to_string(&narrow).unwrap())
                .is_err()
        );
        assert!(
            serde_json::from_str::<crate::voting::BallotRequest>(
                &serde_json::to_string(&wide).unwrap()
            )
            .is_err()
        );
        // Neither: a digest of another length, or an unknown field.
        let mut odd = serde_json::to_value(&wide).unwrap();
        odd["nullifier"] = serde_json::Value::String("00".repeat(40));
        assert!(serde_json::from_value::<Either>(odd).is_err());
        let mut extra = serde_json::to_value(&wide).unwrap();
        extra["x"] = serde_json::Value::Bool(true);
        assert!(serde_json::from_value::<Either>(extra).is_err());
    }

    /// The wide eligibility tree e-Devlet publishes: accepted as built, refused with another signer, election
    /// or depth, or a leaf changed, missing or out of order.
    #[test]
    fn wide_eligibility_tree_is_checked_whole() {
        let edevlet = key(1);
        let e = ElectionId::random().unwrap();
        let mut leaves: Vec<EligibilityLeaf> = (0..3u8)
            .map(|i| {
                Secret::from_bytes([20 + i; 32])
                    .registration_key_wide()
                    .eligibility_leaf(&e)
            })
            .collect();
        leaves.sort_by_key(|l| *l.digest());
        let tree = zkv_core::merkle::MerkleTree::build_sorted(
            leaves.iter().map(|l| *l.digest()).collect(),
            2,
        )
        .unwrap();
        let published =
            |signer: &SigningKey, election: ElectionId, leaves: Vec<EligibilityLeaf>| {
                EligibilityTree {
                    v: API_VERSION,
                    root: Signed::sign(
                        EligibilityRoot {
                            election_id: election,
                            root: tree.root(),
                            leaf_count: leaves.len() as u32,
                            tree_depth: 2,
                        },
                        signer,
                    )
                    .unwrap(),
                    leaves,
                }
            };
        let good = published(&edevlet, e, leaves.clone());
        verify_eligibility_tree(&good, edevlet.public_key(), &e, 2).unwrap();
        assert!(verify_eligibility_tree(&good, key(9).public_key(), &e, 2).is_err());
        assert!(verify_eligibility_tree(&good, edevlet.public_key(), &e, 3).is_err());
        let other = ElectionId::random().unwrap();
        assert!(verify_eligibility_tree(&good, edevlet.public_key(), &other, 2).is_err());
        let mut changed = leaves.clone();
        changed[1] = Secret::from_bytes([99; 32])
            .registration_key_wide()
            .eligibility_leaf(&e);
        changed.sort_by_key(|l| *l.digest());
        let changed = published(&edevlet, e, changed);
        assert!(verify_eligibility_tree(&changed, edevlet.public_key(), &e, 2).is_err());
        let missing = published(&edevlet, e, leaves[1..].to_vec());
        assert!(verify_eligibility_tree(&missing, edevlet.public_key(), &e, 2).is_err());
        let mut swapped = leaves.clone();
        swapped.swap(0, 1);
        let swapped = published(&edevlet, e, swapped);
        assert!(verify_eligibility_tree(&swapped, edevlet.public_key(), &e, 2).is_err());
    }

    /// The wide (N_e, vote) list: sorted on creation, round-trips, refuses a duplicate, an unsorted list and
    /// trailing bytes.
    #[test]
    fn wide_ballot_list_is_sorted_and_canonical() {
        let e = ElectionId::random().unwrap();
        let entries: Vec<BallotEntry> = (0..4u8)
            .map(|i| BallotEntry {
                nullifier: Secret::from_bytes([30 + i; 32]).nullifier_wide(&e),
                vote: Vote(u32::from(i % 2)),
            })
            .collect();
        let list = BallotList::new(e, entries.clone()).unwrap();
        assert!(
            list.entries
                .windows(2)
                .all(|w| w[0].nullifier < w[1].nullifier)
        );
        let bytes = list.to_bytes();
        assert_eq!(BallotList::from_bytes(&bytes).unwrap(), list);
        assert_eq!(list.vote_of(&entries[3].nullifier), Some(Vote(1)));
        assert_eq!(
            list.vote_of(&Secret::from_bytes([1; 32]).nullifier_wide(&e)),
            None
        );

        let mut twice = entries.clone();
        twice.push(entries[0]);
        assert!(BallotList::new(e, twice).is_err());
        let mut unsorted = list.clone();
        unsorted.entries.swap(0, 1);
        assert!(BallotList::from_bytes(&unsorted.to_bytes()).is_err());
        let mut trailing = bytes;
        trailing.push(0);
        assert!(BallotList::from_bytes(&trailing).is_err());
    }

    #[test]
    fn wide_checks_accept_the_right_values_only() {
        let (edevlet, admin, server) = (key(1), key(2), key(3));
        let e = ElectionId::random().unwrap();
        let voters: Vec<Secret> = (0..3).map(|i| Secret::from_bytes([10 + i; 32])).collect();

        // A voting tree of wide commitments, each with its permit.
        let mut leaves: Vec<VotingLeaf> = voters
            .iter()
            .map(|s| VotingLeaf {
                commitment: s.commitment_wide(&e),
                permit: Signed::sign(
                    Permit {
                        election_id: e,
                        commitment: s.commitment_wide(&e),
                    },
                    &edevlet,
                )
                .unwrap(),
            })
            .collect();
        leaves.sort_by_key(|l| l.commitment);
        let tree = zkv_core::merkle::MerkleTree::build_sorted(
            leaves.iter().map(|l| l.commitment.0).collect(),
            2,
        )
        .unwrap();
        let root = VotingRoot {
            election_id: e,
            root: tree.root(),
            leaf_count: 3,
            tree_depth: 2,
        };
        check_voting_tree(&root, &leaves, &e, 2, edevlet.public_key()).unwrap();
        let signed = VotingTree {
            v: API_VERSION,
            root: Signed::sign(root.clone(), &admin).unwrap(),
            leaves: leaves.clone(),
        };
        verify_voting_tree(&signed, admin.public_key(), &e, 2, edevlet.public_key()).unwrap();
        assert!(check_voting_tree(&root, &leaves, &e, 3, edevlet.public_key()).is_err());
        assert!(check_voting_tree(&root, &leaves[1..], &e, 2, edevlet.public_key()).is_err());
        assert!(check_voting_tree(&root, &leaves, &e, 2, admin.public_key()).is_err());

        // A receipt for the wide N_e.
        let n = voters[0].nullifier_wide(&e);
        let response = BallotResponse {
            v: API_VERSION,
            state: BallotState::Verified,
            receipt: Some(Signed::sign(Receipt::new(e, n, Vote(2)), &server).unwrap()),
        };
        verify_receipt(&response, server.public_key(), &e, &n, Vote(2)).unwrap();
        assert!(verify_receipt(&response, server.public_key(), &e, &n, Vote(1)).is_err());
        assert!(
            verify_receipt(
                &response,
                server.public_key(),
                &e,
                &voters[1].nullifier_wide(&e),
                Vote(2)
            )
            .is_err()
        );

        // A permit for the wide C_e.
        let c = voters[2].commitment_wide(&e);
        let permit = PermitResponse {
            v: API_VERSION,
            permit: Signed::sign(
                Permit {
                    election_id: e,
                    commitment: c,
                },
                &edevlet,
            )
            .unwrap(),
        };
        verify_permit(&permit, edevlet.public_key(), &e, &c).unwrap();
        assert!(
            verify_permit(
                &permit,
                edevlet.public_key(),
                &e,
                &voters[0].commitment_wide(&e)
            )
            .is_err()
        );
    }
}
