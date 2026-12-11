// SPDX-License-Identifier: MIT OR Apache-2.0

//! Election identifier and vote.

use core::fmt;

use serde::{Deserialize, Serialize};

use crate::Error;
use crate::field::{F, felt_array, random_felt};
use crate::poseidon2::EXT_LEN;

felt_array!(
    /// Election identifier: 7 random BabyBear elements (~217 bits), used directly as a circuit
    /// input. Canonical encoding: 28 bytes (7 × little-endian `u32`, each `< p`); text formats use
    /// 56 hex characters, e.g. in the verifier link `…/verify#e=<id>&n=<N_e>`.
    ///
    /// The id is public; what matters is that elections never share one. Random generation makes a
    /// repeat negligible, and the encoding is one-to-one, so no two encodings map to one id.
    ElectionId,
    7,
    28,
    "election id"
);

const _: () = assert!(ElectionId::LEN == EXT_LEN);

impl ElectionId {
    /// A fresh random id (each element uniform in the field).
    pub fn random() -> Result<Self, Error> {
        let mut v = [F::new(0); EXT_LEN];
        for x in &mut v {
            *x = random_felt()?;
        }
        Ok(Self(v))
    }
}

impl fmt::Debug for ElectionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ElectionId({})", self.to_hex())
    }
}

impl fmt::Display for ElectionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// A vote: index into the manifest's choices (candidates in order, then the blank vote if the
/// manifest allows it). Validity is checked against the manifest ([`crate::manifest::Manifest::is_valid_vote`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Vote(pub u32);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::P;

    #[test]
    fn random_ids_are_canonical_and_distinct() {
        let a = ElectionId::random().unwrap();
        let b = ElectionId::random().unwrap();
        assert_ne!(a, b);
        assert_eq!(ElectionId::from_bytes(&a.to_bytes()).unwrap(), a);
        assert_eq!(a.to_hex().len(), 56);
        assert_eq!(a.to_string().parse::<ElectionId>().unwrap(), a);
    }

    #[test]
    fn rejects_non_canonical_and_wrong_length() {
        let mut bytes = ElectionId::random().unwrap().to_bytes();
        bytes[24..28].copy_from_slice(&P.to_le_bytes());
        assert_eq!(
            ElectionId::from_bytes(&bytes),
            Err(Error::NonCanonical {
                what: "election id",
                index: 6
            })
        );
        assert!(matches!(
            ElectionId::from_bytes(&[0u8; 32]),
            Err(Error::Length { expected: 28, .. })
        ));
        assert!(serde_json::from_str::<ElectionId>(&format!("\"{}\"", "00".repeat(32))).is_err());
    }

    #[test]
    fn serde_formats() {
        let id = ElectionId::random().unwrap();
        assert_eq!(postcard::to_allocvec(&id).unwrap(), id.to_bytes());
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(serde_json::from_str::<ElectionId>(&json).unwrap(), id);
        assert_eq!(serde_json::to_string(&Vote(2)).unwrap(), "2");
    }
}
