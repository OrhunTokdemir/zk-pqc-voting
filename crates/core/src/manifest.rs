// SPDX-License-Identifier: MIT OR Apache-2.0

//! Election manifest (task.md §3.7): serialized canonically with postcard and signed by the
//! administration with ML-DSA-65 (domain [`crate::domains::MANIFEST`]). Immutable once published.
//!
//! The verifier accepts chain and Arweave records only from the addresses written here.
//!
//! Answers to the phase 2 questions: receipts are signed, so `keys.server` is required (S2.1); the
//! blank vote is chosen per election with `blank_vote` (S2.3); elections use trees of depth at most
//! [`MAX_ELECTION_DEPTH`] (S2.4). Format 3 names the election's proof profile ([`ProofProfile`];
//! docs/proof-profiles.md, docs/decisions.md "Faz 11b").

use core::fmt;
use core::str::FromStr;

use serde::{Deserialize, Serialize};
use zkv_pq_crypto::mldsa::{PublicKey, Signature};

use crate::Error;
use crate::codec::{from_canonical_bytes, to_canonical_bytes};
use crate::election::{ElectionId, Vote};
use crate::merkle::{MAX_ELECTION_DEPTH, MIN_DEPTH};
use crate::profile::{ArweaveProfile, EthProfile};

/// Current manifest format, the only one this code reads. Version 2 added [`Candidate::image`]
/// (docs/decisions.md, "Faz 10"); version 3 replaced the group size by [`Manifest::proof_profile`]
/// ("Faz 11b"). Below 128, so that it is the first byte of the canonical bytes.
pub const FORMAT_VERSION: u16 = 3;
/// Largest number of candidates.
pub const MAX_CANDIDATES: usize = 255;
/// Largest group of ballots in one group proof (2^5, `MAX_GROUP_DEPTH` in the source repository).
pub const MAX_GROUP_SIZE: u16 = 32;
/// Characters allowed in a name; descriptions allow more.
pub const MAX_NAME_CHARS: usize = 200;
pub const MAX_DESCRIPTION_CHARS: usize = 2_000;
/// Province (plate) codes.
pub const PROVINCES: core::ops::RangeInclusive<u8> = 1..=81;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub format_version: u16,
    pub election_id: ElectionId,
    pub name: String,
    /// Ballot order. `Vote(i)` for `i < candidates.len()` is `candidates[i]`.
    pub candidates: Vec<Candidate>,
    /// Whether this election offers a blank vote; if so, `Vote(candidates.len())` is the blank vote (S2.3).
    pub blank_vote: bool,
    pub voter_criteria: VoterCriteria,
    pub schedule: Schedule,
    /// Depth of the eligibility and voting trees (2^depth voters at most).
    pub tree_depth: u8,
    /// How the election's ballots are proven and counted.
    pub proof_profile: ProofProfile,
    pub ethereum: EthereumSettings,
    pub arweave: ArweaveSettings,
    pub keys: ManifestKeys,
}

/// The proof profile of an election (docs/proof-profiles.md; docs/decisions.md, "Faz 11b"). The voters' proofs,
/// the values their devices derive (K, C_e, N_e), how the result is counted and what goes on Ethereum all
/// follow from it, so it is part of what the administration signs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProofProfile {
    /// BabyBear⁴ ballot proofs over the narrow hash suite (width-16 Poseidon2, 8-element digests), aggregated
    /// in groups of `group_size` ballots (a power of two, at most [`MAX_GROUP_SIZE`]) into one proof that goes
    /// to Ethereum with the signed result.
    #[serde(rename = "babybear4")]
    BabyBear4 { group_size: u16 },
    /// BabyBear⁸ ballot proofs over the wide hash suite (width-32 Poseidon2, 15-element digests), 128 proven
    /// bits. No aggregation: the count verifies every ballot proof on its own; Ethereum gets the nullifier
    /// record and the signed result without a proof.
    #[serde(rename = "babybear8")]
    BabyBear8,
}

impl ProofProfile {
    /// Ballots per group proof, for the profile that aggregates.
    pub const fn group_size(self) -> Option<u16> {
        match self {
            Self::BabyBear4 { group_size } => Some(group_size),
            Self::BabyBear8 => None,
        }
    }

