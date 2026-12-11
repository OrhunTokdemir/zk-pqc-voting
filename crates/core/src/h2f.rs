// SPDX-License-Identifier: MIT OR Apache-2.0

//! RFC 9380 `hash_to_field` for BabyBear with `expand_message_xof` (SHAKE256).
//!
//! Each element takes `L = ceil((ceil(log2 p) + k) / 8) = ceil((31 + 128) / 8) = 20` bytes, read
//! big-endian (OS2IP) and reduced mod p, so its distance from uniform is at most 2^-128
//! (RFC 9380 §5). Used to turn the 32-byte voter seed into the 8 field elements of s.

use p3_field::PrimeCharacteristicRing;
use shake::{ExtendableOutput, Shake256, Update, XofReader};

use crate::Error;
use crate::field::{F, P};

/// Bytes per field element (k = 128).
pub const L: usize = 20;

/// RFC 9380 §5.3.2 `expand_message_xof` with SHAKE256.
pub fn expand_message_xof(msg: &[u8], dst: &[u8], len_in_bytes: usize) -> Result<Vec<u8>, Error> {
    if len_in_bytes > u16::MAX as usize {
        return Err(Error::HashToField("len_in_bytes must be at most 65535"));
    }
    if dst.is_empty() || dst.len() > 255 {
        return Err(Error::HashToField("DST must be 1 to 255 bytes"));
    }
    let mut h = Shake256::default();
    h.update(msg);
    h.update(&(len_in_bytes as u16).to_be_bytes());
    h.update(dst);
    h.update(&[dst.len() as u8]);
    let mut out = vec![0u8; len_in_bytes];
    h.finalize_xof().read(&mut out);
    Ok(out)
}

/// OS2IP(bytes) mod p.
fn reduce_be(bytes: &[u8]) -> F {
    let p = u64::from(P);
    let r = bytes
        .iter()
        .fold(0u64, |acc, &b| ((acc << 8) | u64::from(b)) % p);
    F::from_u32(r as u32)
}

/// RFC 9380 §5.2 `hash_to_field` with m = 1: `N` elements from `msg` under `dst`.
pub fn hash_to_field<const N: usize>(msg: &[u8], dst: &[u8]) -> Result<[F; N], Error> {
    let uniform = expand_message_xof(msg, dst, N * L)?;
    Ok(core::array::from_fn(|i| {
        reduce_be(&uniform[i * L..(i + 1) * L])
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use p3_field::PrimeField32;

    const DST: &[u8] = b"QUUX-V01-CS02-with-expander-SHAKE256";

    // RFC 9380 Appendix K.6, expand_message_xof(SHAKE256).
    #[test]
    fn rfc9380_k6_vectors() {
        let cases: [(&[u8], usize, &str); 4] = [
            (
                b"",
                0x20,
                "2ffc05c48ed32b95d72e807f6eab9f7530dd1c2f013914c8fed38c5ccc15ad76",
            ),
            (
                b"abc",
                0x20,
                "b39e493867e2767216792abce1f2676c197c0692aed061560ead251821808e07",
            ),
            (
                b"abcdef0123456789",
                0x20,
                "245389cf44a13f0e70af8665fe5337ec2dcd138890bb7901c4ad9cfceb054b65",
            ),
            (
                b"abc",
                0x80,
                "a54303e6b172909783353ab05ef08dd435a558c3197db0c132134649708e0b9b\
                 4e34fb99b92a9e9e28fc1f1d8860d85897a8e021e6382f3eea10577f968ff6df\
                 6c45fe624ce65ca25932f679a42a404bc3681efe03fcd45ef73bb3a8f79ba784\
                 f80f55ea8a3c367408f30381299617f50c8cf8fbb21d0f1e1d70b0131a7b6fbe",
            ),
        ];
        for (msg, len, want) in cases {
            assert_eq!(
                hex::encode(expand_message_xof(msg, DST, len).unwrap()),
                want
            );
        }
        let q128 = [b"q128_".as_slice(), &[b'q'; 128]].concat();
        assert_eq!(
            hex::encode(expand_message_xof(&q128, DST, 0x20).unwrap()),
            "719b3911821e6428a5ed9b8e600f2866bcf23c8f0515e52d6c6c019a03f16f0e"
        );
    }

    #[test]
    fn reduction_is_os2ip_mod_p() {
        assert_eq!(reduce_be(&[0; L]), F::ZERO);
        let mut b = [0u8; L];
        b[L - 4..].copy_from_slice(&P.to_be_bytes());
        assert_eq!(reduce_be(&b), F::ZERO);
        b[L - 1] += 5;
        assert_eq!(reduce_be(&b).as_canonical_u32(), 5);
        // 2^32 mod p = 2^28 - 2 (since 2^32 = 2p + 2^28 - 2).
        let mut c = [0u8; L];
        c[L - 5] = 1;
        assert_eq!(reduce_be(&c).as_canonical_u32(), (1 << 28) - 2);
    }

    #[test]
    fn parameter_checks() {
        assert!(expand_message_xof(b"", b"", 32).is_err());
        assert!(expand_message_xof(b"", &[b'a'; 256], 32).is_err());
        assert!(expand_message_xof(b"", DST, 65_536).is_err());
        let a = hash_to_field::<8>(b"seed", b"A").unwrap();
        assert_ne!(a, hash_to_field::<8>(b"seed", b"B").unwrap());
        assert_eq!(a, hash_to_field::<8>(b"seed", b"A").unwrap());
    }
}
