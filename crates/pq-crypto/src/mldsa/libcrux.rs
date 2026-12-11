// SPDX-License-Identifier: MIT OR Apache-2.0

//! libcrux backend: verification only (browser/WASM). Key generation and signing with libcrux exist
//! only in this crate's tests, to cross-check aws-lc-rs.

use libcrux_ml_dsa::ml_dsa_65;
use libcrux_ml_dsa::{MLDSASignature, MLDSAVerificationKey};

use super::{PUBLIC_KEY_LEN, PublicKey, SIGNATURE_LEN, Signature};
use crate::Error;

/// Verify `sig` over the exact bytes `message` (no domain prefix added), empty context.
pub fn verify_raw(pk: &PublicKey, message: &[u8], sig: &Signature) -> Result<(), Error> {
    verify_with_context(pk, message, b"", sig)
}

/// Verification with an explicit FIPS 204 context (tests use it for official vectors).
pub(crate) fn verify_with_context(
    pk: &PublicKey,
    message: &[u8],
    context: &[u8],
    sig: &Signature,
) -> Result<(), Error> {
    let vk = MLDSAVerificationKey::<PUBLIC_KEY_LEN>::new(*pk.as_bytes());
    let s = MLDSASignature::<SIGNATURE_LEN>::new(*sig.as_bytes());
    ml_dsa_65::verify(&vk, message, context, &s).map_err(|_| Error::BadSignature)
}

#[cfg(test)]
pub(crate) mod test_signer {
    //! Test-only libcrux key generation and signing.

    use libcrux_ml_dsa::ml_dsa_65::{self, MLDSA65SigningKey};
    use libcrux_ml_dsa::{SigningError, MLDSASigningKey};

    use super::super::{PublicKey, Signature};

    pub(crate) fn keygen(seed: [u8; 32]) -> (PublicKey, MLDSA65SigningKey) {
        let kp = ml_dsa_65::generate_key_pair(seed);
        let pk = PublicKey::from_slice(kp.verification_key.as_slice()).unwrap();
        (pk, kp.signing_key)
    }

    pub(crate) fn signing_key_from_bytes(sk: &[u8]) -> MLDSA65SigningKey {
        MLDSASigningKey::new(sk.try_into().expect("ML-DSA-65 signing key length"))
    }

    /// Signing with a caller-chosen `rnd` (all zero = deterministic, ACVP only).
    pub(crate) fn sign_with_rnd(
        sk: &MLDSA65SigningKey,
        message: &[u8],
        context: &[u8],
        rnd: [u8; 32],
    ) -> Result<Signature, SigningError> {
        ml_dsa_65::sign(sk, message, context, rnd)
            .map(|s| Signature::from_slice(s.as_slice()).unwrap())
    }

    /// Hedged signing: fresh randomness per attempt; a rejection-sampling failure is retried with
    /// new randomness, never with the same value.
    pub(crate) fn sign_hedged(sk: &MLDSA65SigningKey, message: &[u8]) -> Signature {
        for _ in 0..32 {
            let mut rnd = [0u8; 32];
            getrandom::fill(&mut rnd).expect("OS randomness");
            match sign_with_rnd(sk, message, b"", rnd) {
                Ok(s) => return s,
                Err(SigningError::RejectionSamplingError) => continue,
                Err(e) => panic!("libcrux signing failed: {e:?}"),
            }
        }
        panic!("libcrux signing kept failing rejection sampling");
    }
}