    /// The technical name shown with the election (the panel and the verifier add a description).
    pub const fn name(self) -> &'static str {
        match self {
            Self::BabyBear4 { .. } => "BabyBear⁴",
            Self::BabyBear8 => "BabyBear⁸",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    /// Number printed on the ballot: 1, 2, … in ballot order.
    pub number: u32,
    pub name: String,
    pub description: String,
    /// SHA-256 of the candidate's picture, if there is one. The picture itself comes from the voting
    /// server (`zkv_api::images`) and is shown only if it has this digest.
    pub image: Option<ImageDigest>,
}

/// Who is eligible. Age is evaluated on the registration cutoff date, when e-Devlet builds the
/// eligibility tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoterCriteria {
    pub min_age: u8,
    pub max_age: Option<u8>,
    /// Province codes (1–81), ascending, no repeats. Empty: every province.
    pub provinces: Vec<u8>,
}

/// Unix times in seconds (UTC).
/// `registration_cutoff <= preparation_start < preparation_end <= voting_start < voting_end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    pub registration_cutoff: u64,
    pub preparation_start: u64,
    pub preparation_end: u64,
    pub voting_start: u64,
    pub voting_end: u64,
}

/// Names of the contracts in [`EthereumSettings::contracts`] (docs/decisions.md, "Faz 7"). The same names
/// key `contracts/deployments/<chain id>.json`.
pub mod contract {
    /// `NullifierRegistry`: the list of N_e, per writer and election.
    pub const NULLIFIER_REGISTRY: &str = "nullifier-registry";
    /// `ProofRegistry`: the result packet's record (SHA-256, length, pointers), per writer and election.
    pub const PROOF_REGISTRY: &str = "proof-registry";
    /// `SSTORE2Store`: writes the packet's chunks as pointer contracts.
    pub const SSTORE2_STORE: &str = "sstore2-store";
    /// Every known name, ascending (the order the manifest lists them in).
    pub const ALL: [&str; 3] = [NULLIFIER_REGISTRY, PROOF_REGISTRY, SSTORE2_STORE];
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EthereumSettings {
    pub profile: EthProfile,
    pub chain_id: u64,
    /// Contract addresses by name ([`contract`]), ascending by name, each name at most once.
    pub contracts: Vec<NamedAddress>,
    /// The institution's account that sends the transactions.
    pub institution_address: EthAddress,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedAddress {
    pub name: String,
    pub address: EthAddress,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArweaveSettings {
    pub profile: ArweaveProfile,
    /// Solana account that signs the uploads (Turbo).
    pub publisher: SolanaAddress,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestKeys {
    pub e_devlet: PublicKey,
    pub admin: PublicKey,
    /// Voting server key; it signs the ballot receipts (S2.1).
    pub server: PublicKey,
}

impl Manifest {
    /// Number of valid votes: candidates, plus one for the blank vote.
    pub fn choice_count(&self) -> u32 {
        self.candidates.len() as u32 + u32::from(self.blank_vote)
    }

    pub fn is_valid_vote(&self, vote: Vote) -> bool {
        vote.0 < self.choice_count()
    }

    /// Ballots per group proof, if the election's profile aggregates ([`ProofProfile::BabyBear4`]).
    pub fn group_size(&self) -> Option<u16> {
        self.proof_profile.group_size()
    }

    pub fn blank_vote_index(&self) -> Option<Vote> {
        self.blank_vote
            .then_some(Vote(self.candidates.len() as u32))
    }

    /// Checks every rule a published manifest must meet.
    pub fn validate(&self) -> Result<(), Error> {
        let bad = |m: &str| Err(Error::Manifest(m.to_owned()));
        if self.format_version != FORMAT_VERSION {
            return bad("unsupported format_version");
        }
        check_text("name", &self.name, MAX_NAME_CHARS, false)?;
        if self.candidates.is_empty() || self.candidates.len() > MAX_CANDIDATES {
            return bad("candidate count must be between 1 and 255");
        }
        if self.choice_count() < 2 {
            return bad("at least two choices are required");
        }
        for (i, c) in self.candidates.iter().enumerate() {
            if c.number as usize != i + 1 {
                return bad("candidate numbers must be 1, 2, … in ballot order");
            }
            check_text("candidate name", &c.name, MAX_NAME_CHARS, false)?;
            check_text(
                "candidate description",
                &c.description,
                MAX_DESCRIPTION_CHARS,
                true,
            )?;
        }
        for (i, a) in self.candidates.iter().enumerate() {
            if self.candidates[i + 1..].iter().any(|b| b.name == a.name) {
                return bad("candidate names must be distinct");
            }
        }

        let v = &self.voter_criteria;
        if v.max_age.is_some_and(|m| m < v.min_age) || v.min_age > 150 {
            return bad("age range is invalid");
        }
        if v.provinces.iter().any(|p| !PROVINCES.contains(p)) || !strictly_ascending(&v.provinces) {
            return bad("provinces must be codes 1–81, ascending, without repeats");
        }

        let s = &self.schedule;
        if !(s.registration_cutoff <= s.preparation_start
            && s.preparation_start < s.preparation_end
            && s.preparation_end <= s.voting_start
            && s.voting_start < s.voting_end)
        {
            return bad("schedule is out of order");
        }

        if !(MIN_DEPTH..=MAX_ELECTION_DEPTH).contains(&(self.tree_depth as usize)) {
            return bad("tree_depth must be between 1 and 10");
        }
        if let ProofProfile::BabyBear4 { group_size } = self.proof_profile
            && (!group_size.is_power_of_two() || group_size > MAX_GROUP_SIZE)
        {
            return bad("group_size must be a power of two, at most 32");
        }

        let e = &self.ethereum;
        if !e.profile.allowed_chain_ids().contains(&e.chain_id) {
            return bad("chain_id does not match the Ethereum profile");
        }
        // Only the known names: a misspelt name would otherwise leave a contract the verifier never finds.
        if let Some(c) = e
            .contracts
            .iter()
            .find(|c| !contract::ALL.contains(&c.name.as_str()))
        {
            return bad(&format!(
                "unknown contract name {:?} (expected one of {})",
                c.name.chars().take(64).collect::<String>(),
                contract::ALL.join(", ")
            ));
        }
        if !e.contracts.windows(2).all(|w| w[0].name < w[1].name) {
            return bad("contracts must be ascending by name, without repeats");
        }

        let k = &self.keys;
        let all = [&k.e_devlet, &k.admin, &k.server];
        for (i, a) in all.iter().enumerate() {
            if all[i + 1..].contains(a) {
                return bad("each role needs its own key");
            }
        }
        Ok(())
    }

    /// Canonical bytes: what the administration signs.
    pub fn to_canonical_bytes(&self) -> Result<Vec<u8>, Error> {
        to_canonical_bytes(self)
    }

    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, Error> {
        check_format(bytes)?;
        from_canonical_bytes(bytes)
    }

    /// Validates and signs with the admin key, which must be `keys.admin`.
    #[cfg(feature = "aws-lc")]
    pub fn sign(self, admin: &zkv_pq_crypto::mldsa::SigningKey) -> Result<SignedManifest, Error> {
        self.validate()?;
        if admin.public_key() != &self.keys.admin {
            return Err(Error::Manifest("the signing key is not keys.admin".into()));
        }
        let signature = admin
            .sign(crate::domains::MANIFEST, &self.to_canonical_bytes()?)
            .map_err(|_| Error::Signing)?;
        Ok(SignedManifest {
            manifest: self,
            signature,
        })
    }
}

/// A manifest with the administration's signature over its canonical bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedManifest {
    pub manifest: Manifest,
    pub signature: Signature,
}

impl SignedManifest {
    /// Checks that `keys.admin` is the admin key the caller trusts (obtained independently, not from
    /// this manifest), that the signature is valid and that the manifest passes [`Manifest::validate`].
    #[cfg(any(feature = "aws-lc", feature = "libcrux"))]
    pub fn verify(&self, trusted_admin: &PublicKey) -> Result<&Manifest, Error> {
        if &self.manifest.keys.admin != trusted_admin {
            return Err(Error::ManifestSignature);
        }
        let bytes = self.manifest.to_canonical_bytes()?;
        zkv_pq_crypto::mldsa::verify(
            trusted_admin,
            crate::domains::MANIFEST,
            &bytes,
            &self.signature,
        )
        .map_err(|_| Error::ManifestSignature)?;
        self.manifest.validate()?;
        Ok(&self.manifest)
    }

    pub fn to_canonical_bytes(&self) -> Result<Vec<u8>, Error> {
        to_canonical_bytes(self)
    }

    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, Error> {
        check_format(bytes)?;
        from_canonical_bytes(bytes)
    }
}

/// The canonical bytes start with the format version. Another one is refused before the rest is read:
/// the encoding is positional, so the fields of another format would be taken for something else.
fn check_format(bytes: &[u8]) -> Result<(), Error> {
    const { assert!(FORMAT_VERSION < 128) };
    match bytes.first() {
        Some(&v) if u16::from(v) == FORMAT_VERSION => Ok(()),
        Some(_) => Err(Error::Codec("unsupported manifest format version")),
        None => Err(Error::Codec("malformed input")),
    }
}

fn strictly_ascending<T: Ord>(v: &[T]) -> bool {
    v.windows(2).all(|w| w[0] < w[1])
}

fn check_text(what: &str, s: &str, max_chars: usize, may_be_empty: bool) -> Result<(), Error> {
    if !may_be_empty && s.trim().is_empty() {
        return Err(Error::Manifest(format!("{what} is empty")));
    }
    if s.chars().count() > max_chars {
        return Err(Error::Manifest(format!(
            "{what} is longer than {max_chars} characters"
        )));
    }
    if s.chars().any(|c| c.is_control() && c != '\n') || s != s.trim() {
        return Err(Error::Manifest(format!(
            "{what} has control characters or surrounding whitespace"
        )));
    }
    Ok(())
}

/// 20-byte Ethereum address. Text form: `0x` and 40 lowercase hex digits. Mixed-case input must
/// carry a valid EIP-55 checksum.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EthAddress(pub [u8; 20]);

impl EthAddress {
    pub fn to_hex(&self) -> String {
        format!("0x{}", hex::encode(self.0))
    }

    /// EIP-55 mixed-case form.
    pub fn to_checksummed(&self) -> String {
        let lower = hex::encode(self.0);
        let h = keccak256(lower.as_bytes());
        let mut out = String::with_capacity(42);
        out.push_str("0x");
        for (i, c) in lower.chars().enumerate() {
            let nibble = (h[i / 2] >> (4 * (1 - i % 2))) & 0x0f;
            out.push(if c.is_ascii_alphabetic() && nibble >= 8 {
                c.to_ascii_uppercase()
            } else {
                c
            });
        }
        out
    }
}

fn keccak256(data: &[u8]) -> [u8; 32] {
    use sha3::Digest as _;
    sha3::Keccak256::digest(data).into()
}

impl FromStr for EthAddress {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Error> {
        let what = "Ethereum address";
        let body = s.strip_prefix("0x").ok_or(Error::Hex { what })?;
        let bytes: [u8; 20] = hex::decode(body)
            .map_err(|_| Error::Hex { what })?
            .try_into()
            .map_err(|v: Vec<u8>| Error::Length {
                what,
                expected: 20,
                got: v.len(),
            })?;
        let a = Self(bytes);
        let mixed = body.bytes().any(|b| b.is_ascii_lowercase())
            && body.bytes().any(|b| b.is_ascii_uppercase());
        if mixed && a.to_checksummed() != s {
            return Err(Error::Manifest(
                "Ethereum address has an invalid EIP-55 checksum".into(),
            ));
        }
        Ok(a)
    }
}

/// 32-byte Solana account (Ed25519 public key). Text form: base58.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SolanaAddress(pub [u8; 32]);

impl SolanaAddress {
    pub fn to_base58(&self) -> String {
        bs58::encode(self.0).into_string()
    }
}

impl FromStr for SolanaAddress {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Error> {
        let what = "Solana address";
        let v = bs58::decode(s)
            .into_vec()
            .map_err(|_| Error::Hex { what })?;
        let bytes: [u8; 32] = v.try_into().map_err(|v: Vec<u8>| Error::Length {
            what,
            expected: 32,
            got: v.len(),
        })?;
        Ok(Self(bytes))
    }
}

/// SHA-256 of a candidate's picture. Text form: 64 hex digits.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageDigest(pub [u8; 32]);

impl ImageDigest {
    /// The digest of a picture's bytes.
    pub fn of(image: &[u8]) -> Self {
        Self(zkv_pq_crypto::hash::sha256(image))
    }

    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }
}

impl FromStr for ImageDigest {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Error> {
        let what = "image digest";
        let bytes: [u8; 32] = hex::decode(s)
            .map_err(|_| Error::Hex { what })?
            .try_into()
            .map_err(|v: Vec<u8>| Error::Length {
                what,
                expected: 32,
                got: v.len(),
            })?;
        Ok(Self(bytes))
    }
}

macro_rules! text_or_bytes_serde {
    ($t:ty, $n:expr, $to_text:ident) => {
        impl fmt::Debug for $t {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($t), "({})"), self.$to_text())
            }
        }

