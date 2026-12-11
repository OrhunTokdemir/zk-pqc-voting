// SPDX-License-Identifier: MIT OR Apache-2.0

//! aws-lc-rs backend: the only signer.

use core::fmt;

use aws_lc_rs::signature::{
    KeyPair, ML_DSA_65, ML_DSA_65_SIGNING, PqdsaKeyPair, UnparsedPublicKey,
};

use super::{PublicKey, SIGNATURE_LEN, Seed, Signature, domain_message};
use crate::Error;

/// ML-DSA-65 signing key. Signing is hedged (fresh randomness per signature, FIPS 204).
pub struct SigningKey {
    pair: PqdsaKeyPair,
    public: PublicKey,
}

impl SigningKey {
    /// Deterministic key pair from a 32-byte seed (the same seed gives the same keys in any
    /// FIPS 204 implementation).
    pub fn from_seed(seed: &Seed) -> Result<Self, Error> {
        let pair = PqdsaKeyPair::from_seed(&ML_DSA_65_SIGNING, seed.as_bytes())
            .map_err(|_| Error::KeyRejected)?;
        let public = PublicKey::from_slice(pair.public_key().as_ref())?;
        Ok(Self { pair, public })
    }

    pub fn public_key(&self) -> &PublicKey {
        &self.public
    }

    /// Sign `domain_message(domain, message)`.
    pub fn sign(&self, domain: &str, message: &[u8]) -> Result<Signature, Error> {
        self.sign_raw(&domain_message(domain, message)?)
    }

    /// Sign an already domain-separated message.
    pub(crate) fn sign_raw(&self, message: &[u8]) -> Result<Signature, Error> {
        let mut sig = vec![0u8; SIGNATURE_LEN];
        let n = self
            .pair
            .sign(message, &mut sig)
            .map_err(|_| Error::Signing)?;
        Signature::from_slice(&sig[..n])
    }
}

impl fmt::Debug for SigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SigningKey")
            .field("public", &self.public)
            .finish_non_exhaustive()
    }
}

/// Verify `sig` over the exact bytes `message` (no domain prefix added).
pub fn verify_raw(pk: &PublicKey, message: &[u8], sig: &Signature) -> Result<(), Error> {
    // `PublicKey` is always the raw 1952-byte encoding, so aws-lc-rs's DER path is never taken.
    UnparsedPublicKey::new(&ML_DSA_65, pk.as_bytes().as_slice())
        .verify(message, sig.as_bytes().as_slice())
        .map_err(|_| Error::BadSignature)
}
