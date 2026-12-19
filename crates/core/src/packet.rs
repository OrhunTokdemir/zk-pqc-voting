// SPDX-License-Identifier: MIT OR Apache-2.0

//! The result packet published on Ethereum (docs/decisions.md, "Faz 7", "Zincir paketi").
//!
//! One packet per election holds the signed result and the one proof that stands for all its ballots. With
//! the signed manifest and voting root, that is enough to check an election of one group. With more groups,
//! the final proof's key is built from a few of the proofs below it, which are on Arweave (docs/decisions.md,
//! "Faz 11", "Ara katman ispatları"). The packet:
//!
//! - the administration-signed [`ElectionResult`] (election id, tally, counts, receipt commitment) with its
//!   ML-DSA signature;
//! - the shape of the aggregation (group depth and group count; the number of merge levels follows from the
//!   count), which the verifier needs to rebuild the verifying keys;
//! - the aggregate statement as canonical `u32`s and the final proof's bytes (postcard, as in `final.bin`).
//!
//! An election in which no valid ballot was counted has no proof (docs/decisions.md, "Faz 10", "Sıfır oylu
//! sonuç"): its packet has zero groups, an empty statement and an empty proof, and the signed result must
//! be [`ElectionResult::is_empty`].
//!
//! The packet is encoded with the canonical postcard codec ([`crate::codec`]), without compression, and
//! split into SSTORE2 chunks by the chain writer. Its integrity digest on chain is SHA-256 of these bytes.
//! The version byte comes first, so a later format can be told apart before the rest is decoded.
//!
//! An election of the **BabyBear⁸ profile** has no aggregate proof: its packet ([`ResultPacket`], version 2)
//! holds only the administration-signed result, through the same contracts (docs/decisions.md, "Faz 11b",
//! "Zincir"). Ethereum then carries the result and the nullifier record, never a proof; the ballot proofs
//! are on Arweave. Which packet an election has follows from its manifest's proof profile.

use serde::{Deserialize, Serialize};

use crate::Error;
use crate::codec::{from_canonical_bytes, to_canonical_bytes};
use crate::election::ElectionId;
use crate::statement::{ElectionResult, Signed, wide};

/// The packet format of the BabyBear⁴ profile.
pub const CHAIN_PACKET_VERSION: u8 = 1;
/// The packet format of the BabyBear⁸ profile: the signed result without a proof.
pub const RESULT_PACKET_VERSION: u8 = 2;

/// The election's published result, as stored on Ethereum.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainPacket {
    /// [`CHAIN_PACKET_VERSION`].
    pub version: u8,
    /// The result and the administration's signature over it.
    pub result: Signed<ElectionResult>,
    /// log2 of the group size the aggregator used (`election.json`'s `group_depth`).
    pub group_depth: u8,
    /// Number of groups; more than one means the final proof is the root of a merge tree, zero that no
    /// valid ballot was counted and there is no proof.
    pub groups: u32,
    /// The aggregate statement, canonical `u32`s (`final.json`).
    pub statement: Vec<u32>,
    /// The final proof (`final.bin`): the merge root, or the only group's proof.
    pub proof: Vec<u8>,
}

impl ChainPacket {
    /// The election the packet belongs to.
    pub fn election_id(&self) -> &ElectionId {
        &self.result.statement.election_id
    }

    /// Canonical bytes, as written on chain.
    pub fn to_bytes(&self) -> Result<Vec<u8>, Error> {
        to_canonical_bytes(self)
    }

    /// Decodes canonical bytes of a known version. Unknown versions are refused before the rest is read:
    /// a reader must not guess at a layout it does not know.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        match bytes.first() {
            Some(&CHAIN_PACKET_VERSION) => {}
            Some(_) => return Err(Error::Codec("unknown chain packet version")),
            None => return Err(Error::Codec("empty chain packet")),
        }
        from_canonical_bytes(bytes)
    }
}

/// A BabyBear⁸ election's published result, as stored on Ethereum: the signed result and nothing else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultPacket {
    /// [`RESULT_PACKET_VERSION`].
    pub version: u8,
    /// The result and the administration's signature over it.
    pub result: Signed<wide::ElectionResult>,
}

impl ResultPacket {
    /// The election the packet belongs to.
    pub fn election_id(&self) -> &ElectionId {
        &self.result.statement.election_id
    }

    /// Canonical bytes, as written on chain.
    pub fn to_bytes(&self) -> Result<Vec<u8>, Error> {
        to_canonical_bytes(self)
    }

    /// Decodes canonical bytes of this version only; the other profile's packet is refused by its first byte.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        match bytes.first() {
            Some(&RESULT_PACKET_VERSION) => {}
            Some(_) => return Err(Error::Codec("unknown chain packet version")),
            None => return Err(Error::Codec("empty chain packet")),
        }
        from_canonical_bytes(bytes)
    }
}

/// A packet read from the chain, of either profile: the version byte says which.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnyPacket {
    /// [`ChainPacket`]: a BabyBear⁴ election's result and aggregate proof.
    Aggregated(ChainPacket),
    /// [`ResultPacket`]: a BabyBear⁸ election's result, without a proof.
    Result(ResultPacket),
}