        impl fmt::Display for $t {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.$to_text())
            }
        }

        impl Serialize for $t {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                if s.is_human_readable() {
                    s.serialize_str(&self.$to_text())
                } else {
                    self.0.serialize(s)
                }
            }
        }

        impl<'de> Deserialize<'de> for $t {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                use serde::de::Error as _;
                if d.is_human_readable() {
                    String::deserialize(d)?.parse().map_err(D::Error::custom)
                } else {
                    <[u8; $n]>::deserialize(d).map(Self)
                }
            }
        }
    };
}

text_or_bytes_serde!(EthAddress, 20, to_hex);
text_or_bytes_serde!(SolanaAddress, 32, to_base58);
text_or_bytes_serde!(ImageDigest, 32, to_hex);

#[cfg(all(test, feature = "aws-lc"))]
pub(crate) mod tests {
    use super::*;
    use zkv_pq_crypto::mldsa::{Seed, SigningKey};

    fn key(b: u8) -> SigningKey {
        SigningKey::from_seed(&Seed::from_bytes([b; 32])).unwrap()
    }

    pub(crate) fn sample(admin: &SigningKey) -> Manifest {
        Manifest {
            format_version: FORMAT_VERSION,
            election_id: ElectionId::random().unwrap(),
            name: "Öğrenci temsilcisi seçimi".into(),
            candidates: vec![
                Candidate {
                    number: 1,
                    name: "Aday A".into(),
                    description: "".into(),
                    image: None,
                },
                Candidate {
                    number: 2,
                    name: "Aday B".into(),
                    description: "Bölüm temsilcisi".into(),
                    image: Some(ImageDigest::of(b"a picture")),
                },
            ],
            blank_vote: true,
            voter_criteria: VoterCriteria {
                min_age: 18,
                max_age: None,
                provinces: vec![6, 34],
            },
            schedule: Schedule {
                registration_cutoff: 1_800_000_000,
                preparation_start: 1_800_000_000,
                preparation_end: 1_800_086_400,
                voting_start: 1_800_086_400,
                voting_end: 1_800_172_800,
            },
            tree_depth: 10,
            proof_profile: ProofProfile::BabyBear4 { group_size: 32 },
            ethereum: EthereumSettings {
                profile: EthProfile::Anvil,
                chain_id: 31_337,
                contracts: vec![
                    NamedAddress {
                        name: "nullifier-registry".into(),
                        address: EthAddress([1; 20]),
                    },
                    NamedAddress {
                        name: "proof-registry".into(),
                        address: EthAddress([2; 20]),
                    },
                ],
                // Anvil's public test account #0.
                institution_address: "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266"
                    .parse()
                    .unwrap(),
            },
            arweave: ArweaveSettings {
                profile: ArweaveProfile::Arlocal,
                publisher: SolanaAddress([7; 32]),
            },
            keys: ManifestKeys {
                e_devlet: key(1).public_key().clone(),
                admin: admin.public_key().clone(),
                server: key(3).public_key().clone(),
            },
        }
    }

