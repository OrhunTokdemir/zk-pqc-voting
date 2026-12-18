// SPDX-License-Identifier: MIT OR Apache-2.0

//! Value derivations (task.md §3.3): the out-of-circuit reference implementation.
//!
//! N_e is derived from s, never from K: e-Devlet knows every K and could otherwise compute every
//! nullifier and link ballots to identities.
//!
//! `Debug` of [`Secret`], [`RegistrationKey`], [`Commitment`] and [`Nullifier`] prints no value, so a
//! stray `{:?}` cannot put them in a log.
//!
//! The BabyBear⁸ profile derives the same values with the wide suite ([`crate::poseidon2_wide`]) from the
//! same s: [`wide`] holds their types, [`Secret::registration_key_wide`], [`Secret::commitment_wide`] and
//! [`Secret::nullifier_wide`] compute them. The seed, its field elements and the recovery phrase are the same
//! in both profiles (docs/decisions.md, "Faz 11b").

use core::fmt;

use p3_field::PrimeCharacteristicRing;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::Error;
use crate::election::{ElectionId, Vote};
use crate::field::{DIGEST_LEN, Digest, F, WideDigest};
use crate::h2f::hash_to_field;
use crate::poseidon2::{
    commitment_input, eligibility_input, hash, nullifier_input, receipt_input, registration_input,
};
use crate::poseidon2_wide as p2w;

/// Length of the voter's seed.
pub const SECRET_LEN: usize = 32;
/// Field elements of s, in both suites (the narrow digest length; the wide suite pads s with zeros).
pub const SECRET_ELEMS: usize = 8;
const _: () = assert!(SECRET_ELEMS == DIGEST_LEN);
/// RFC 9380 domain-separation tag for s.
pub const SECRET_DST: &[u8] = b"ZK-PQC-VOTING-V1-SECRET";

/// The voter's secret s: a 32-byte seed kept on the device (random, or restored from a recovery
/// phrase). Zeroized on drop; never printed or serialized by this crate.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct Secret([u8; SECRET_LEN]);

impl Secret {
    pub fn random() -> Result<Self, Error> {
        let mut s = [0u8; SECRET_LEN];
        getrandom::fill(&mut s).map_err(|_| Error::Rng)?;
        Ok(Self(s))
    }

    pub fn from_bytes(bytes: [u8; SECRET_LEN]) -> Self {
        Self(bytes)
    }

    /// The seed, for encrypting it on the device. Handle with care.
    pub fn expose_bytes(&self) -> &[u8; SECRET_LEN] {
        &self.0
    }

    /// The 8 field elements of s: RFC 9380 hash_to_field (SHAKE256, L = 20).
    pub fn field(&self) -> SecretField {
        SecretField(
            hash_to_field::<SECRET_ELEMS>(&self.0, SECRET_DST).expect("fixed, valid parameters"),
        )
    }

    /// K = H(s ‖ 0⁷ ‖ REGISTRATION).
    pub fn registration_key(&self) -> RegistrationKey {
        RegistrationKey(hash(registration_input(self.field().elements())))
    }

    /// C_e = H(s ‖ election_id ‖ COMMITMENT).
    pub fn commitment(&self, election: &ElectionId) -> Commitment {
        Commitment(hash(commitment_input(
            self.field().elements(),
            election.elements(),
        )))
    }

    /// N_e = H(s ‖ election_id ‖ NULLIFIER).
    pub fn nullifier(&self, election: &ElectionId) -> Nullifier {
        Nullifier(hash(nullifier_input(
            self.field().elements(),
            election.elements(),
        )))
    }

    /// The BabyBear⁸ profile's K: H₃₂(s ‖ 0 ‖ REGISTRATION), with the wide suite.
    pub fn registration_key_wide(&self) -> wide::RegistrationKey {
        wide::RegistrationKey(p2w::hash(p2w::registration_input(self.field().elements())))
    }

    /// The BabyBear⁸ profile's C_e: H₃₂(s ‖ 0 ‖ election_id ‖ 0 ‖ COMMITMENT).
    pub fn commitment_wide(&self, election: &ElectionId) -> wide::Commitment {
        wide::Commitment(p2w::hash(p2w::commitment_input(
            self.field().elements(),
            election.elements(),
        )))
    }

