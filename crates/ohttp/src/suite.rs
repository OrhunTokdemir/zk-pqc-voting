// SPDX-License-Identifier: MIT OR Apache-2.0

//! The HPKE algorithms this crate offers, with their registered identifiers (RFC 9180 §7 and
//! draft-ietf-hpke-pq-05 §8) and sizes.
//!
//! Production offers exactly one suite per key: X-Wing or ML-KEM-768, with HKDF-SHA256 and AES-256-GCM
//! (docs/decisions.md, "Faz 6", "KEM"). The classical X25519 KEM, AES-128-GCM and ChaCha20-Poly1305 exist
//! only in test builds: the RFC 9458 example uses them, and the RFC author's implementation pairs X-Wing
//! with AES-128-GCM only. They are compiled out of every real build, so no gateway or device can be made
//! to use them.

use hpke_rs_crypto::types::{AeadAlgorithm, KdfAlgorithm, KemAlgorithm};

/// Key encapsulation mechanism.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kem {
    /// X-Wing: ML-KEM-768 combined with X25519 (draft-connolly-cfrg-xwing-kem). Secure as long as either
    /// part is; X25519 is never relied upon alone (docs/decisions.md, "Faz 6", rule exception).
    XWing,
    /// ML-KEM-768 alone (FIPS 203; HPKE use per draft-ietf-hpke-pq).
    MlKem768,
    /// DHKEM(X25519, HKDF-SHA256): only for the RFC 9458 example in the tests.
    #[cfg(test)]
    X25519,
}

impl Kem {
    /// Every KEM a real build offers.
    pub const ALL: [Kem; 2] = [Kem::XWing, Kem::MlKem768];

    /// The HPKE KEM identifier.
    pub const fn id(self) -> u16 {
        match self {
            Kem::XWing => 0x647a,
            Kem::MlKem768 => 0x0041,
            #[cfg(test)]
            Kem::X25519 => 0x0020,
        }
    }

    /// The KEM with identifier `id`, if this build offers it.
    pub fn from_id(id: u16) -> Option<Self> {
        match id {
            0x647a => Some(Kem::XWing),
            0x0041 => Some(Kem::MlKem768),
            #[cfg(test)]
            0x0020 => Some(Kem::X25519),
            _ => None,
        }
    }

    /// Length of an encoded public key (`Npk`).
    pub const fn public_key_len(self) -> usize {
        match self {
            Kem::XWing => 1216,
            Kem::MlKem768 => 1184,
            #[cfg(test)]
            Kem::X25519 => 32,
        }
    }

    /// Length of the encapsulated key `enc` that travels in every request (`Nenc`).
    pub const fn enc_len(self) -> usize {
        match self {
            Kem::XWing => 1120,
            Kem::MlKem768 => 1088,
            #[cfg(test)]
            Kem::X25519 => 32,
        }
    }

    /// The name used in the configuration (`OHTTP_GATEWAY_KEM`).
    pub const fn name(self) -> &'static str {
        match self {
            Kem::XWing => "xwing",
            Kem::MlKem768 => "mlkem768",
            #[cfg(test)]
            Kem::X25519 => "x25519",
        }
    }

    /// The KEM called `name` in the configuration.
    pub fn from_name(name: &str) -> Option<Self> {
        Kem::ALL.into_iter().find(|k| k.name() == name)
    }

    /// The `hpke-rs` algorithm. X-Wing is `XWingDraft06`: its code point `0x647a` and the algorithm are
    /// those of the current draft (the changes since -06 are editorial; docs/decisions.md, S6.1).
    pub(crate) fn hpke(self) -> KemAlgorithm {
        match self {
            Kem::XWing => KemAlgorithm::XWingDraft06,
            Kem::MlKem768 => KemAlgorithm::MlKem768,
            #[cfg(test)]
            Kem::X25519 => KemAlgorithm::DhKem25519,
        }
    }
}

/// Key derivation function. Only HKDF-SHA256: RFC 9458 derives the response key with the KDF's Extract
/// and Expand steps, which the one-stage SHAKE KDFs of draft-ietf-hpke-pq do not have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kdf {
    HkdfSha256,
}

impl Kdf {
    pub const fn id(self) -> u16 {
        match self {
            Kdf::HkdfSha256 => 0x0001,
        }
    }

    pub fn from_id(id: u16) -> Option<Self> {
        match id {
            0x0001 => Some(Kdf::HkdfSha256),
            _ => None,
        }
    }

    pub(crate) fn hpke(self) -> KdfAlgorithm {
        match self {
            Kdf::HkdfSha256 => KdfAlgorithm::HkdfSha256,
        }
    }
}

