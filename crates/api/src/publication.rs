// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the system publishes on Arweave, and how (docs/decisions.md, "Faz 8").
//!
//! # Items
//!
//! Every published object is a *logical item* of one [`Kind`]. Its bytes are canonical (postcard,
//! `zkv_core::codec`), never compressed, and the same in every network profile:
//!
//! | Kind | Bytes | When |
//! |---|---|---|
//! | `manifest` | `zkv_core::manifest::SignedManifest` | the election is published |
//! | `eligibility-tree` | [`crate::edevlet::EligibilityTree`] | the voting server fetched and checked it |
//! | `preparation-end` | `Signed<PreparationEnd>` (`zkv_core::statement`) | only if the administration ended the preparation early |
//! | `voting-tree` | [`crate::voting::VotingTree`] (every C_e with its permit) | the administration signed its root |
//! | `ballot-proof` | [`BallotProofItem`], one per counted ballot | at closing, in N_e order |
//! | `ballot-list` | [`BallotList`], every counted (N_e, vote) | at closing |
//! | `aggregate-proof` | `zkv_core::ChainPacket`, the bytes written on Ethereum | after the result is signed |
//!
//! The ballot proofs enter the queue only at closing and in N_e order: neither the upload order nor any
//! tag tells when a voter voted (Faz 5, S5.2; Faz 8, tags).
//!
//! # Data items
//!
//! A logical item is split into chunks of at most [`MAX_CHUNK_BYTES`]; each chunk is one ANS-104 data
//! item. One more data item, the *index* ([`ItemIndex`], JSON), lists the chunks' ids and SHA-256 digests
//! and the SHA-256 of the whole. A reader finds the index by its tags, fetches the chunks, checks every
//! digest and joins them. Every data item is signed by the election's Arweave publisher (the Solana key
//! in the manifest): a reader filters by that owner, but trusts only the ML-DSA signatures and the
//! proofs inside the bytes.
//!
//! # Tags
//!
//! Every data item: `App-Name`, `Format`, `Election-Id`, `Kind`, `Type` (`index` or `chunk`) and
//! `Chunk-Count`; a ballot proof also `Proof-Id` (its N_e). The index's `Sha256` is the digest of the
//! whole item, a chunk's `Sha256` the digest of the chunk, and a chunk has `Chunk-Index`. No tag holds a
//! time, a sequence number or an address. The names and values are shared with the Node writer through
//! `crates/api/fixtures/publication.json`.

use core::fmt;

use serde::{Deserialize, Serialize};
use zkv_core::codec::{from_canonical_bytes, to_canonical_bytes};
use zkv_core::{ElectionId, Nullifier, Vote};

use crate::{API_VERSION, ProofBytes};

/// `App-Name` of every data item.
pub const APP_NAME: &str = "zk-pqc-voting";
/// `Format` of every data item: chunks + JSON index, no compression.
pub const ITEM_FORMAT: &str = "zk-pqc-voting-item/v1";
/// Largest chunk, in bytes. Below the Turbo free tier on Arweave mainnet (105 KiB per data item),
/// with room for the data item's own header and tags.
pub const MAX_CHUNK_BYTES: usize = 100_000;

/// Tag names.
pub mod tag {
    pub const APP_NAME: &str = "App-Name";
    pub const FORMAT: &str = "Format";
    pub const ELECTION_ID: &str = "Election-Id";
    pub const KIND: &str = "Kind";
    pub const PROOF_ID: &str = "Proof-Id";
    pub const TYPE: &str = "Type";
    pub const CHUNK_INDEX: &str = "Chunk-Index";
    pub const CHUNK_COUNT: &str = "Chunk-Count";
    pub const SHA256: &str = "Sha256";
    /// `Type` of the index data item.
    pub const TYPE_INDEX: &str = "index";
    /// `Type` of a chunk data item.
    pub const TYPE_CHUNK: &str = "chunk";
}

/// What a logical item is (the `Kind` tag).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Manifest,
    EligibilityTree,
    PreparationEnd,
    VotingTree,
    BallotProof,
    BallotList,
    AggregateProof,
}