impl AnyPacket {
    /// Decodes either version; any other is refused before the rest is read.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        match bytes.first() {
            Some(&RESULT_PACKET_VERSION) => ResultPacket::from_bytes(bytes).map(Self::Result),
            _ => ChainPacket::from_bytes(bytes).map(Self::Aggregated),
        }
    }

    /// The election the packet belongs to.
    pub fn election_id(&self) -> &ElectionId {
        match self {
            Self::Aggregated(p) => p.election_id(),
            Self::Result(p) => p.election_id(),
        }
    }
}

#[cfg(all(test, feature = "aws-lc"))]
mod tests {
    use super::*;
    use crate::field::Digest;
    use zkv_pq_crypto::mldsa::{Seed, SigningKey};

    fn packet() -> (ChainPacket, SigningKey) {
        let key = SigningKey::from_seed(&Seed::from_bytes([7; 32])).unwrap();
        let result = ElectionResult {
            election_id: ElectionId::from_bytes(&[1; 28]).unwrap(),
            tally: vec![40, 22, 2],
            eligible: 64,
            commitments: 64,
            valid_ballots: 64,
            receipt_commitment: Digest::from_bytes(&[3; 32]).unwrap(),
        };
        let packet = ChainPacket {
            version: CHAIN_PACKET_VERSION,
            result: Signed::sign(result, &key).unwrap(),
            group_depth: 5,
            groups: 2,
            statement: (0..40).collect(),
            proof: vec![0xab; 1000],
        };
        (packet, key)
    }

    #[test]
    fn round_trip_and_signature_survive() {
        let (p, key) = packet();
        let bytes = p.to_bytes().unwrap();
        assert_eq!(bytes[0], CHAIN_PACKET_VERSION);
        let back = ChainPacket::from_bytes(&bytes).unwrap();
        assert_eq!(back, p);
        assert!(back.result.verify(key.public_key()).is_ok());
        assert_eq!(back.election_id().to_bytes(), [1; 28]);
    }

    #[test]
    fn refuses_other_versions_trailing_bytes_and_truncation() {
        let (p, _) = packet();
        let bytes = p.to_bytes().unwrap();
        let mut other = bytes.clone();
        other[0] = 2;
        assert_eq!(
            ChainPacket::from_bytes(&other),
            Err(Error::Codec("unknown chain packet version"))
        );
        assert!(ChainPacket::from_bytes(&[]).is_err());
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(ChainPacket::from_bytes(&trailing).is_err());
        assert!(ChainPacket::from_bytes(&bytes[..bytes.len() - 1]).is_err());
    }

    /// The BabyBear⁸ packet: the signed result alone; each profile's reader refuses the other's packet.
    #[test]
    fn result_packet_round_trip_and_the_profiles_apart() {
        let key = SigningKey::from_seed(&Seed::from_bytes([7; 32])).unwrap();
        let result = wide::ElectionResult {
            election_id: ElectionId::from_bytes(&[1; 28]).unwrap(),
            tally: vec![40, 22, 2],
            eligible: 64,
            commitments: 64,
            valid_ballots: 64,
            receipt_commitment: crate::field::WideDigest::from_bytes(&[3; 60]).unwrap(),
        };
        let p = ResultPacket {
            version: RESULT_PACKET_VERSION,
            result: Signed::sign(result, &key).unwrap(),
        };
        let bytes = p.to_bytes().unwrap();
        assert_eq!(bytes[0], RESULT_PACKET_VERSION);
        let back = ResultPacket::from_bytes(&bytes).unwrap();
        assert_eq!(back, p);
        back.result.verify(key.public_key()).unwrap();
        assert_eq!(back.election_id().to_bytes(), [1; 28]);
        // About 3.4 KB: the ML-DSA-65 signature and the result.
        assert!(bytes.len() < 4_000, "{}", bytes.len());

        assert_eq!(
            ChainPacket::from_bytes(&bytes),
            Err(Error::Codec("unknown chain packet version"))
        );
        let (narrow, _) = packet();
        assert_eq!(
            ResultPacket::from_bytes(&narrow.to_bytes().unwrap()),
            Err(Error::Codec("unknown chain packet version"))
        );
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(ResultPacket::from_bytes(&trailing).is_err());

        // A reader of either profile: the version byte picks the packet.
        assert_eq!(AnyPacket::from_bytes(&bytes), Ok(AnyPacket::Result(p)));
        let narrow_bytes = narrow.to_bytes().unwrap();
        assert_eq!(
            AnyPacket::from_bytes(&narrow_bytes),
            Ok(AnyPacket::Aggregated(narrow))
        );
        let mut unknown = narrow_bytes;
        unknown[0] = 3;
        assert!(AnyPacket::from_bytes(&unknown).is_err());
    }

    #[test]
    fn a_changed_tally_breaks_the_signature() {
        let (mut p, key) = packet();
        p.result.statement.tally[0] += 1;
        let back = ChainPacket::from_bytes(&p.to_bytes().unwrap()).unwrap();
        assert!(back.result.verify(key.public_key()).is_err());
    }
}