    /// The BabyBear⁸ profile's N_e: H₃₂(s ‖ 0 ‖ election_id ‖ 0 ‖ NULLIFIER), from s, never from K.
    pub fn nullifier_wide(&self, election: &ElectionId) -> wide::Nullifier {
        wide::Nullifier(p2w::hash(p2w::nullifier_input(
            self.field().elements(),
            election.elements(),
        )))
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// s as field elements (the circuit witness). Overwritten with zeros on drop (best effort: field
/// elements cannot use `zeroize` directly).
pub struct SecretField([F; SECRET_ELEMS]);

impl SecretField {
    pub fn elements(&self) -> &[F; SECRET_ELEMS] {
        &self.0
    }
}

impl Drop for SecretField {
    fn drop(&mut self) {
        self.0 = [F::ZERO; SECRET_ELEMS];
        core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    }
}

impl fmt::Debug for SecretField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretField(..)")
    }
}

/// A newtype over a digest (`$digest`, of one suite), printed redacted if it is private.
macro_rules! digest_newtype {
    ($(#[$m:meta])* $name:ident, $digest:ty, redacted = $redacted:expr) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub $digest);

        impl $name {
            pub fn digest(&self) -> &$digest {
                &self.0
            }

            pub fn to_hex(&self) -> String {
                self.0.to_hex()
            }

            pub fn from_hex(s: &str) -> Result<Self, Error> {
                <$digest>::from_hex(s).map(Self)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                if $redacted {
                    f.write_str(concat!(stringify!($name), "(..)"))
                } else {
                    write!(f, concat!(stringify!($name), "({})"), self.0.to_hex())
                }
            }
        }
    };
}

digest_newtype!(
    /// K: registration key, the only value the device sends to e-Devlet at registration.
    RegistrationKey,
    Digest,
    redacted = true
);
digest_newtype!(
    /// Eligibility-tree leaf H(K ‖ election_id ‖ ELIGIBILITY); published.
    EligibilityLeaf,
    Digest,
    redacted = false
);
digest_newtype!(
    /// C_e: the voter's commitment for one election (voting-tree leaf).
    Commitment,
    Digest,
    redacted = true
);
digest_newtype!(
    /// N_e: the nullifier, one per voter and election.
    Nullifier,
    Digest,
    redacted = true
);

impl RegistrationKey {
    /// H(K ‖ election_id ‖ ELIGIBILITY).
    pub fn eligibility_leaf(&self, election: &ElectionId) -> EligibilityLeaf {
        EligibilityLeaf(hash(eligibility_input(&self.0, election.elements())))
    }

    /// Short fingerprint the voter compares on screen at registration: the first 8 bytes of K's
    /// encoding as four groups of four hex digits.
    pub fn fingerprint(&self) -> String {
        let h = hex::encode(&self.0.to_bytes()[..8]);
        format!("{} {} {} {}", &h[0..4], &h[4..8], &h[8..12], &h[12..16])
    }
}

/// Receipt-tree leaf published by the aggregate proof: H(N_e ‖ vote ‖ 0⁵ ‖ RECEIPT).
pub fn receipt_leaf(nullifier: &Nullifier, vote: Vote) -> Digest {
    hash(receipt_input(&nullifier.0, vote.0))
}

/// The BabyBear⁸ profile's values: the same roles as the narrow ones, 15-element digests of the wide suite.
/// Types of their own, so a value of one profile can never be used as the other's.
pub mod wide {
    use super::*;

    digest_newtype!(
        /// K of the BabyBear⁸ profile; sent to e-Devlet at registration next to the narrow K.
        RegistrationKey,
        WideDigest,
        redacted = true
    );
    digest_newtype!(
        /// Eligibility-tree leaf H₃₂(K ‖ election_id ‖ 0 ‖ ELIGIBILITY); published.
        EligibilityLeaf,
        WideDigest,
        redacted = false
    );
    digest_newtype!(
        /// C_e of the BabyBear⁸ profile (voting-tree leaf).
        Commitment,
        WideDigest,
        redacted = true
    );
    digest_newtype!(
        /// N_e of the BabyBear⁸ profile, one per voter and election.
        Nullifier,
        WideDigest,
        redacted = true
    );

    impl RegistrationKey {
        /// H₃₂(K ‖ election_id ‖ 0 ‖ ELIGIBILITY).
        pub fn eligibility_leaf(&self, election: &ElectionId) -> EligibilityLeaf {
            EligibilityLeaf(p2w::hash(p2w::eligibility_input(
                &self.0,
                election.elements(),
            )))
        }

        /// Short fingerprint, as [`super::RegistrationKey::fingerprint`]: the first 8 bytes of K's encoding.
        pub fn fingerprint(&self) -> String {
            let h = hex::encode(&self.0.to_bytes()[..8]);
            format!("{} {} {} {}", &h[0..4], &h[4..8], &h[8..12], &h[12..16])
        }
    }

    /// Receipt leaf of the BabyBear⁸ profile: H₃₂(N_e ‖ 0⁷ ‖ vote ‖ 0⁸ ‖ RECEIPT).
    pub fn receipt_leaf(nullifier: &Nullifier, vote: Vote) -> WideDigest {
        p2w::hash(p2w::receipt_input(&nullifier.0, vote.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::poseidon2::{Domain, EXT_LEN, tagged_input};

    fn fixed_secret() -> Secret {
        Secret::from_bytes(core::array::from_fn(|i| i as u8))
    }

    fn fixed_election() -> ElectionId {
        ElectionId(core::array::from_fn(|i| F::from_u32(1_000 + i as u32)))
    }

    // Pins every derivation for a fixed seed and election id. The circuits (phase 2) are tested
    // against these functions; a change here is a change of the protocol.
    #[test]
    fn pinned_values() {
        let s = fixed_secret();
        let e = fixed_election();
        let k = s.registration_key();
        let got = [
            k.to_hex(),
            k.eligibility_leaf(&e).to_hex(),
            s.commitment(&e).to_hex(),
            s.nullifier(&e).to_hex(),
            receipt_leaf(&s.nullifier(&e), Vote(1)).to_hex(),
        ];
        assert_eq!(got, PINNED);
    }

    const PINNED: [&str; 5] = [
        "8b00ac38a280d849af36cb0d3abb2257e8a5720438dd1f2e54b01e43b623c322",
        "ec483414b1a4a16cb69eff21bdb42c078df361378886fe08a28e66141bbb8a0b",
        "b548815b60201f0edf82db30c3f73a53ceca49671662cf23bd7b3c3bd0794448",
        "1432015bd47a164ed5bd7b7490abd749cc91373589646c0c3c8fae0c23614112",
        "7a625c532a9e4e5c87875663dbde7f5e1e949c65fd543b0c18d4e93e20f1ad4f",
    ];

    // Expected values computed independently with Python's hashlib.shake_256:
    // SHAKE256(seed ‖ I2OSP(160, 2) ‖ DST ‖ I2OSP(len(DST), 1)), 20-byte big-endian chunks mod p.
    #[test]
    fn secret_field_matches_independent_reference() {
        use p3_field::PrimeField32;
        let got = fixed_secret()
            .field()
            .elements()
            .map(|x| x.as_canonical_u32());
        assert_eq!(
            got,
            [
                60579933, 1215697746, 1050425154, 1821243680, 544893604, 1598947907, 132089507,
                1782963131
            ]
        );
    }

    // Pins the BabyBear⁸ profile's derivations for the same seed and election id (docs/decisions.md,
    // "Faz 11b"). The wide circuits are tested against these functions; a change here is a change of the
    // protocol.
    #[test]
    fn pinned_wide_values() {
        let s = fixed_secret();
        let e = fixed_election();
        let k = s.registration_key_wide();
        let got = [
            k.to_hex(),
            k.eligibility_leaf(&e).to_hex(),
            s.commitment_wide(&e).to_hex(),
            s.nullifier_wide(&e).to_hex(),
            wide::receipt_leaf(&s.nullifier_wide(&e), Vote(1)).to_hex(),
        ];
        assert_eq!(got, PINNED_WIDE);
    }

    const PINNED_WIDE: [&str; 5] = [
        "b69d83333e33b70ae3801d388b1ca509d860cb5354cab812bce43076e634415e9883a1167846bd6b00be3a240eeb284d22dde6516927f01de64a9b20",
        "a0d71f5e06053b15d0869530b0ad8b74cfb4d743099004719160f3037e21416800f2392e8cd1e86fc1ad2b6ccf680c405a4b253d65d1e62ce981fb11",
        "f5481308d091fd04d8b8fc64abe82547c48a0747926a8c378164fe21d1e3e26116335e0c12ffbc3a73651167d24bee4c3b13bc190ed7113b12e61e5b",
        "de1e1655d6d6193c05580d3be2ee2870b14f4b26bb487e201b131f07bbd7d00fc7c3b72c49bc612c9319f8168d84513f6154260680148b257da4e15b",
        "2f0f564e867220032e077164d5ad6b494733796b74cf676b98d2b5424a9468398d39f545d679cd0c30899a585e392d02e3404c12a3d1466f7649e12f",
    ];

    /// The two profiles' values for the same s and election share nothing, and the wide N_e is not
    /// computable from the wide K.
    #[test]
    fn wide_values_are_their_own() {
        let s = fixed_secret();
        let e = fixed_election();
        assert_ne!(
            &s.nullifier_wide(&e).0.to_bytes()[..32],
            &s.nullifier(&e).0.to_bytes()[..]
        );
        assert_ne!(
            &s.registration_key_wide().0.to_bytes()[..32],
            &s.registration_key().0.to_bytes()[..]
        );
        let k = s.registration_key_wide();
        let from_k = p2w::hash(crate::suite::tagged_input::<crate::suite::Wide>(
            &k.0.0,
            e.elements(),
            Domain::Nullifier,
        ));
        assert_ne!(s.nullifier_wide(&e).0, from_k);
        assert_eq!(
            format!(
                "{:?} {:?} {:?}",
                k,
                s.commitment_wide(&e),
                s.nullifier_wide(&e)
            ),
            "RegistrationKey(..) Commitment(..) Nullifier(..)"
        );
    }

    #[test]
    fn nullifier_comes_from_s_not_from_k() {
        let s = fixed_secret();
        let e = fixed_election();
        let k = s.registration_key();
        // What e-Devlet could compute from K alone, with the nullifier's layout and tag:
        let from_k = hash(tagged_input(&k.0.0, e.elements(), Domain::Nullifier));
        assert_ne!(s.nullifier(&e).0, from_k);
    }

    #[test]
    fn values_differ_across_elections_and_voters() {
        let s = fixed_secret();
        let t = Secret::from_bytes([0xee; 32]);
        let e1 = fixed_election();
        let mut e2 = e1;
        e2.0[EXT_LEN - 1] = F::from_u32(7);
        assert_ne!(s.nullifier(&e1), s.nullifier(&e2));
        assert_ne!(s.commitment(&e1), s.commitment(&e2));
        assert_ne!(s.nullifier(&e1), t.nullifier(&e1));
        assert_ne!(s.commitment(&e1).0, s.nullifier(&e1).0);
        assert_eq!(s.registration_key(), s.clone().registration_key());
        assert_ne!(
            receipt_leaf(&s.nullifier(&e1), Vote(0)),
            receipt_leaf(&s.nullifier(&e1), Vote(1))
        );
    }

    #[test]
    fn debug_output_hides_private_values() {
        let s = fixed_secret();
        let e = fixed_election();
        let printed = format!(
            "{:?} {:?} {:?} {:?} {:?}",
            s,
            s.field(),
            s.registration_key(),
            s.commitment(&e),
            s.nullifier(&e)
        );
        assert_eq!(
            printed,
            "Secret(..) SecretField(..) RegistrationKey(..) Commitment(..) Nullifier(..)"
        );
        for v in [
            s.registration_key().to_hex(),
            s.commitment(&e).to_hex(),
            s.nullifier(&e).to_hex(),
        ] {
            assert!(!printed.contains(&v[..16]));
        }
    }

    #[test]
    fn fingerprint_format() {
        let fp = fixed_secret().registration_key().fingerprint();
        assert_eq!(fp.len(), 19);
        assert_eq!(fp.split(' ').count(), 4);
    }
}
