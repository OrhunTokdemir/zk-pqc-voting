// SPDX-License-Identifier: MIT OR Apache-2.0

//! AES-256-GCM (aws-lc-rs). Output layout: `nonce (12) ‖ ciphertext ‖ tag (16)`.
//!
//! Nonces are 96 random bits per message, so one key must not seal more than about 2^32 messages
//! (NIST SP 800-38D §8.3). Keys here protect files (an admin key, a voter secret), far below that.

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use zeroize::Zeroizing;

use crate::Error;

pub const KEY_LEN: usize = 32;
pub const NONCE_LEN: usize = 12;
pub const TAG_LEN: usize = 16;

fn key(key: &[u8; KEY_LEN], err: Error) -> Result<LessSafeKey, Error> {
    Ok(LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, key).map_err(|_| err)?,
    ))
}

/// Encrypt `plaintext` bound to `aad` under a fresh random nonce.
pub fn seal(key_bytes: &[u8; KEY_LEN], aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, Error> {
    let mut nonce = [0u8; NONCE_LEN];
    aws_lc_rs::rand::fill(&mut nonce).map_err(|_| Error::Rng)?;
    seal_with_nonce(key_bytes, nonce, aad, plaintext)
}

fn seal_with_nonce(
    key_bytes: &[u8; KEY_LEN],
    nonce: [u8; NONCE_LEN],
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, Error> {
    let k = key(key_bytes, Error::Seal)?;
    let mut out = Vec::with_capacity(NONCE_LEN + plaintext.len() + TAG_LEN);
    out.extend_from_slice(&nonce);
    let mut body = plaintext.to_vec();
    k.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(aad),
        &mut body,
    )
    .map_err(|_| Error::Seal)?;
    out.extend_from_slice(&body);
    Ok(out)
}

/// Decrypt the output of [`seal`]. Fails if the key, the data or `aad` differ.
pub fn open(
    key_bytes: &[u8; KEY_LEN],
    aad: &[u8],
    sealed: &[u8],
) -> Result<Zeroizing<Vec<u8>>, Error> {
    if sealed.len() < NONCE_LEN + TAG_LEN {
        return Err(Error::Open);
    }
    let (nonce, body) = sealed.split_at(NONCE_LEN);
    let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| Error::Open)?;
    let k = key(key_bytes, Error::Open)?;
    let mut buf = Zeroizing::new(body.to_vec());
    let len = k
        .open_in_place(nonce, Aad::from(aad), &mut buf)
        .map_err(|_| Error::Open)?
        .len();
    buf.truncate(len);
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    // McGrew & Viega, "The Galois/Counter Mode of Operation", test cases 13 and 14
    // (AES-256, all-zero key and IV).
    #[test]
    fn gcm_spec_test_cases() {
        let k = [0u8; 32];
        let t13 = seal_with_nonce(&k, [0; 12], b"", b"").unwrap();
        assert_eq!(hex::encode(&t13[12..]), "530f8afbc74536b9a963b4f1c4cb738b");
        let t14 = seal_with_nonce(&k, [0; 12], b"", &[0u8; 16]).unwrap();
        assert_eq!(
            hex::encode(&t14[12..]),
            "cea7403d4d606b6e074ec5d3baf39d18d0d1c8a799996bf0265b98b5d48ab919"
        );
        assert_eq!(*open(&k, b"", &t14).unwrap(), vec![0u8; 16]);
    }

    #[test]
    fn round_trip_and_tamper_detection() {
        let k = [7u8; 32];
        let sealed = seal(&k, b"admin-key-v1", b"secret seed").unwrap();
        assert_eq!(sealed.len(), NONCE_LEN + 11 + TAG_LEN);
        assert_eq!(
            &*open(&k, b"admin-key-v1", &sealed).unwrap(),
            b"secret seed"
        );
        assert_eq!(open(&k, b"other", &sealed), Err(Error::Open));
        assert_eq!(open(&[8u8; 32], b"admin-key-v1", &sealed), Err(Error::Open));
        for i in 0..sealed.len() {
            let mut bad = sealed.clone();
            bad[i] ^= 1;
            assert_eq!(
                open(&k, b"admin-key-v1", &bad),
                Err(Error::Open),
                "byte {i}"
            );
        }
        assert_eq!(open(&k, b"", &sealed[..27]), Err(Error::Open));
        // Fresh nonce every time.
        assert_ne!(seal(&k, b"", b"x").unwrap(), seal(&k, b"", b"x").unwrap());
    }
}
