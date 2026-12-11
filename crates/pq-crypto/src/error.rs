// SPDX-License-Identifier: MIT OR Apache-2.0

/// Errors of this crate. Messages never contain key material, passwords or plaintext.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("{what}: expected {expected} bytes, got {got}")]
    Length {
        what: &'static str,
        expected: usize,
        got: usize,
    },
    #[error("{what}: invalid encoding")]
    Encoding { what: &'static str },
    #[error("signing domain must be 1 to 255 printable ASCII bytes")]
    Domain,
    #[error("ML-DSA key rejected")]
    KeyRejected,
    #[error("ML-DSA signing failed")]
    Signing,
    #[error("ML-DSA signature is invalid")]
    BadSignature,
    #[error("Argon2id parameters are below the OWASP minimum (m >= 19456 KiB, t >= 2, p >= 1)")]
    WeakArgon2Params,
    #[error("salt must be at least {min} bytes")]
    ShortSalt { min: usize },
    #[error("Argon2id failed")]
    Argon2,
    #[error("AES-256-GCM encryption failed")]
    Seal,
    #[error("AES-256-GCM decryption failed (wrong key, data or associated data)")]
    Open,
    #[error("the random number generator failed")]
    Rng,
}
