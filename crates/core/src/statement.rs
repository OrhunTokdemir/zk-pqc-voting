// SPDX-License-Identifier: MIT OR Apache-2.0

//! Signed protocol statements. Each is signed with ML-DSA-65 over its canonical postcard bytes under
//! its own domain ([`crate::domains`]), so a signature for one statement never verifies for another.
//! The election manifest has its own type ([`crate::manifest::SignedManifest`]).
//!
//! The statements here carry the BabyBear⁴ profile's (narrow) values; [`wide`] has the BabyBear⁸ profile's,
//! with the wide values and their own domains. Which one an election uses follows from its manifest's
//! proof profile.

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

/// Ballot receipt, signed by the voting server (question S2.1).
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

impl ElectionResult {
    /// Whether this is the result of an election without a counted ballot: no votes for any choice and
    /// the receipt commitment of no receipts. Only such a result may come without a proof.
    pub fn is_empty(&self) -> bool {
        self.valid_ballots == 0
            && self.tally.iter().all(|&n| n == 0)
            && self.receipt_commitment == Digest::ZERO
    }
}

/// The OHTTP gateway's public key configuration, signed by the administration (docs/decisions.md,
/// "Faz 6", "Ağ geçidi anahtar yapılandırması"). A device encrypts its anonymous requests only to a key
/// it found here under a valid signature: whoever serves the configuration (the relay, a network
/// attacker) cannot substitute a key of their own and read the requests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OhttpKeys {
    /// The `application/ohttp-keys` list (RFC 9458 §3.2), decoded by `zkv_ohttp::decode_list`.
    pub key_configs: KeyConfigBytes,
    /// Unix time (seconds) after which devices stop using these keys; a new configuration must be
    /// signed before then. Bounds how long a leaked gateway key stays usable.
    pub not_after: u64,
}

/// The administration's order to end the preparation of an election before the time its manifest
/// announces (docs/decisions.md, "Faz 10", "Hazırlığı erken bitirme").
///
/// e-Devlet stops giving permits and the voting server stops taking commitments at `ends_at`; the voting
/// itself still opens at the announced time. There is at most one per election and it only shortens:
/// [`PreparationEnd::check`] refuses a time outside the announced preparation. It is published with the
/// election, so everyone sees that the announced schedule was cut short.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreparationEnd {
    pub election_id: ElectionId,
    /// Unix time (seconds) from which no permit and no new commitment is accepted.
    pub ends_at: u64,
}

impl PreparationEnd {
    /// Whether this order fits `manifest`: it names the manifest's election, and its time lies strictly
    /// inside the announced preparation. (That the time is still ahead is checked by the services when
    /// the order arrives; a device may read it long after.)
    pub fn check(&self, manifest: &crate::manifest::Manifest) -> bool {
        let s = manifest.schedule;
        self.election_id == manifest.election_id
            && s.preparation_start < self.ends_at
            && self.ends_at < s.preparation_end
    }
}

/// The encoded key configuration list. JSON: lower-case hex; binary formats: bytes. At most
/// [`KeyConfigBytes::MAX_LEN`] bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyConfigBytes(pub Vec<u8>);

impl KeyConfigBytes {
    /// Room for a few configurations (one X-Wing configuration is 1,225 bytes).
    pub const MAX_LEN: usize = 8 * 1024;
}

impl core::fmt::Debug for KeyConfigBytes {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "KeyConfigBytes({} bytes)", self.0.len())
    }
}

impl Serialize for KeyConfigBytes {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            s.serialize_str(&hex::encode(&self.0))
        } else {
            s.serialize_bytes(&self.0)
        }
    }
}

impl<'de> Deserialize<'de> for KeyConfigBytes {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;
        let bytes = if d.is_human_readable() {
            let s = String::deserialize(d)?;
            // Refuse oversized input before decoding it; upper-case hex is refused so that one
            // configuration has one text form.
            if s.len() > 2 * Self::MAX_LEN || s.bytes().any(|b| b.is_ascii_uppercase()) {
                return Err(D::Error::custom("invalid key configuration"));
            }
            hex::decode(s).map_err(|_| D::Error::custom("invalid key configuration"))?
        } else {
            <Vec<u8>>::deserialize(d)?
        };
        if bytes.len() > Self::MAX_LEN {
            return Err(D::Error::custom("key configuration is too large"));
        }
        Ok(Self(bytes))
    }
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
impl Statement for OhttpKeys {
    const DOMAIN: &'static str = domains::OHTTP_KEYS;
}
impl Statement for PreparationEnd {
    const DOMAIN: &'static str = domains::PREPARATION_END;
}

