// SPDX-License-Identifier: MIT OR Apache-2.0

//! The encrypted record the browser stores (IndexedDB): local format, version 3 (docs/decisions.md, "Cihazın
//! yerel kaydı, sürüm 3"). Inside are manifests of format 3, and each election's permit and receipt are tagged
//! with its proof profile (BabyBear⁴ or BabyBear⁸). An older record is refused with its own error
//! ([`Error::OldRecord`]): the voter restores from the 24 words, which give s back, and the device finds its
//! receipts again by N_e.
//!
//! ```text
//! Record (canonical postcard) = Header { version, memory_kib, iterations, parallelism, salt[16] }
//!                               ‖ nonce[12] ‖ ciphertext (AES-256-GCM, 16-byte tag at the end)
//! key = Argon2id(PIN, salt; memory_kib, iterations, parallelism)
//! aad = "zk-pqc-voting/voter-device-record" ‖ Header
//! ```
//!
//! There is one record, holding everything: s, the registration, and every election with its vote and
//! receipt. So nothing outside it tells how many elections the device knows, one part cannot be put back
//! to an older state on its own, and a PIN change replaces everything at once. Each save draws a new
//! nonce; the salt (and so the key) changes when the PIN does.
//!
//! This module holds the format and the key derivation; the cipher itself is WebCrypto's (`webcrypto`).

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;
use zkv_core::codec::{from_canonical_bytes, to_canonical_bytes};
use zkv_pq_crypto::kdf::{Argon2Params, KEY_LEN, derive_key};

use crate::error::{Error, Result};
use crate::pin;

/// Format version of the record: 1 (Faz 9), 2 (manifest format 2, Faz 10), 3 (profile-tagged permits and
/// receipts, Faz 11b).
pub const VERSION: u16 = 3;
pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 12;
/// GCM's authentication tag, at the end of the ciphertext.
pub const TAG_LEN: usize = 16;

const DOMAIN: &[u8] = b"zk-pqc-voting/voter-device-record";
/// Most memory and passes a stored record may ask for: an altered record must not freeze the browser.
const MAX_MEMORY_KIB: u32 = 1024 * 1024;
const MAX_ITERATIONS: u32 = 16;
const MAX_PARALLELISM: u32 = 4;

/// How the key is made from the PIN. Authenticated with the ciphertext.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    version: u16,
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
    salt: [u8; SALT_LEN],
}

impl Header {
    /// For a new PIN: the current cost and a fresh salt.
    pub fn new() -> Result<Self> {
        let cost = pin::params();
        Ok(Self {
            version: VERSION,
            memory_kib: cost.memory_kib(),
            iterations: cost.iterations(),
            parallelism: cost.parallelism(),
            salt: random()?,
        })
    }

    /// The AES-256 key of `pin` under this header (one Argon2id run). Parameters below the OWASP minimum
    /// are refused: an altered record must not make the next save weak.
    pub fn key(&self, pin: &str) -> Result<Zeroizing<[u8; KEY_LEN]>> {
        if self.memory_kib > MAX_MEMORY_KIB
            || self.iterations > MAX_ITERATIONS
            || self.parallelism > MAX_PARALLELISM
        {
            return Err(Error::BadRecord);
        }
        let cost = Argon2Params::new(self.memory_kib, self.iterations, self.parallelism)
            .map_err(|_| Error::BadRecord)?;
        derive_key(&cost, pin.as_bytes(), &self.salt).map_err(|_| Error::Crypto)
    }

    /// What the cipher authenticates besides the ciphertext: what the record is, and this header.
    pub fn aad(&self) -> Result<Vec<u8>> {
        let mut aad = DOMAIN.to_vec();
        aad.extend(to_canonical_bytes(self).map_err(|_| Error::BadRecord)?);
        Ok(aad)
    }
}

/// The stored record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub header: Header,
    pub nonce: [u8; NONCE_LEN],
    pub ciphertext: Vec<u8>,
}

