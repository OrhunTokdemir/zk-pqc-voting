// SPDX-License-Identifier: MIT OR Apache-2.0

//! BabyBear field elements and fixed-length arrays of them.
//!
//! Wire format of an array of `n` elements: `4n` bytes, each element as a little-endian `u32` in
//! canonical form (`< p`); any other value is rejected. Text formats (JSON) use lowercase hex of
//! those bytes.

use core::fmt;

use p3_field::{PrimeCharacteristicRing, PrimeField32};

use crate::Error;

/// The BabyBear field, p = 2^31 − 2^27 + 1.
pub type F = p3_baby_bear::BabyBear;

/// The BabyBear modulus.
pub const P: u32 = <F as PrimeField32>::ORDER_U32;
const _: () = assert!(P == 0x7800_0001);

/// Elements in a digest: ~248 bits.
pub const DIGEST_LEN: usize = 8;

/// `Some(element)` if `u < p`.
pub fn felt_from_canonical(u: u32) -> Option<F> {
    (u < P).then(|| F::from_u32(u))
}

/// Uniformly random field element (rejection sampling on 31-bit values).
pub(crate) fn random_felt() -> Result<F, Error> {
    loop {
        let mut b = [0u8; 4];
        getrandom::fill(&mut b).map_err(|_| Error::Rng)?;
        if let Some(x) = felt_from_canonical(u32::from_le_bytes(b) & 0x7fff_ffff) {
            return Ok(x);
        }
    }
}

pub(crate) fn felts_to_bytes(felts: &[F], out: &mut [u8]) {
    debug_assert_eq!(out.len(), 4 * felts.len());
    for (x, chunk) in felts.iter().zip(out.as_chunks_mut::<4>().0) {
        *chunk = x.as_canonical_u32().to_le_bytes();
    }
}

pub(crate) fn felts_from_bytes(
    bytes: &[u8],
    out: &mut [F],
    what: &'static str,
) -> Result<(), Error> {
    if bytes.len() != 4 * out.len() {
        return Err(Error::Length {
            what,
            expected: 4 * out.len(),
            got: bytes.len(),
        });
    }
    for (i, (chunk, x)) in bytes
        .as_chunks::<4>()
        .0
        .iter()
        .zip(out.iter_mut())
        .enumerate()
    {
        let u = u32::from_le_bytes(*chunk);
        *x = felt_from_canonical(u).ok_or(Error::NonCanonical { what, index: i })?;
    }
    Ok(())
}

/// Defines a `Copy` newtype over `[F; N]` with the canonical byte/hex encoding and serde support.
macro_rules! felt_array {
    ($(#[$m:meta])* $name:ident, $n:expr, $bytes:expr, $what:literal) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name(pub [$crate::field::F; $n]);

        impl $name {
            /// Number of field elements.
            pub const LEN: usize = $n;
            /// Encoded length in bytes.
            pub const BYTES: usize = $bytes;

            pub fn elements(&self) -> &[$crate::field::F; $n] {
                &self.0
            }

            pub fn to_bytes(&self) -> [u8; $bytes] {
                let mut out = [0u8; $bytes];
                $crate::field::felts_to_bytes(&self.0, &mut out);
                out
            }

            pub fn from_bytes(bytes: &[u8]) -> Result<Self, $crate::Error> {
                let mut v = [<$crate::field::F as p3_field::PrimeCharacteristicRing>::ZERO; $n];
                $crate::field::felts_from_bytes(bytes, &mut v, $what)?;
                Ok(Self(v))
            }

            pub fn to_hex(&self) -> String {
                hex::encode(self.to_bytes())
            }

            /// Lowercase hex only: the text form is canonical, so one value has exactly one spelling
            /// (an uppercase variant of a valid request is refused, not silently accepted).
            pub fn from_hex(s: &str) -> Result<Self, $crate::Error> {
                if s.bytes().any(|b| b.is_ascii_uppercase()) {
                    return Err($crate::Error::Hex { what: $what });
                }
                let bytes = hex::decode(s).map_err(|_| $crate::Error::Hex { what: $what })?;
                Self::from_bytes(&bytes)
            }

            /// Canonical `u32` values, the order used for sorting.
            pub fn to_u32s(&self) -> [u32; $n] {
                self.0.map(|x| p3_field::PrimeField32::as_canonical_u32(&x))
            }
        }

        impl PartialOrd for $name {
            fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }

        impl Ord for $name {
            fn cmp(&self, other: &Self) -> core::cmp::Ordering {
                self.to_u32s().cmp(&other.to_u32s())
            }
        }

        impl core::str::FromStr for $name {
            type Err = $crate::Error;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Self::from_hex(s)
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                if s.is_human_readable() {
                    s.serialize_str(&self.to_hex())
                } else {
                    serde::Serialize::serialize(&self.to_bytes(), s)
                }
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                use serde::de::Error as _;
                if d.is_human_readable() {
                    let s = <String as serde::Deserialize>::deserialize(d)?;
                    Self::from_hex(&s).map_err(D::Error::custom)
                } else {
                    let b = <[u8; $bytes] as serde::Deserialize>::deserialize(d)?;
                    Self::from_bytes(&b).map_err(D::Error::custom)
                }
            }
        }
    };
}
pub(crate) use felt_array;