    #[test]
    fn sign_verify_and_round_trip() {
        let admin = key(2);
        let signed = sample(&admin).sign(&admin).unwrap();
        signed.verify(admin.public_key()).unwrap();

        let bin = signed.to_canonical_bytes().unwrap();
        let back = SignedManifest::from_canonical_bytes(&bin).unwrap();
        assert_eq!(back, signed);
        back.verify(admin.public_key()).unwrap();

        let json = serde_json::to_string(&signed).unwrap();
        let back: SignedManifest = serde_json::from_str(&json).unwrap();
        back.verify(admin.public_key()).unwrap();
        assert!(
            json.contains("\"institution_address\":\"0xf39fd6e51aad88f6f4ce6ab8827279cfffb92266\"")
        );
        assert!(json.contains("\"proof_profile\":{\"babybear4\":{\"group_size\":32}}"));

        // The BabyBear⁸ profile: no group size; signed, encoded and read back like any manifest.
        let mut bb8 = sample(&admin);
        bb8.proof_profile = ProofProfile::BabyBear8;
        let signed = bb8.sign(&admin).unwrap();
        assert!(
            serde_json::to_string(&signed.manifest)
                .unwrap()
                .contains("\"proof_profile\":\"babybear8\"")
        );
        let back =
            SignedManifest::from_canonical_bytes(&signed.to_canonical_bytes().unwrap()).unwrap();
        back.verify(admin.public_key()).unwrap();
        assert_eq!(back.manifest.proof_profile, ProofProfile::BabyBear8);
        assert_eq!(back.manifest.group_size(), None);
        assert_eq!(ProofProfile::BabyBear8.name(), "BabyBear⁸");
    }