/// The BabyBear⁸ profile's statements (docs/decisions.md, "Faz 11b"): the same messages as the narrow ones,
/// over the wide hash suite's values (60-byte digests), each signed under its own `BB8_*` domain. Types of
/// their own: a narrow statement can never be taken for a wide one, nor a signature carried across.
pub mod wide {
    use serde::{Deserialize, Serialize};

    use super::Statement;
    use crate::derive::wide::{Commitment, Nullifier, RegistrationKey, receipt_leaf};
    use crate::domains;
    use crate::election::{ElectionId, Vote};
    use crate::field::WideDigest;

    /// e-Devlet's acknowledgement that the wide K is registered. Carries no identity.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct RegistrationAck {
        pub registration_key: RegistrationKey,
    }

    /// Root of a BabyBear⁸ election's eligibility tree (over wide leaves), signed by e-Devlet.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct EligibilityRoot {
        pub election_id: ElectionId,
        pub root: WideDigest,
        /// Real (non-padding) leaves.
        pub leaf_count: u32,
        pub tree_depth: u8,
    }

    /// Permit: e-Devlet's signature on a wide C_e after it verified the BabyBear⁸ eligibility proof.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Permit {
        pub election_id: ElectionId,
        pub commitment: Commitment,
    }

    /// Root of a BabyBear⁸ election's frozen voting tree, signed by the administration.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct VotingRoot {
        pub election_id: ElectionId,
        pub root: WideDigest,
        pub leaf_count: u32,
        pub tree_depth: u8,
    }

    /// Ballot receipt of a BabyBear⁸ election, signed by the voting server.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Receipt {
        pub election_id: ElectionId,
        pub nullifier: Nullifier,
        pub vote: Vote,
        /// H₃₂(N_e ‖ 0⁷ ‖ vote ‖ 0⁸ ‖ RECEIPT), the leaf the result's receipt commitment covers.
        pub receipt_leaf: WideDigest,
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

    /// Result of a BabyBear⁸ election, signed by the administration after the count, which verifies every
    /// ballot proof (there is no aggregate proof).
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct ElectionResult {
        pub election_id: ElectionId,
        /// Votes per choice, in manifest order (the blank vote last, if allowed).
        pub tally: Vec<u32>,
        pub eligible: u32,
        pub commitments: u32,
        pub valid_ballots: u32,
        /// Commitment to every receipt leaf, computed by the count.
        pub receipt_commitment: WideDigest,
    }

    impl ElectionResult {
        /// Whether this is the result of an election without a counted ballot.
        pub fn is_empty(&self) -> bool {
            self.valid_ballots == 0
                && self.tally.iter().all(|&n| n == 0)
                && self.receipt_commitment == WideDigest::ZERO
        }
    }

    impl Statement for RegistrationAck {
        const DOMAIN: &'static str = domains::BB8_REGISTRATION;
    }
    impl Statement for EligibilityRoot {
        const DOMAIN: &'static str = domains::BB8_ELIGIBILITY_ROOT;
    }
    impl Statement for Permit {
        const DOMAIN: &'static str = domains::BB8_PERMIT;
    }
    impl Statement for VotingRoot {
        const DOMAIN: &'static str = domains::BB8_VOTING_ROOT;
    }
    impl Statement for Receipt {
        const DOMAIN: &'static str = domains::BB8_RECEIPT;
    }
    impl Statement for ElectionResult {
        const DOMAIN: &'static str = domains::BB8_RESULT;
    }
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

    /// The BabyBear⁸ profile's statements: signed under their own domains, so neither a narrow statement's
    /// signature nor another wide statement's carries over.
    #[test]
    fn wide_statements_have_their_own_domains() {
        let k = SigningKey::from_seed(&Seed::from_bytes([4; 32])).unwrap();
        let e = ElectionId::random().unwrap();
        let s = Secret::from_bytes([1; 32]);

        let permit = Signed::sign(
            wide::Permit {
                election_id: e,
                commitment: s.commitment_wide(&e),
            },
            &k,
        )
        .unwrap();
        permit.verify(k.public_key()).unwrap();
        let json = serde_json::to_string(&permit).unwrap();
        let back: Signed<wide::Permit> = serde_json::from_str(&json).unwrap();
        back.verify(k.public_key()).unwrap();

        // Same bytes as a wide voting root: another domain.
        let as_root = Signed {
            statement: wide::VotingRoot {
                election_id: e,
                root: s.commitment_wide(&e).0,
                leaf_count: 0,
                tree_depth: 0,
            },
            signature: permit.signature.clone(),
        };
        assert_eq!(as_root.verify(k.public_key()), Err(Error::BadSignature));

        // A narrow permit's signature is not a wide permit's (and the other way round).
        let narrow = Signed::sign(
            Permit {
                election_id: e,
                commitment: s.commitment(&e),
            },
            &k,
        )
        .unwrap();
        assert_ne!(
            <Permit as Statement>::DOMAIN,
            <wide::Permit as Statement>::DOMAIN
        );
        let crossed = Signed {
            statement: permit.statement.clone(),
            signature: narrow.signature.clone(),
        };
        assert_eq!(crossed.verify(k.public_key()), Err(Error::BadSignature));

        // Receipts bind the wide N_e and the vote; an empty result has the zero commitment.
        let mut r = wide::Receipt::new(e, s.nullifier_wide(&e), Vote(1));
        assert!(r.is_consistent());
        r.vote = Vote(0);
        assert!(!r.is_consistent());
        let empty = wide::ElectionResult {
            election_id: e,
            tally: vec![0, 0],
            eligible: 3,
            commitments: 0,
            valid_ballots: 0,
            receipt_commitment: crate::field::WideDigest::ZERO,
        };
        assert!(empty.is_empty());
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

    #[test]
    fn a_preparation_end_only_shortens_the_announced_preparation() {
        let k = SigningKey::from_seed(&Seed::from_bytes([7; 32])).unwrap();
        let manifest = crate::manifest::tests::sample(&k);
        let s = manifest.schedule;
        let order = |election_id, ends_at| PreparationEnd {
            election_id,
            ends_at,
        };
        let id = manifest.election_id;
        assert!(order(id, s.preparation_start + 1).check(&manifest));
        assert!(order(id, s.preparation_end - 1).check(&manifest));
        // At or outside the announced bounds, or for another election.
        for t in [
            0,
            s.preparation_start,
            s.preparation_end,
            s.preparation_end + 1,
            u64::MAX,
        ] {
            assert!(!order(id, t).check(&manifest), "{t}");
        }
        let other = ElectionId::random().unwrap();
        assert!(!order(other, s.preparation_start + 1).check(&manifest));

        // The time is under the signature.
        let signed = Signed::sign(order(id, s.preparation_start + 60), &k).unwrap();
        signed.verify(k.public_key()).unwrap();
        let mut sooner = signed.clone();
        sooner.statement.ends_at -= 1;
        assert_eq!(sooner.verify(k.public_key()), Err(Error::BadSignature));
    }

    #[test]
    fn ohttp_keys_sign_and_encode_strictly() {
        let k = SigningKey::from_seed(&Seed::from_bytes([6; 32])).unwrap();
        let keys = OhttpKeys {
            key_configs: KeyConfigBytes(vec![0xab; 1225]),
            not_after: 1_800_000_000,
        };
        let signed = Signed::sign(keys, &k).unwrap();
        signed.verify(k.public_key()).unwrap();

        // JSON carries the bytes as lower-case hex and round-trips.
        let json = serde_json::to_value(&signed).unwrap();
        let text = json["statement"]["key_configs"].as_str().unwrap();
        assert_eq!(text.len(), 2 * 1225);
        assert!(text.starts_with("abab"));
        let back: Signed<OhttpKeys> = serde_json::from_value(json.clone()).unwrap();
        back.verify(k.public_key()).unwrap();

        // A changed expiry or configuration breaks the signature.
        let mut later = signed.clone();
        later.statement.not_after += 1;
        assert_eq!(later.verify(k.public_key()), Err(Error::BadSignature));
        let mut other = signed.clone();
        other.statement.key_configs.0[0] ^= 1;
        assert_eq!(other.verify(k.public_key()), Err(Error::BadSignature));

        // Upper-case hex, invalid hex and oversized input are refused.
        let parse = |v: &str| serde_json::from_value::<KeyConfigBytes>(serde_json::json!(v));
        assert!(parse("ABAB").is_err());
        assert!(parse("abc").is_err());
        assert!(parse(&"00".repeat(KeyConfigBytes::MAX_LEN + 1)).is_err());
        assert_eq!(
            parse(&"00".repeat(KeyConfigBytes::MAX_LEN))
                .unwrap()
                .0
                .len(),
            KeyConfigBytes::MAX_LEN
        );
        assert_eq!(
            format!("{:?}", KeyConfigBytes(vec![1; 3])),
            "KeyConfigBytes(3 bytes)"
        );
    }
}