impl Record {
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        to_canonical_bytes(self).map_err(|_| Error::BadRecord)
    }

    /// The stored record: of this version, or [`Error::OldRecord`] for an older one (its header has the same
    /// layout in every version, so the version is read before anything else is believed).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let record: Self = from_canonical_bytes(bytes).map_err(|_| Error::BadRecord)?;
        if (1..VERSION).contains(&record.header.version) {
            return Err(Error::OldRecord);
        }
        if record.header.version != VERSION || record.ciphertext.len() < TAG_LEN {
            return Err(Error::BadRecord);
        }
        Ok(record)
    }
}

/// Random bytes from the system generator (the browser's `crypto.getRandomValues`).
pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|_| Error::Crypto)?;
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> Record {
        Record {
            header: Header::new().unwrap(),
            nonce: random().unwrap(),
            ciphertext: vec![7; 40],
        }
    }

    #[test]
    fn records_round_trip_and_other_bytes_are_refused() {
        let r = record();
        let bytes = r.to_bytes().unwrap();
        assert_eq!(Record::from_bytes(&bytes).unwrap(), r);
        for bad in [
            &[][..],
            &bytes[..bytes.len() - 1],
            &[bytes.as_slice(), &[0]].concat(),
        ] {
            assert_eq!(Record::from_bytes(bad), Err(Error::BadRecord));
        }
        // A later version (or none), or a ciphertext too short to carry a tag.
        for version in [VERSION + 1, 0] {
            let mut other = r.clone();
            other.header.version = version;
            assert_eq!(
                Record::from_bytes(&other.to_bytes().unwrap()),
                Err(Error::BadRecord)
            );
        }
        // An older version has its own error: the voter is told to restore, not that the record is damaged.
        for version in 1..VERSION {
            let mut old = r.clone();
            old.header.version = version;
            assert_eq!(
                Record::from_bytes(&old.to_bytes().unwrap()),
                Err(Error::OldRecord)
            );
        }
        let mut short = r;
        short.ciphertext.truncate(TAG_LEN - 1);
        assert_eq!(
            Record::from_bytes(&short.to_bytes().unwrap()),
            Err(Error::BadRecord)
        );
    }

    #[test]
    fn the_key_depends_on_pin_salt_and_cost_and_weak_costs_are_refused() {
        // The smallest allowed cost keeps this test fast.
        let cheap = Header {
            version: VERSION,
            memory_kib: 19_456,
            iterations: 2,
            parallelism: 1,
            salt: [1; SALT_LEN],
        };
        let key = cheap.key("28461937").unwrap();
        assert_eq!(*key, *cheap.key("28461937").unwrap());
        assert_ne!(*key, *cheap.key("28461938").unwrap());
        let salted = Header {
            salt: [2; SALT_LEN],
            ..cheap.clone()
        };
        assert_ne!(*key, *salted.key("28461937").unwrap());
        let harder = Header {
            iterations: 3,
            ..cheap.clone()
        };
        assert_ne!(*key, *harder.key("28461937").unwrap());
        for bad in [
            Header {
                memory_kib: 1024,
                ..cheap.clone()
            },
            Header {
                iterations: 1,
                ..cheap.clone()
            },
            Header {
                memory_kib: 4 << 20,
                ..cheap.clone()
            },
            Header {
                iterations: 1_000,
                ..cheap.clone()
            },
        ] {
            assert_eq!(bad.key("28461937").err(), Some(Error::BadRecord));
        }
    }

    #[test]
    fn the_header_is_authenticated_and_fresh() {
        let (a, b) = (Header::new().unwrap(), Header::new().unwrap());
        assert_ne!(a.salt, b.salt);
        assert_ne!(a.aad().unwrap(), b.aad().unwrap());
        assert!(a.aad().unwrap().starts_with(DOMAIN));
    }
}