    #[test]
    fn verification_failures() {
        let admin = key(2);
        let signed = sample(&admin).sign(&admin).unwrap();

        // A manifest that names a different admin key than the one the verifier trusts.
        assert_eq!(
            signed.verify(key(9).public_key()),
            Err(Error::ManifestSignature)
        );

        let mut changed = signed.clone();
        changed.manifest.candidates[1].name = "Aday C".into();
        assert_eq!(
            changed.verify(admin.public_key()),
            Err(Error::ManifestSignature)
        );

        // A picture cannot be added, replaced or taken away after the signature.
        for (candidate, image) in [
            (0, Some(ImageDigest::of(b"a picture"))),
            (1, Some(ImageDigest::of(b"another picture"))),
            (1, None),
        ] {
            let mut changed = signed.clone();
            changed.manifest.candidates[candidate].image = image;
            assert_eq!(
                changed.verify(admin.public_key()),
                Err(Error::ManifestSignature)
            );
        }

        let mut changed = signed.clone();
        changed.manifest.blank_vote = false;
        assert_eq!(
            changed.verify(admin.public_key()),
            Err(Error::ManifestSignature)
        );

        // Signed by someone else but naming that key as admin is fine for the signature, and is
        // caught by the trusted-key check.
        let mallory = key(5);
        let mut m = sample(&admin);
        m.keys.admin = mallory.public_key().clone();
        let forged = m.sign(&mallory).unwrap();
        assert_eq!(
            forged.verify(admin.public_key()),
            Err(Error::ManifestSignature)
        );

        assert!(sample(&admin).sign(&key(5)).is_err());
    }