impl Kind {
    /// Every kind, in publication order.
    pub const ALL: [Self; 7] = [
        Self::Manifest,
        Self::EligibilityTree,
        Self::PreparationEnd,
        Self::VotingTree,
        Self::BallotProof,
        Self::BallotList,
        Self::AggregateProof,
    ];

    /// The `Kind` tag value.
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Manifest => "manifest",
            Self::EligibilityTree => "eligibility-tree",
            Self::PreparationEnd => "preparation-end",
            Self::VotingTree => "voting-tree",
            Self::BallotProof => "ballot-proof",
            Self::BallotList => "ballot-list",
            Self::AggregateProof => "aggregate-proof",
        }
    }

    /// The kind whose tag is `s`.
    pub fn from_tag(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.tag() == s)
    }

    /// Only ballot proofs carry a `Proof-Id`: there is one per counted ballot, every other kind is one
    /// item per election.
    pub const fn has_proof_id(self) -> bool {
        matches!(self, Self::BallotProof)
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.tag())
    }
}

/// Why published bytes were refused. Messages name the rule, never a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublicationError {
    /// Not the canonical encoding of the item (malformed, trailing bytes, non-canonical form).
    Codec,
    /// The body's `v` is not a version this build reads.
    Version,
    /// A list is not strictly ascending (unsorted or with a duplicate).
    Order,
    /// A list entry belongs to another election.
    Election,
    /// An index's fields contradict each other (sizes, chunk count, digest format).
    Index,
}

impl fmt::Display for PublicationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Codec => "not a canonical encoding",
            Self::Version => "unsupported version",
            Self::Order => "entries are not strictly ascending",
            Self::Election => "entry of another election",
            Self::Index => "inconsistent index",
        })
    }
}

impl std::error::Error for PublicationError {}

/// One counted ballot, as published (`ballot-proof`): what anyone needs to verify the proof against the
/// voting root (`crates/circuits`, `Ballot::verify`). No receipt, no sequence number.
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
        // Encoding a value of this type cannot fail (no maps, no unsized fields).
        to_canonical_bytes(self).unwrap_or_default()
    }

    /// Decodes canonical bytes of the current version.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PublicationError> {
        let item: Self = from_canonical_bytes(bytes).map_err(|_| PublicationError::Codec)?;
        if item.v != API_VERSION {
            return Err(PublicationError::Version);
        }
        Ok(item)
    }
}

/// One entry of the ballot list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BallotEntry {
    pub nullifier: Nullifier,
    pub vote: Vote,
}

/// Every counted (N_e, vote) of an election (`ballot-list`), strictly ascending by N_e (the order of
/// [`Nullifier`]'s `Ord`, the aggregation's order).
///
/// Unsigned on purpose: it verifies itself. The receipt commitment rebuilt from it must equal the one in
/// the administration-signed result and the aggregate proof, and its N_e must equal the list recorded
/// on Ethereum. A voter looks up their own (N_e, vote) in it, offline.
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
    ) -> Result<Self, PublicationError> {
        entries.sort_by_key(|e| e.nullifier);
        let list = Self {
            v: API_VERSION,
            election_id,
            entries,
        };
        list.check()?;
        Ok(list)
    }

    /// The version is known and the entries are strictly ascending by N_e.
    pub fn check(&self) -> Result<(), PublicationError> {
        if self.v != API_VERSION {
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
        to_canonical_bytes(self).unwrap_or_default()
    }

    /// Decodes canonical bytes and checks the order.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PublicationError> {
        let list: Self = from_canonical_bytes(bytes).map_err(|_| PublicationError::Codec)?;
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

    /// `(N_e, vote)` pairs in list order, as the aggregation takes them.
    pub fn pairs(&self) -> Vec<(Nullifier, Vote)> {
        self.entries.iter().map(|e| (e.nullifier, e.vote)).collect()
    }
}

/// One chunk listed in an index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexChunk {
    /// The chunk's data item id (43 characters of base64url).
    pub id: String,
    /// Bytes in the chunk.
    pub size: u64,
    /// SHA-256 of the chunk, lowercase hex.
    pub sha256: String,
}

