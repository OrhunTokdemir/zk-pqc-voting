// SPDX-License-Identifier: MIT OR Apache-2.0

//! Value derivations (task.md §3.3): the out-of-circuit reference implementation.
//!
//! N_e is derived from s, never from K: e-Devlet knows every K and could otherwise compute every
//! nullifier and link ballots to identities.
//!
//! `Debug` of [`Secret`], [`RegistrationKey`], [`Commitment`] and [`Nullifier`] prints no value, so a
//! stray `{:?}` cannot put them in a log.

use core::fmt;

use p3_field::PrimeCharacteristicRing;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::Error;
use crate::election::{ElectionId, Vote};
use crate::field::{DIGEST_LEN, Digest, F};
use crate::h2f::hash_to_field;
use crate::poseidon2::{
    commitment_input, eligibility_input, hash, nullifier_input, receipt_input, registration_input,
};

/// Length of the voter's seed.
pub const SECRET_LEN: usize = 32;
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
            hash_to_field::<DIGEST_LEN>(&self.0, SECRET_DST).expect("fixed, valid parameters"),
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
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// s as field elements (the circuit witness). Overwritten with zeros on drop (best effort: field
/// elements cannot use `zeroize` directly).
pub struct SecretField([F; DIGEST_LEN]);

impl SecretField {
    pub fn elements(&self) -> &[F; DIGEST_LEN] {
        &self.0
    }
}

impl Drop for SecretField {
    fn drop(&mut self) {
        self.0 = [F::ZERO; DIGEST_LEN];
        core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
    }
}

impl fmt::Debug for SecretField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretField(..)")
    }
}

macro_rules! digest_newtype {
    ($(#[$m:meta])* $name:ident, redacted = $redacted:expr) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Digest);

        impl $name {
            pub fn digest(&self) -> &Digest {
                &self.0
            }

            pub fn to_hex(&self) -> String {
                self.0.to_hex()
            }

            pub fn from_hex(s: &str) -> Result<Self, Error> {
                Digest::from_hex(s).map(Self)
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
    redacted = true
);
digest_newtype!(
    /// Eligibility-tree leaf H(K ‖ election_id ‖ ELIGIBILITY); published.
    EligibilityLeaf,
    redacted = false
);
digest_newtype!(
    /// C_e: the voter's commitment for one election (voting-tree leaf).
    Commitment,
    redacted = true
);
digest_newtype!(
    /// N_e: the nullifier, one per voter and election.
    Nullifier,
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