    #[test]
    fn validation_rules() {
        let admin = key(2);
        let ok = sample(&admin);
        ok.validate().unwrap();
        let check = |f: &dyn Fn(&mut Manifest)| {
            let mut m = ok.clone();
            f(&mut m);
            m.validate()
        };
        for other in [0, 1, 2, 4] {
            assert!(check(&|m| m.format_version = other).is_err());
        }
        assert!(check(&|m| m.name = " ".into()).is_err());
        assert!(check(&|m| m.name = "a\u{0}b".into()).is_err());
        assert!(check(&|m| m.candidates[1].number = 3).is_err());
        assert!(check(&|m| m.candidates[1].name = "Aday A".into()).is_err());
        assert!(
            check(&|m| {
                m.candidates.truncate(1);
                m.blank_vote = false;
            })
            .is_err()
        );
        assert!(check(&|m| m.candidates.truncate(1)).is_ok()); // one candidate plus blank
        assert!(check(&|m| m.voter_criteria.max_age = Some(17)).is_err());
        assert!(check(&|m| m.voter_criteria.provinces = vec![34, 6]).is_err());
        assert!(check(&|m| m.voter_criteria.provinces = vec![82]).is_err());
        assert!(check(&|m| m.schedule.voting_end = m.schedule.voting_start).is_err());
        assert!(
            check(&|m| m.schedule.registration_cutoff = m.schedule.preparation_start + 1).is_err()
        );
        assert!(check(&|m| m.tree_depth = 0).is_err());
        assert!(check(&|m| m.tree_depth = 1).is_ok());
        assert!(check(&|m| m.tree_depth = 11).is_err());
        assert!(check(&|m| m.proof_profile = ProofProfile::BabyBear4 { group_size: 24 }).is_err());
        assert!(check(&|m| m.proof_profile = ProofProfile::BabyBear4 { group_size: 64 }).is_err());
        assert!(check(&|m| m.proof_profile = ProofProfile::BabyBear8).is_ok());
        assert!(check(&|m| m.ethereum.chain_id = 1).is_err());
        assert!(check(&|m| m.ethereum.contracts.reverse()).is_err());
        assert!(check(&|m| m.ethereum.contracts[0].name = "Proof Registry".into()).is_err());
        // A well-formed but unknown (misspelt) name is refused too.
        assert!(check(&|m| m.ethereum.contracts[1].name = "proof-registy".into()).is_err());
        assert!(
            check(&|m| m.ethereum.contracts.push(NamedAddress {
                name: contract::SSTORE2_STORE.into(),
                address: m.ethereum.institution_address,
            }))
            .is_ok()
        );
        assert!(check(&|m| m.keys.server = m.keys.admin.clone()).is_err());
        assert!(check(&|m| m.keys.server = m.keys.e_devlet.clone()).is_err());
    }

