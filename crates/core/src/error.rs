// SPDX-License-Identifier: MIT OR Apache-2.0

/// Errors of the core crate. Messages describe the problem, never a secret value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("{what}: expected {expected} bytes, got {got}")]
    Length {
        what: &'static str,
        expected: usize,
        got: usize,
    },
    #[error("{what}: element {index} is not a canonical BabyBear value")]
    NonCanonical { what: &'static str, index: usize },
    #[error("{what}: invalid hex")]
    Hex { what: &'static str },
    #[error("merkle: {0}")]
    Merkle(&'static str),
    #[error("serialization: {0}")]
    Codec(&'static str),
    #[error("manifest: {0}")]
    Manifest(String),
    #[error("manifest signature is invalid")]
    ManifestSignature,
    #[error("signature is invalid")]
    BadSignature,
    #[error("signing failed")]
    Signing,
    #[error("hash_to_field: {0}")]
    HashToField(&'static str),
    #[error("the random number generator failed")]
    Rng,
}
