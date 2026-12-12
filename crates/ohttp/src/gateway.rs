// SPDX-License-Identifier: MIT OR Apache-2.0

//! The gateway's side: its key pair, decrypting a request (RFC 9458 §4.3) and encrypting the answer
//! (§4.4).
//!
//! The key pair is derived from the 32-byte seed in `OHTTP_GATEWAY_KEY_FILE` (made by `make keys-dev`)
//! with HPKE's `DeriveKeyPair` for the chosen KEM. One seed gives a different, independent key per KEM,
//! because `DeriveKeyPair` is labeled with the KEM's identifier; switching `OHTTP_GATEWAY_KEM` therefore
//! needs no new secret file.

use hpke_rs::{Hpke, HpkePrivateKey, Mode};
use hpke_rs_libcrux::HpkeLibcrux;
use zeroize::Zeroizing;

use crate::config::KeyConfig;
use crate::response::{self, HEADER_LEN, RESPONSE_LABEL};
use crate::suite::{Kem, SymmetricSuite};
use crate::{Error, Result};

/// The gateway's private key and the public configuration that goes with it.
pub struct GatewayKey {
    config: KeyConfig,
    /// Zeroized when dropped (`hpke-rs` does that for its private key type).
    secret: HpkePrivateKey,
}

impl GatewayKey {
    /// The key identifier the gateway uses for each KEM. A request naming another identifier is refused,
    /// so a device that still holds the previous KEM's configuration gets a clear error after a switch.
    pub const fn key_id_for(kem: Kem) -> u8 {
        match kem {
            Kem::XWing => 1,
            Kem::MlKem768 => 2,
            #[cfg(test)]
            Kem::X25519 => 0x20,
        }
    }

    /// The key pair `DeriveKeyPair(seed)` for `kem`, accepting the default suite only.
    pub fn derive(kem: Kem, seed: &[u8]) -> Result<Self> {
        Self::derive_with_suites(kem, seed, vec![SymmetricSuite::DEFAULT])
    }

    /// [`GatewayKey::derive`] with other suites (the tests use AES-128-GCM to meet the `ohttp` crate).
    pub(crate) fn derive_with_suites(
        kem: Kem,
        seed: &[u8],
        suites: Vec<SymmetricSuite>,
    ) -> Result<Self> {
        // The seed must carry the full security of the key: at least 32 bytes.
        if seed.len() < 32 {
            return Err(Error::Crypto);
        }
        let suite = suites.first().copied().ok_or(Error::Malformed)?;
        let hpke = Hpke::<HpkeLibcrux>::try_new(
            Mode::Base,
            kem.hpke(),
            suite.kdf.hpke(),
            suite.aead.hpke(),
        )
        .map_err(|_| Error::Random)?;
        let (secret, public) = hpke
            .derive_key_pair(seed)
            .map_err(|_| Error::Crypto)?
            .into_keys();
        let config = KeyConfig::new(
            Self::key_id_for(kem),
            kem,
            public.as_slice().to_vec(),
            suites,
        )?;
        Ok(Self { config, secret })
    }

    /// A key from its parts (the RFC 9458 example gives the private key itself).
    #[cfg(test)]
    pub(crate) fn from_parts(config: KeyConfig, secret: Vec<u8>) -> Self {
        Self {
            config,
            secret: HpkePrivateKey::new(secret),
        }
    }

    /// The public configuration to publish (after the administration signed it).
    pub fn config(&self) -> &KeyConfig {
        &self.config
    }

