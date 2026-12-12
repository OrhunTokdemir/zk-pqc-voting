// SPDX-License-Identifier: MIT OR Apache-2.0

//! The device's side: encrypt a request to the gateway's key (RFC 9458 §4.3) and decrypt the gateway's
//! answer (§4.4).
//!
//! The device must only use a key configuration whose administration signature it has checked
//! (`zkv_api::verify_ohttp_keys`); otherwise whoever serves the configuration could hand out their own key
//! and read every request.

use hpke_rs::{Hpke, HpkePublicKey, Mode};
use hpke_rs_crypto::HpkeCrypto;
use hpke_rs_libcrux::HpkeLibcrux;
use zeroize::Zeroizing;

use crate::config::KeyConfig;
use crate::response::{self, HEADER_LEN, RESPONSE_LABEL};
use crate::suite::SymmetricSuite;
use crate::{Error, Result};

/// Encrypts `request` (a padded binary HTTP message, see [`crate::padding`]) to `config`'s key with
/// `suite`. Returns the encapsulated request (the body sent to the relay) and the state needed to read the
/// answer. A fresh ephemeral key is drawn from the system random number generator for every request.
pub fn encapsulate(
    config: &KeyConfig,
    suite: SymmetricSuite,
    request: &[u8],
) -> Result<(Vec<u8>, ClientResponse)> {
    let hpke = Hpke::<HpkeLibcrux>::try_new(
        Mode::Base,
        config.kem.hpke(),
        suite.kdf.hpke(),
        suite.aead.hpke(),
    )
    .map_err(|_| Error::Random)?;
    encapsulate_with(hpke, config, suite, request)
}

/// [`encapsulate`] with a given HPKE instance (and so a given random number generator), for tests.
pub(crate) fn encapsulate_with<C: HpkeCrypto>(
    mut hpke: Hpke<C>,
    config: &KeyConfig,
    suite: SymmetricSuite,
    request: &[u8],
) -> Result<(Vec<u8>, ClientResponse)> {
    if !config.supports(suite) {
        return Err(Error::Unsupported);
    }
    let header = response::header(config.key_id, config.kem, suite);
    let info = response::request_info(&header);
    let public_key = HpkePublicKey::new(config.public_key.clone());
    let (enc, mut context) = hpke
        .setup_sender(&public_key, &info, None, None, None)
        .map_err(|_| Error::Crypto)?;
    let cipher = context.seal(b"", request).map_err(|_| Error::Crypto)?;
    // The secret the response key comes from; exported now, the HPKE context is not kept.
    let secret = Zeroizing::new(
        context
            .export(RESPONSE_LABEL, suite.response_nonce_len())
            .map_err(|_| Error::Crypto)?,
    );

    let mut out = Vec::with_capacity(HEADER_LEN + enc.len() + cipher.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(&enc);
    out.extend_from_slice(&cipher);
    Ok((out, ClientResponse { suite, enc, secret }))
}

/// What the device keeps to read the answer to one request. Used once (tests clone it to try many forged
/// answers against one request).
#[cfg_attr(test, derive(Clone))]
pub struct ClientResponse {
    suite: SymmetricSuite,
    /// The request's encapsulated key (part of the response key's salt).
    enc: Vec<u8>,
    secret: Zeroizing<Vec<u8>>,
}

impl ClientResponse {
    /// Decrypts the encapsulated response `response_nonce ‖ ciphertext`. Fails if a single bit changed,
    /// or if the answer belongs to another request.
    pub fn decapsulate(self, enc_response: &[u8]) -> Result<Vec<u8>> {
        let nonce_len = self.suite.response_nonce_len();
        if enc_response.len() < nonce_len + self.suite.aead.tag_len() {
            return Err(Error::Malformed);
        }
        let (response_nonce, cipher) = enc_response.split_at(nonce_len);
        let (key, nonce) =
            response::response_key(self.suite, &self.secret, &self.enc, response_nonce)?;
        response::open(self.suite, &key, &nonce, cipher)
    }
}

/// No secret in debug output.
impl core::fmt::Debug for ClientResponse {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ClientResponse")
            .field("suite", &self.suite)
            .finish_non_exhaustive()
    }
}
