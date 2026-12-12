// SPDX-License-Identifier: MIT OR Apache-2.0

//! The gateway's key configuration (RFC 9458 §3):
//!
//! ```text
//! Key Config {
//!   Key Identifier (8),
//!   HPKE KEM ID (16),
//!   HPKE Public Key (Npk * 8),
//!   HPKE Symmetric Algorithms Length (16) = 4 * n, n >= 1,
//!   HPKE Symmetric Algorithms { KDF ID (16), AEAD ID (16) } ...,
//! }
//! ```
//!
//! and the list of them served as `application/ohttp-keys` (RFC 9458 §3.2): each configuration preceded by
//! its length in two bytes. All integers are big-endian.
//!
//! The list is what the administration signs (`zkv_core::statement::OhttpKeys`), so decoding is strict:
//! the bytes must be exactly one encoding of known algorithms, with nothing left over. A list this crate
//! cannot use entirely is refused rather than partly used.

use crate::suite::{Kem, SymmetricSuite};
use crate::{Error, Result};

/// One gateway key and the symmetric suites it accepts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyConfig {
    /// Names the key in each request header, so the gateway knows which private key to use.
    pub key_id: u8,
    pub kem: Kem,
    /// The KEM public key, exactly `kem.public_key_len()` bytes.
    pub public_key: Vec<u8>,
    /// At least one suite, no duplicates.
    pub suites: Vec<SymmetricSuite>,
}

impl KeyConfig {
    /// A configuration, after checking the key length and the suite list.
    pub fn new(
        key_id: u8,
        kem: Kem,
        public_key: Vec<u8>,
        suites: Vec<SymmetricSuite>,
    ) -> Result<Self> {
        if public_key.len() != kem.public_key_len() || suites.is_empty() {
            return Err(Error::Malformed);
        }
        for (i, s) in suites.iter().enumerate() {
            if suites[..i].contains(s) {
                return Err(Error::Malformed);
            }
        }
        Ok(Self {
            key_id,
            kem,
            public_key,
            suites,
        })
    }

    /// Whether requests may use `suite` with this key.
    pub fn supports(&self, suite: SymmetricSuite) -> bool {
        self.suites.contains(&suite)
    }

    /// The RFC 9458 §3 encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(5 + self.public_key.len() + 4 * self.suites.len());
        out.push(self.key_id);
        out.extend_from_slice(&self.kem.id().to_be_bytes());
        out.extend_from_slice(&self.public_key);
        // At most a handful of suites exist, so the length always fits in two bytes.
        let suites_len = u16::try_from(4 * self.suites.len()).unwrap_or(u16::MAX);
        out.extend_from_slice(&suites_len.to_be_bytes());
        for s in &self.suites {
            out.extend_from_slice(&s.kdf.id().to_be_bytes());
            out.extend_from_slice(&s.aead.id().to_be_bytes());
        }
        out
    }

    /// Decodes exactly one configuration; trailing bytes are refused.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader(bytes);
        let config = Self::read(&mut r)?;
        if !r.0.is_empty() {
            return Err(Error::Malformed);
        }
        Ok(config)
    }

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let key_id = r.u8()?;
        let kem = Kem::from_id(r.u16()?).ok_or(Error::Unsupported)?;
        let public_key = r.take(kem.public_key_len())?.to_vec();
        let suites_len = usize::from(r.u16()?);
        if suites_len == 0 || suites_len % 4 != 0 {
            return Err(Error::Malformed);
        }
        let mut suites = Vec::with_capacity(suites_len / 4);
        for _ in 0..suites_len / 4 {
            let (kdf, aead) = (r.u16()?, r.u16()?);
            suites.push(SymmetricSuite::from_ids(kdf, aead).ok_or(Error::Unsupported)?);
        }
        Self::new(key_id, kem, public_key, suites)
    }
}

/// The `application/ohttp-keys` encoding of `configs` (RFC 9458 §3.2).
pub fn encode_list(configs: &[KeyConfig]) -> Vec<u8> {
    let mut out = Vec::new();
    for c in configs {
        let one = c.encode();
        // One configuration is at most a few kilobytes (the largest public key is 1,216 bytes).
        let len = u16::try_from(one.len()).unwrap_or(u16::MAX);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&one);
    }
    out
}