/// Authenticated encryption.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Aead {
    /// AES-256-GCM, the project's symmetric cipher (CLAUDE.md §4).
    Aes256Gcm,
    /// Test builds only (RFC 9458 example, cross-test with the `ohttp` crate).
    #[cfg(test)]
    Aes128Gcm,
    /// Test builds only (listed in the RFC 9458 example's key configuration).
    #[cfg(test)]
    ChaCha20Poly1305,
}

impl Aead {
    pub const fn id(self) -> u16 {
        match self {
            Aead::Aes256Gcm => 0x0002,
            #[cfg(test)]
            Aead::Aes128Gcm => 0x0001,
            #[cfg(test)]
            Aead::ChaCha20Poly1305 => 0x0003,
        }
    }

    pub fn from_id(id: u16) -> Option<Self> {
        match id {
            0x0002 => Some(Aead::Aes256Gcm),
            #[cfg(test)]
            0x0001 => Some(Aead::Aes128Gcm),
            #[cfg(test)]
            0x0003 => Some(Aead::ChaCha20Poly1305),
            _ => None,
        }
    }

    /// Key length (`Nk`).
    pub const fn key_len(self) -> usize {
        match self {
            Aead::Aes256Gcm => 32,
            #[cfg(test)]
            Aead::Aes128Gcm => 16,
            #[cfg(test)]
            Aead::ChaCha20Poly1305 => 32,
        }
    }

    /// Nonce length (`Nn`); 12 bytes for all three.
    pub const fn nonce_len(self) -> usize {
        12
    }

    /// Authentication tag length (`Nt`); 16 bytes for all three.
    pub const fn tag_len(self) -> usize {
        16
    }

    pub(crate) fn hpke(self) -> AeadAlgorithm {
        match self {
            Aead::Aes256Gcm => AeadAlgorithm::Aes256Gcm,
            #[cfg(test)]
            Aead::Aes128Gcm => AeadAlgorithm::Aes128Gcm,
            #[cfg(test)]
            Aead::ChaCha20Poly1305 => AeadAlgorithm::ChaCha20Poly1305,
        }
    }
}

/// A KDF and AEAD pair, as listed in a key configuration and named in a request header.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SymmetricSuite {
    pub kdf: Kdf,
    pub aead: Aead,
}

impl SymmetricSuite {
    /// The only suite a real gateway offers: HKDF-SHA256 with AES-256-GCM.
    pub const DEFAULT: SymmetricSuite = SymmetricSuite {
        kdf: Kdf::HkdfSha256,
        aead: Aead::Aes256Gcm,
    };

    /// The suite with these identifiers, if this build offers both.
    pub fn from_ids(kdf: u16, aead: u16) -> Option<Self> {
        Some(Self {
            kdf: Kdf::from_id(kdf)?,
            aead: Aead::from_id(aead)?,
        })
    }

    /// Length of the response nonce and of the secret exported for the response:
    /// `max(Nn, Nk)` (RFC 9458 §4.4).
    pub const fn response_nonce_len(self) -> usize {
        let (n, k) = (self.aead.nonce_len(), self.aead.key_len());
        if n > k { n } else { k }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_round_trip_and_unknown_ones_are_refused() {
        for kem in Kem::ALL {
            assert_eq!(Kem::from_id(kem.id()), Some(kem));
            assert_eq!(Kem::from_name(kem.name()), Some(kem));
        }
        // Registered values (draft-ietf-hpke-pq-05 §8).
        assert_eq!(Kem::XWing.id(), 0x647a);
        assert_eq!(Kem::MlKem768.id(), 0x0041);
        // ML-KEM-1024 and P-256 are real HPKE KEMs, but not offered here.
        assert_eq!(Kem::from_id(0x0042), None);
        assert_eq!(Kem::from_id(0x0010), None);
        // The test-only X25519 KEM has no configuration name: a gateway can never be set to it.
        assert_eq!(Kem::from_name("x25519"), None);
        assert_eq!(Kdf::from_id(0x0002), None, "HKDF-SHA384 is not offered");
        assert_eq!(
            SymmetricSuite::from_ids(1, 2),
            Some(SymmetricSuite::DEFAULT)
        );
    }

    #[test]
    fn sizes_match_the_drafts() {
        // X-Wing: draft-connolly-cfrg-xwing-kem §5.1; ML-KEM-768: FIPS 203 (draft-ietf-hpke-pq §8.1).
        assert_eq!(
            (Kem::XWing.public_key_len(), Kem::XWing.enc_len()),
            (1216, 1120)
        );
        assert_eq!(
            (Kem::MlKem768.public_key_len(), Kem::MlKem768.enc_len()),
            (1184, 1088)
        );
        // AES-256-GCM: max(Nn = 12, Nk = 32).
        assert_eq!(SymmetricSuite::DEFAULT.response_nonce_len(), 32);
    }
}