    #[test]
    fn votes() {
        let m = sample(&key(2));
        assert_eq!(m.choice_count(), 3);
        assert!(m.is_valid_vote(Vote(2)));
        assert!(!m.is_valid_vote(Vote(3)));
        assert_eq!(m.blank_vote_index(), Some(Vote(2)));
    }

    #[test]
    fn addresses() {
        // EIP-55 examples.
        for s in [
            "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed",
            "0xfB6916095ca1df60bB79Ce92cE3Ea74c37c5d359",
            "0xdbF03B407c01E7cD3CBea99509d93f8DDDC8C6FB",
        ] {
            let a: EthAddress = s.parse().unwrap();
            assert_eq!(a.to_checksummed(), s);
            assert_eq!(a.to_hex(), s.to_lowercase());
            assert_eq!(s.to_lowercase().parse::<EthAddress>().unwrap(), a);
        }
        assert!(
            "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAeD"
                .parse::<EthAddress>()
                .is_err()
        );
        assert!(
            "5aaeb6053f3e94c9b9a09f33669435e7ef1beaed"
                .parse::<EthAddress>()
                .is_err()
        );
        assert!("0x5aaeb6".parse::<EthAddress>().is_err());

        let sol = SolanaAddress([0xab; 32]);
        assert_eq!(sol.to_base58().parse::<SolanaAddress>().unwrap(), sol);
        // The system program: 32 zero bytes.
        assert_eq!(
            SolanaAddress([0; 32]).to_base58(),
            "11111111111111111111111111111111"
        );
        assert!("111".parse::<SolanaAddress>().is_err());
        assert!("0OIl".parse::<SolanaAddress>().is_err());
    }

    /// Formats 1 (no picture field) and 2 (a group size instead of the proof profile): their bytes are refused
    /// by their first byte, not misread.
    #[test]
    fn other_formats_are_refused_before_decoding() {
        let refused = Error::Codec("unsupported manifest format version");
        let admin = key(2);
        let signed = sample(&admin).sign(&admin).unwrap();
        let mut bin = signed.to_canonical_bytes().unwrap();
        assert_eq!(u16::from(bin[0]), FORMAT_VERSION);
        for other in [0, 1, 2, 4, 0x82] {
            bin[0] = other;
            assert_eq!(
                SignedManifest::from_canonical_bytes(&bin),
                Err(refused.clone())
            );
            assert_eq!(Manifest::from_canonical_bytes(&bin), Err(refused.clone()));
        }
        assert!(SignedManifest::from_canonical_bytes(&[]).is_err());
        // JSON has no position to go by; the rules of a valid manifest refuse it.
        let mut old = signed;
        old.manifest.format_version = 1;
        assert!(old.manifest.validate().is_err());
    }

    #[test]
    fn image_digests() {
        let d = ImageDigest::of(b"abc");
        let hex = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(d.to_hex(), hex);
        assert_eq!(hex.parse::<ImageDigest>().unwrap(), d);
        assert_eq!(serde_json::to_string(&d).unwrap(), format!("\"{hex}\""));
        assert!(hex[2..].parse::<ImageDigest>().is_err());
        assert!("xy".repeat(32).parse::<ImageDigest>().is_err());
    }

    #[test]
    fn non_canonical_bytes_are_rejected() {
        let admin = key(2);
        let mut bin = sample(&admin).to_canonical_bytes().unwrap();
        bin.push(0);
        assert!(Manifest::from_canonical_bytes(&bin).is_err());
    }
}
