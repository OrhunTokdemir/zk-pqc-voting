// SPDX-License-Identifier: MIT OR Apache-2.0

//! The RFC 9458 framing shared by the client and the gateway: the request header and HPKE `info`
//! (§4.3), and the response key (§4.4). The cryptographic operations are `hpke-rs` calls; this module only
//! puts the documented inputs in the documented order.

use hpke_rs_crypto::HpkeCrypto;
use hpke_rs_crypto::types::TwoStageKdfAlgorithm;
use hpke_rs_libcrux::HpkeLibcrux;
use zeroize::Zeroizing;

use crate::suite::{Kdf, Kem, SymmetricSuite};
use crate::{Error, Result};

/// Length of the request header: key id (1), KEM id (2), KDF id (2), AEAD id (2).
pub(crate) const HEADER_LEN: usize = 7;
/// The first part of the HPKE `info` of every request (RFC 9458 §4.3).
const REQUEST_LABEL: &[u8] = b"message/bhttp request";
/// The HPKE export label from which the response key is derived (RFC 9458 §4.4).
pub(crate) const RESPONSE_LABEL: &[u8] = b"message/bhttp response";

/// `hdr = key_id ‖ kem_id ‖ kdf_id ‖ aead_id`.
pub(crate) fn header(key_id: u8, kem: Kem, suite: SymmetricSuite) -> [u8; HEADER_LEN] {
    let mut h = [0u8; HEADER_LEN];
    h[0] = key_id;
    h[1..3].copy_from_slice(&kem.id().to_be_bytes());
    h[3..5].copy_from_slice(&suite.kdf.id().to_be_bytes());
    h[5..7].copy_from_slice(&suite.aead.id().to_be_bytes());
    h
}

/// `info = "message/bhttp request" ‖ 0x00 ‖ hdr`. Binding the header into the HPKE key schedule means a
/// relay that rewrites the header (another suite, another key) makes decryption fail.
pub(crate) fn request_info(header: &[u8; HEADER_LEN]) -> Vec<u8> {
    let mut info = Vec::with_capacity(REQUEST_LABEL.len() + 1 + HEADER_LEN);
    info.extend_from_slice(REQUEST_LABEL);
    info.push(0);
    info.extend_from_slice(header);
    info
}

fn two_stage(kdf: Kdf) -> TwoStageKdfAlgorithm {
    match kdf {
        Kdf::HkdfSha256 => TwoStageKdfAlgorithm::HkdfSha256,
    }
}

/// The response's AEAD key and nonce (RFC 9458 §4.4):
///
/// ```text
/// salt       = enc ‖ response_nonce
/// prk        = Extract(salt, secret)        secret = Export("message/bhttp response", max(Nn, Nk))
/// aead_key   = Expand(prk, "key", Nk)
/// aead_nonce = Expand(prk, "nonce", Nn)
/// ```
///
/// `enc` (the request's encapsulated key) ties the response to that one request; the fresh
/// `response_nonce` makes each response key unique even if the export secret were reused.
pub(crate) fn response_key(
    suite: SymmetricSuite,
    secret: &[u8],
    enc: &[u8],
    response_nonce: &[u8],
) -> Result<(Zeroizing<Vec<u8>>, Vec<u8>)> {
    let kdf = two_stage(suite.kdf);
    let mut salt = Vec::with_capacity(enc.len() + response_nonce.len());
    salt.extend_from_slice(enc);
    salt.extend_from_slice(response_nonce);
    let prk = Zeroizing::new(
        <HpkeLibcrux as HpkeCrypto>::kdf_extract(kdf, &salt, secret).map_err(|_| Error::Crypto)?,
    );
    let key = Zeroizing::new(
        <HpkeLibcrux as HpkeCrypto>::kdf_expand(kdf, &prk, b"key", suite.aead.key_len())
            .map_err(|_| Error::Crypto)?,
    );
    let nonce =
        <HpkeLibcrux as HpkeCrypto>::kdf_expand(kdf, &prk, b"nonce", suite.aead.nonce_len())
            .map_err(|_| Error::Crypto)?;
    Ok((key, nonce))
}

/// AEAD encryption of a response with an empty associated data.
pub(crate) fn seal(
    suite: SymmetricSuite,
    key: &[u8],
    nonce: &[u8],
    plain: &[u8],
) -> Result<Vec<u8>> {
    <HpkeLibcrux as HpkeCrypto>::aead_seal(suite.aead.hpke(), key, nonce, b"", plain)
        .map_err(|_| Error::Crypto)
}

/// AEAD decryption of a response; any change to the ciphertext or tag fails.
pub(crate) fn open(
    suite: SymmetricSuite,
    key: &[u8],
    nonce: &[u8],
    cipher: &[u8],
) -> Result<Vec<u8>> {
    <HpkeLibcrux as HpkeCrypto>::aead_open(suite.aead.hpke(), key, nonce, b"", cipher)
        .map_err(|_| Error::Decrypt)
}