/// Decodes an `application/ohttp-keys` list: at least one configuration, each exactly as long as its
/// length prefix says, nothing left over, no key identifier twice.
pub fn decode_list(bytes: &[u8]) -> Result<Vec<KeyConfig>> {
    let mut r = Reader(bytes);
    let mut configs: Vec<KeyConfig> = Vec::new();
    while !r.0.is_empty() {
        let len = usize::from(r.u16()?);
        let config = KeyConfig::decode(r.take(len)?)?;
        if configs.iter().any(|c| c.key_id == config.key_id) {
            return Err(Error::Malformed);
        }
        configs.push(config);
    }
    if configs.is_empty() {
        return Err(Error::Malformed);
    }
    Ok(configs)
}

/// A cursor over the input that fails instead of reading past its end.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.0.len() < n {
            return Err(Error::Malformed);
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xwing_config(key_id: u8) -> KeyConfig {
        KeyConfig::new(
            key_id,
            Kem::XWing,
            vec![7; Kem::XWing.public_key_len()],
            vec![SymmetricSuite::DEFAULT],
        )
        .unwrap()
    }

    #[test]
    fn config_and_list_round_trip() {
        let c = xwing_config(1);
        let bytes = c.encode();
        // key id 1 B, KEM id 2 B, public key, suite length 2 B, one suite 4 B.
        assert_eq!(bytes.len(), 1 + 2 + 1216 + 2 + 4);
        assert_eq!(&bytes[..3], &[1, 0x64, 0x7a]);
        assert_eq!(KeyConfig::decode(&bytes).unwrap(), c);

        let mlkem = KeyConfig::new(
            2,
            Kem::MlKem768,
            vec![9; 1184],
            vec![SymmetricSuite::DEFAULT],
        )
        .unwrap();
        let list = encode_list(&[c.clone(), mlkem.clone()]);
        assert_eq!(decode_list(&list).unwrap(), vec![c, mlkem]);
    }

    #[test]
    fn strict_decoding() {
        let bytes = xwing_config(1).encode();
        // Every truncation and any trailing byte is refused.
        for n in 0..bytes.len() {
            assert!(KeyConfig::decode(&bytes[..n]).is_err(), "truncated at {n}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert_eq!(KeyConfig::decode(&longer), Err(Error::Malformed));
        // An unknown KEM (ML-KEM-1024) or AEAD (AES-128-GCM outside the tests is unknown; here use 0x0004).
        let mut kem = bytes.clone();
        kem[1..3].copy_from_slice(&0x0042u16.to_be_bytes());
        assert_eq!(KeyConfig::decode(&kem), Err(Error::Unsupported));
        let mut aead = bytes.clone();
        let n = aead.len();
        aead[n - 2..].copy_from_slice(&0x0004u16.to_be_bytes());
        assert_eq!(KeyConfig::decode(&aead), Err(Error::Unsupported));
        // A suite length that is zero or not a multiple of four.
        let mut zero = bytes.clone();
        zero.truncate(n - 6);
        zero.extend_from_slice(&[0, 0]);
        assert_eq!(KeyConfig::decode(&zero), Err(Error::Malformed));
        // A public key of the wrong length cannot even be built.
        assert!(
            KeyConfig::new(1, Kem::XWing, vec![0; 1184], vec![SymmetricSuite::DEFAULT]).is_err()
        );
        // The same suite twice.
        assert!(
            KeyConfig::new(
                1,
                Kem::XWing,
                vec![0; 1216],
                vec![SymmetricSuite::DEFAULT, SymmetricSuite::DEFAULT]
            )
            .is_err()
        );
    }

    #[test]
    fn list_rules() {
        assert_eq!(decode_list(&[]), Err(Error::Malformed), "an empty list");
        // The same key id twice.
        let twice = encode_list(&[xwing_config(1), xwing_config(1)]);
        assert_eq!(decode_list(&twice), Err(Error::Malformed));
        // A length prefix one too long or too short.
        let mut list = encode_list(&[xwing_config(1)]);
        let len = u16::from_be_bytes([list[0], list[1]]);
        list[..2].copy_from_slice(&(len + 1).to_be_bytes());
        assert!(decode_list(&list).is_err());
        list[..2].copy_from_slice(&(len - 1).to_be_bytes());
        assert!(decode_list(&list).is_err());
    }
}