felt_array!(
    /// Poseidon2 output: 8 BabyBear elements (~248 bits; collision ~124 bits classical).
    Digest,
    8,
    32,
    "digest"
);

impl Digest {
    pub const ZERO: Self = Self([F::ZERO; DIGEST_LEN]);
}

impl fmt::Debug for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Digest({})", self.to_hex())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_encoding() {
        let d = Digest(core::array::from_fn(|i| F::from_u32(i as u32 * 1000 + 1)));
        let bytes = d.to_bytes();
        assert_eq!(&bytes[..4], &1u32.to_le_bytes());
        assert_eq!(Digest::from_bytes(&bytes).unwrap(), d);
        assert_eq!(d.to_hex().parse::<Digest>().unwrap(), d);

        let mut bad = bytes;
        bad[4..8].copy_from_slice(&P.to_le_bytes()); // p itself is not canonical
        assert_eq!(
            Digest::from_bytes(&bad),
            Err(Error::NonCanonical {
                what: "digest",
                index: 1
            })
        );
        assert!(matches!(
            Digest::from_bytes(&bytes[..31]),
            Err(Error::Length { .. })
        ));
        assert!(Digest::from_hex("zz").is_err());
        // Canonical text: the uppercase spelling of a valid digest is refused.
        // Bytes 0x0a: every element is canonical and the hex text contains letters.
        let lettered = Digest::from_bytes(&[0x0a; 32]).unwrap();
        assert_eq!(Digest::from_hex(&lettered.to_hex()).unwrap(), lettered);
        let upper = lettered.to_hex().to_ascii_uppercase();
        assert_ne!(upper, lettered.to_hex());
        assert!(Digest::from_hex(&upper).is_err());
    }

    #[test]
    fn serde_text_is_hex_and_binary_is_32_bytes() {
        let d = Digest(core::array::from_fn(|i| F::from_u32(7 + i as u32)));
        let json = serde_json::to_string(&d).unwrap();
        assert_eq!(json, format!("\"{}\"", d.to_hex()));
        assert_eq!(serde_json::from_str::<Digest>(&json).unwrap(), d);
        let bin = postcard::to_allocvec(&d).unwrap();
        assert_eq!(bin, d.to_bytes());
        assert_eq!(postcard::from_bytes::<Digest>(&bin).unwrap(), d);
        let mut bad = bin.clone();
        bad[0..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(postcard::from_bytes::<Digest>(&bad).is_err());
    }

    #[test]
    fn order_follows_canonical_values() {
        let mut a = Digest::ZERO;
        let mut b = Digest::ZERO;
        a.0[0] = F::from_u32(1);
        b.0[0] = F::from_u32(2);
        assert!(a < b);
        b.0[0] = F::from_u32(1);
        b.0[7] = F::from_u32(1);
        assert!(a < b);
    }
}
