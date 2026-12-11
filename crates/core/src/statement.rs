// SPDX-License-Identifier: MIT OR Apache-2.0

//! Signed protocol statements. Each is signed with ML-DSA-65 over its canonical postcard bytes under
//! its own domain ([`crate::domains`]), so a signature for one statement never verifies for another.
//! The election manifest has its own type ([`crate::manifest::SignedManifest`]).

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use zkv_pq_crypto::mldsa::Signature;

use crate::derive::{Commitment, Nullifier, RegistrationKey, receipt_leaf};
use crate::domains;
use crate::election::{ElectionId, Vote};
use crate::field::Digest;

/// A message with a fixed signing domain.
pub trait Statement: Serialize + DeserializeOwned {
    const DOMAIN: &'static str;
}

/// e-Devlet's acknowledgement that K is registered. Carries no identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistrationAck {
    pub registration_key: RegistrationKey,
}

/// Root of the eligibility tree, signed by e-Devlet at the registration cutoff.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EligibilityRoot {
    pub election_id: ElectionId,
    pub root: Digest,
    /// Real (non-padding) leaves.
    pub leaf_count: u32,
    pub tree_depth: u8,
}

/// Permit: e-Devlet's signature on C_e after it verified the eligibility proof.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permit {
    pub election_id: ElectionId,
    pub commitment: Commitment,
}

/// Root of the frozen voting tree, signed by the administration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VotingRoot {
    pub election_id: ElectionId,
    pub root: Digest,
    pub leaf_count: u32,
    pub tree_depth: u8,
}

/// Ballot receipt from the voting server (signed if question S2.1 is answered yes).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub election_id: ElectionId,
    pub nullifier: Nullifier,
    pub vote: Vote,
    /// H(N_e ‖ vote ‖ 0⁵ ‖ RECEIPT), the leaf the aggregate proof commits to.
    pub receipt_leaf: Digest,
}

impl Receipt {
    pub fn new(election_id: ElectionId, nullifier: Nullifier, vote: Vote) -> Self {
        Self {
            election_id,
            nullifier,
            vote,
            receipt_leaf: receipt_leaf(&nullifier, vote),
        }
    }

    /// The leaf matches N_e and the vote.
    pub fn is_consistent(&self) -> bool {
        self.receipt_leaf == receipt_leaf(&self.nullifier, self.vote)
    }
}

/// Election result, signed by the administration after aggregation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElectionResult {
    pub election_id: ElectionId,
    /// Votes per choice, in manifest order (the blank vote last, if allowed).
    pub tally: Vec<u32>,
    pub eligible: u32,
    pub commitments: u32,
    pub valid_ballots: u32,
    /// Commitment to every receipt leaf, published by the aggregate proof.
    pub receipt_commitment: Digest,
}

impl Statement for RegistrationAck {
    const DOMAIN: &'static str = domains::REGISTRATION;
}
impl Statement for EligibilityRoot {
    const DOMAIN: &'static str = domains::ELIGIBILITY_ROOT;
}
impl Statement for Permit {
    const DOMAIN: &'static str = domains::PERMIT;
}
impl Statement for VotingRoot {
    const DOMAIN: &'static str = domains::VOTING_ROOT;
}
impl Statement for Receipt {
    const DOMAIN: &'static str = domains::RECEIPT;
}
impl Statement for ElectionResult {
    const DOMAIN: &'static str = domains::RESULT;
}

/// A statement and its signature.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound(deserialize = "T: DeserializeOwned"))]
pub struct Signed<T: Statement> {
    pub statement: T,
    pub signature: Signature,
}

impl<T: Statement> Signed<T> {
    #[cfg(feature = "aws-lc")]
    pub fn sign(
        statement: T,
        key: &zkv_pq_crypto::mldsa::SigningKey,
    ) -> Result<Self, crate::Error> {
        let bytes = crate::codec::to_canonical_bytes(&statement)?;
        let signature = key
            .sign(T::DOMAIN, &bytes)
            .map_err(|_| crate::Error::Signing)?;
        Ok(Self {
            statement,
            signature,
        })
    }

    /// The statement, if `key` signed it.
    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    pub fn verify(&self, key: &zkv_pq_crypto::mldsa::PublicKey) -> Result<&T, crate::Error> {
        let bytes = crate::codec::to_canonical_bytes(&self.statement)?;
        zkv_pq_crypto::mldsa::verify(key, T::DOMAIN, &bytes, &self.signature)
            .map_err(|_| crate::Error::BadSignature)?;
        Ok(&self.statement)
    }
}

#[cfg(all(test, feature = "aws-lc"))]
mod tests {
    use super::*;
    use crate::Error;
    use crate::derive::Secret;
    use zkv_pq_crypto::mldsa::{Seed, SigningKey};

    #[test]
    fn sign_verify_and_domain_separation() {
        let k = SigningKey::from_seed(&Seed::from_bytes([4; 32])).unwrap();
        let e = ElectionId::random().unwrap();
        let s = Secret::from_bytes([1; 32]);

        let permit = Signed::sign(
            Permit {
                election_id: e,
                commitment: s.commitment(&e),
            },
            &k,
        )
        .unwrap();
        permit.verify(k.public_key()).unwrap();

        // Same bytes under another statement type: the domain differs, so the signature fails.
        let as_root = Signed {
            statement: VotingRoot {
                election_id: e,
                root: s.commitment(&e).0,
                leaf_count: 0,
                tree_depth: 0,
            },
            signature: permit.signature.clone(),
        };
        assert_eq!(as_root.verify(k.public_key()), Err(Error::BadSignature));

        let other = SigningKey::from_seed(&Seed::from_bytes([5; 32])).unwrap();
        assert_eq!(permit.verify(other.public_key()), Err(Error::BadSignature));

        let mut changed = permit.clone();
        changed.statement.commitment = s.commitment(&ElectionId::random().unwrap());
        assert_eq!(changed.verify(k.public_key()), Err(Error::BadSignature));

        let json = serde_json::to_string(&permit).unwrap();
        let back: Signed<Permit> = serde_json::from_str(&json).unwrap();
        back.verify(k.public_key()).unwrap();
    }

    #[test]
    fn receipts_bind_nullifier_and_vote() {
        let e = ElectionId::random().unwrap();
        let n = Secret::from_bytes([2; 32]).nullifier(&e);
        let mut r = Receipt::new(e, n, Vote(1));
        assert!(r.is_consistent());
        r.vote = Vote(0);
        assert!(!r.is_consistent());
    }
}