    /// Decrypts an encapsulated request `hdr ‖ enc ‖ ciphertext`. Returns the request (still padded
    /// binary HTTP) and the state for encrypting the answer.
    pub fn decapsulate(&self, enc_request: &[u8]) -> Result<(Vec<u8>, ServerResponse)> {
        if enc_request.len() < HEADER_LEN {
            return Err(Error::Malformed);
        }
        let (header, rest) = enc_request.split_at(HEADER_LEN);
        let key_id = header[0];
        let kem_id = u16::from_be_bytes([header[1], header[2]]);
        let kdf_id = u16::from_be_bytes([header[3], header[4]]);
        let aead_id = u16::from_be_bytes([header[5], header[6]]);
        if key_id != self.config.key_id || kem_id != self.config.kem.id() {
            return Err(Error::UnknownKey);
        }
        let suite = SymmetricSuite::from_ids(kdf_id, aead_id)
            .filter(|s| self.config.supports(*s))
            .ok_or(Error::Unsupported)?;

        let kem = self.config.kem;
        if rest.len() < kem.enc_len() + suite.aead.tag_len() {
            return Err(Error::Malformed);
        }
        let (enc, cipher) = rest.split_at(kem.enc_len());
        // The header was checked field by field above; rebuilding it gives the same 7 bytes.
        let info = response::request_info(&response::header(key_id, kem, suite));

        let hpke = Hpke::<HpkeLibcrux>::try_new(
            Mode::Base,
            kem.hpke(),
            suite.kdf.hpke(),
            suite.aead.hpke(),
        )
        .map_err(|_| Error::Random)?;
        // ML-KEM decapsulation never fails on a wrong ciphertext (implicit rejection): it yields an
        // unrelated secret, and the AEAD below is what refuses the message.
        let mut context = hpke
            .setup_receiver(enc, &self.secret, &info, None, None, None)
            .map_err(|_| Error::Decrypt)?;
        let plain = context.open(b"", cipher).map_err(|_| Error::Decrypt)?;
        let secret = Zeroizing::new(
            context
                .export(RESPONSE_LABEL, suite.response_nonce_len())
                .map_err(|_| Error::Crypto)?,
        );
        Ok((
            plain,
            ServerResponse {
                suite,
                enc: enc.to_vec(),
                secret,
            },
        ))
    }
}

/// No key material in debug output.
impl core::fmt::Debug for GatewayKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("GatewayKey")
            .field("key_id", &self.config.key_id)
            .field("kem", &self.config.kem)
            .finish_non_exhaustive()
    }
}

/// What the gateway keeps to answer one request. Used once.
pub struct ServerResponse {
    pub(crate) suite: SymmetricSuite,
    /// The request's encapsulated key (part of the response key's salt).
    pub(crate) enc: Vec<u8>,
    /// `Export("message/bhttp response", max(Nn, Nk))`; the tests compare it with the RFC example.
    pub(crate) secret: Zeroizing<Vec<u8>>,
}

impl ServerResponse {
    /// Encrypts `response` (padded binary HTTP) as `response_nonce ‖ ciphertext`, with a fresh random
    /// response nonce.
    pub fn encapsulate(self, response: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = vec![0u8; self.suite.response_nonce_len()];
        getrandom::fill(&mut nonce).map_err(|_| Error::Random)?;
        self.encapsulate_with_nonce(response, &nonce)
    }

    /// [`ServerResponse::encapsulate`] with a given response nonce (the RFC 9458 example fixes it).
    pub(crate) fn encapsulate_with_nonce(
        self,
        response: &[u8],
        response_nonce: &[u8],
    ) -> Result<Vec<u8>> {
        if response_nonce.len() != self.suite.response_nonce_len() {
            return Err(Error::Malformed);
        }
        let (key, nonce) =
            response::response_key(self.suite, &self.secret, &self.enc, response_nonce)?;
        let cipher = response::seal(self.suite, &key, &nonce, response)?;
        let mut out = Vec::with_capacity(response_nonce.len() + cipher.len());
        out.extend_from_slice(response_nonce);
        out.extend_from_slice(&cipher);
        Ok(out)
    }
}

/// No secret in debug output.
impl core::fmt::Debug for ServerResponse {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ServerResponse")
            .field("suite", &self.suite)
            .finish_non_exhaustive()
    }
}