/// The index data item (JSON): how to rebuild a logical item from its chunks. Written by the Node
/// writer (`services/arweave-writer/src/format.mjs`); the same fields in the same order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemIndex {
    /// [`ITEM_FORMAT`].
    pub format: String,
    pub kind: Kind,
    /// Lowercase hex.
    pub election_id: String,
    /// The ballot's N_e (lowercase hex), for `ballot-proof` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof_id: Option<String>,
    /// Bytes in the whole item.
    pub size: u64,
    /// SHA-256 of the whole item, lowercase hex.
    pub sha256: String,
    /// The chunks in order; joined, they are the item.
    pub chunks: Vec<IndexChunk>,
}

/// 64 lowercase hex characters.
fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// An ANS-104 data item id: 43 characters of unpadded base64url (32 bytes).
fn is_item_id(s: &str) -> bool {
    s.len() == 43
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl ItemIndex {
    /// The fields agree with each other: the format is known, a proof id is present exactly for ballot
    /// proofs, there is at least one chunk, no chunk is empty or larger than [`MAX_CHUNK_BYTES`], the
    /// sizes add up and every digest and id is well formed. (Whether the chunks hold what the digests
    /// say is checked when they are fetched.)
    pub fn check(&self) -> Result<(), PublicationError> {
        let ok = self.format == ITEM_FORMAT
            && self.kind.has_proof_id() == self.proof_id.is_some()
            && self.proof_id.as_deref().is_none_or(is_sha256_hex)
            && ElectionId::from_hex(&self.election_id).is_ok()
            && is_sha256_hex(&self.sha256)
            && !self.chunks.is_empty()
            && self.chunks.iter().all(|c| {
                is_item_id(&c.id)
                    && is_sha256_hex(&c.sha256)
                    && c.size > 0
                    && c.size <= MAX_CHUNK_BYTES as u64
            })
            && self.chunks.iter().map(|c| c.size).sum::<u64>() == self.size
            && self.chunks.len() == (self.size as usize).div_ceil(MAX_CHUNK_BYTES);
        if ok {
            Ok(())
        } else {
            Err(PublicationError::Index)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zkv_core::Secret;

    fn election() -> ElectionId {
        ElectionId::from_bytes(&[1; 28]).unwrap()
    }

    fn nullifier(b: u8) -> Nullifier {
        Secret::from_bytes([b; 32]).nullifier(&election())
    }

    #[test]
    fn kinds_have_fixed_tags() {
        for k in Kind::ALL {
            assert_eq!(Kind::from_tag(k.tag()), Some(k));
            // serde (JSON) spells a kind exactly like its tag.
            assert_eq!(serde_json::to_value(k).unwrap(), serde_json::json!(k.tag()));
        }
        assert_eq!(Kind::from_tag("Ballot-Proof"), None);
        assert!(Kind::BallotProof.has_proof_id());
        assert!(!Kind::BallotList.has_proof_id());
    }

    #[test]
    fn ballot_list_is_sorted_and_refuses_duplicates() {
        let entries: Vec<BallotEntry> = (1..=5)
            .map(|b| BallotEntry {
                nullifier: nullifier(b),
                vote: Vote(u32::from(b % 2)),
            })
            .collect();
        let list = BallotList::new(election(), entries.clone()).unwrap();
        assert!(
            list.entries
                .windows(2)
                .all(|w| w[0].nullifier < w[1].nullifier)
        );
        let bytes = list.to_bytes();
        assert_eq!(BallotList::from_bytes(&bytes).unwrap(), list);
        assert_eq!(list.vote_of(&nullifier(3)), Some(Vote(1)));
        assert_eq!(list.vote_of(&nullifier(9)), None);

        let mut dup = entries.clone();
        dup.push(entries[0]);
        assert_eq!(
            BallotList::new(election(), dup),
            Err(PublicationError::Order)
        );

        // An unsorted list in canonical bytes is refused on reading.
        let mut unsorted = list.clone();
        unsorted.entries.swap(0, 1);
        assert_eq!(
            BallotList::from_bytes(&unsorted.to_bytes()),
            Err(PublicationError::Order)
        );
        // Trailing bytes and truncation are not the canonical encoding.
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert_eq!(
            BallotList::from_bytes(&trailing),
            Err(PublicationError::Codec)
        );
        assert_eq!(
            BallotList::from_bytes(&bytes[..bytes.len() - 1]),
            Err(PublicationError::Codec)
        );
        let mut other_version = list.clone();
        other_version.v = 2;
        assert_eq!(
            BallotList::from_bytes(&other_version.to_bytes()),
            Err(PublicationError::Version)
        );
    }

    #[test]
    fn ballot_proof_item_round_trip() {
        let item = BallotProofItem {
            v: API_VERSION,
            election_id: election(),
            nullifier: nullifier(1),
            vote: Vote(2),
            proof: ProofBytes(vec![7; 300]),
        };
        let bytes = item.to_bytes();
        assert_eq!(BallotProofItem::from_bytes(&bytes).unwrap(), item);
        let mut flipped = bytes.clone();
        flipped.push(1);
        assert!(BallotProofItem::from_bytes(&flipped).is_err());
    }

    fn index(size: u64, chunk_sizes: &[u64]) -> ItemIndex {
        ItemIndex {
            format: ITEM_FORMAT.into(),
            kind: Kind::BallotList,
            election_id: election().to_hex(),
            proof_id: None,
            size,
            sha256: "ab".repeat(32),
            chunks: chunk_sizes
                .iter()
                .map(|&s| IndexChunk {
                    id: "A".repeat(43),
                    size: s,
                    sha256: "cd".repeat(32),
                })
                .collect(),
        }
    }

    #[test]
    fn index_fields_must_agree() {
        index(150_000, &[100_000, 50_000]).check().unwrap();
        index(1, &[1]).check().unwrap();
        // Sizes that do not add up, an oversized or empty chunk, a missing chunk.
        for bad in [
            index(150_001, &[100_000, 50_000]),
            index(150_000, &[50_000, 100_000, 0]),
            index(200_001, &[100_001, 100_000]),
            index(0, &[]),
        ] {
            assert_eq!(bad.check(), Err(PublicationError::Index));
        }
        // A proof id only on ballot proofs.
        let mut i = index(1, &[1]);
        i.proof_id = Some("ab".repeat(32));
        assert!(i.check().is_err());
        i.kind = Kind::BallotProof;
        i.check().unwrap();
        i.proof_id = None;
        assert!(i.check().is_err());
        // Upper-case hex and malformed ids are refused.
        let mut i = index(1, &[1]);
        i.sha256 = "AB".repeat(32);
        assert!(i.check().is_err());
        let mut i = index(1, &[1]);
        i.chunks[0].id = "x".repeat(42);
        assert!(i.check().is_err());
    }

    // The Node writer reads the same names and values (services/arweave-writer/test).
    #[test]
    fn shared_fixture_matches() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/publication.json");
        let f: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(f["appName"], APP_NAME);
        assert_eq!(f["format"], ITEM_FORMAT);
        assert_eq!(f["maxChunkBytes"], MAX_CHUNK_BYTES);
        let kinds: Vec<&str> = Kind::ALL.iter().map(|k| k.tag()).collect();
        assert_eq!(f["kinds"], serde_json::json!(kinds));
        let tags = &f["tags"];
        for (key, name) in [
            ("appName", tag::APP_NAME),
            ("format", tag::FORMAT),
            ("electionId", tag::ELECTION_ID),
            ("kind", tag::KIND),
            ("proofId", tag::PROOF_ID),
            ("type", tag::TYPE),
            ("chunkIndex", tag::CHUNK_INDEX),
            ("chunkCount", tag::CHUNK_COUNT),
            ("sha256", tag::SHA256),
        ] {
            assert_eq!(tags[key], name, "{key}");
        }
        assert_eq!(f["types"]["index"], tag::TYPE_INDEX);
        assert_eq!(f["types"]["chunk"], tag::TYPE_CHUNK);
        // The example index parses, checks and re-encodes to the same JSON.
        let example: ItemIndex = serde_json::from_value(f["exampleIndex"].clone()).unwrap();
        example.check().unwrap();
        assert_eq!(serde_json::to_value(&example).unwrap(), f["exampleIndex"]);
    }
}
