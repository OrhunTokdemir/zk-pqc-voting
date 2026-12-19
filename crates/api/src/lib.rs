// SPDX-License-Identifier: MIT OR Apache-2.0

//! HTTP request and response bodies (JSON). Every body carries `v`, the API version; a server
//! answers a body with an unknown version with [`ErrorCode::UnsupportedVersion`].
//!
//! Digests and identifiers are hex, keys, signatures and proofs base64 (standard alphabet, padded).
//! Proofs are opaque bytes here; their format belongs to `crates/circuits` (phase 2).
//!
//! Privacy rules that shape these types: the permit, commitment, ballot and survey requests go
//! through the relay and carry no identity; nothing here holds a time stamp or a sequence number.

pub mod admin;
pub mod edevlet;
pub mod images;
pub mod ohttp;
pub mod profile;
pub mod publication;
pub mod voting;
pub mod wide;

use core::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};

/// Current API version.
pub const API_VERSION: u16 = 1;

/// Largest accepted proof, in bytes. Ballot proofs are a few hundred KiB (phase 12 measures them).
pub const MAX_PROOF_BYTES: usize = 4 << 20;

/// `Ok` if the body's version is one this build understands.
pub fn check_version(v: u16) -> Result<(), ApiError> {
    if v == API_VERSION {
        Ok(())
    } else {
        Err(ApiError::new(
            ErrorCode::UnsupportedVersion,
            "unsupported API version",
        ))
    }
}

/// Error body of every service. `message` is a fixed text for people; it never contains request
/// data (N_e, C_e, keys, identities).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub v: u16,
    pub code: ErrorCode,
    pub message: String,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: &str) -> Self {
        Self {
            v: API_VERSION,
            code,
            message: message.to_owned(),
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}

impl std::error::Error for ApiError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadRequest,
    UnsupportedVersion,
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict,
    PayloadTooLarge,
    RateLimited,
    /// The election is not in the phase this request belongs to.
    WrongPhase,
    Unavailable,
    Internal,
}

impl ErrorCode {
    /// HTTP status for this code.
    pub const fn http_status(self) -> u16 {
        match self {
            Self::BadRequest | Self::UnsupportedVersion => 400,
            Self::Unauthorized => 401,
            Self::Forbidden => 403,
            Self::NotFound => 404,
            Self::Conflict | Self::WrongPhase => 409,
            Self::PayloadTooLarge => 413,
            Self::RateLimited => 429,
            Self::Unavailable => 503,
            Self::Internal => 500,
        }
    }
}

/// A bounded byte string: base64 in JSON, plain bytes in postcard. `Debug` prints only the length. Input
/// longer than the limit is refused before it is decoded.
macro_rules! opaque_bytes {
    ($(#[$doc:meta])* $name:ident, $max:expr, $what:literal) => {
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq)]
        pub struct $name(pub Vec<u8>);

        impl $name {
            pub fn len(&self) -> usize {
                self.0.len()
            }

            pub fn is_empty(&self) -> bool {
                self.0.is_empty()
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "({} bytes)"), self.0.len())
            }
        }

        impl Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                if s.is_human_readable() {
                    s.serialize_str(&B64.encode(&self.0))
                } else {
                    s.serialize_bytes(&self.0)
                }
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                use serde::de::Error as _;
                const TOO_LARGE: &str = concat!($what, " is too large");
                let bytes = if d.is_human_readable() {
                    let s = String::deserialize(d)?;
                    // Base64 is 4/3 of the bytes; refuse oversized input before decoding it.
                    if s.len() > $max.div_ceil(3) * 4 {
                        return Err(D::Error::custom(TOO_LARGE));
                    }
                    B64.decode(s)
                        .map_err(|_| D::Error::custom("invalid base64"))?
                } else {
                    <Vec<u8>>::deserialize(d)?
                };
                if bytes.len() > $max {
                    return Err(D::Error::custom(TOO_LARGE));
                }
                Ok(Self(bytes))
            }
        }
    };
}

opaque_bytes!(
    /// Opaque proof bytes.
    ProofBytes,
    MAX_PROOF_BYTES,
    "proof"
);
opaque_bytes!(
    /// The bytes of a candidate's picture ([`images`]).
    ImageBytes,
    images::MAX_IMAGE_BYTES,
    "image"
);

/// Why a device (or the administration's tool) rejects a signed answer: the `verify_*` functions of
/// [`edevlet`] and [`voting`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientCheckError {
    /// A signature does not verify with the expected key.
    BadSignature,
    /// The signed K, C_e, N_e, vote or election is not the one the device sent or expected.
    WrongValue,
    /// The on-screen fingerprint does not match the signed K.
    WrongFingerprint,
    /// A signed value the answer must carry is missing (e.g. a verified ballot without its receipt).
    Missing,
    /// A published tree does not match its signed root (order, duplicates, count, depth or root).
    WrongTree,
    /// A signed value is past its validity (the OHTTP key configuration's `not_after`).
    Expired,
}

impl fmt::Display for ClientCheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::BadSignature => "signature is invalid",
            Self::WrongValue => "a different value than the one sent was signed",
            Self::WrongFingerprint => "fingerprint does not match the signed key",
            Self::Missing => "the answer carries no signed value",
            Self::WrongTree => "the tree does not match its signed root",
            Self::Expired => "the signed value has expired",
        })
    }
}

impl std::error::Error for ClientCheckError {}

/// Answer of an endpoint that only acknowledges.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ack {
    pub v: u16,
}

impl Default for Ack {
    fn default() -> Self {
        Self { v: API_VERSION }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_and_versions() {
        assert!(check_version(API_VERSION).is_ok());
        assert_eq!(
            check_version(2).unwrap_err().code,
            ErrorCode::UnsupportedVersion
        );
        let e = ApiError::new(ErrorCode::WrongPhase, "voting is closed");
        assert_eq!(
            serde_json::to_string(&e).unwrap(),
            r#"{"v":1,"code":"wrong_phase","message":"voting is closed"}"#
        );
        assert_eq!(ErrorCode::WrongPhase.http_status(), 409);
    }

    #[test]
    fn proof_bytes() {
        let p = ProofBytes(vec![1, 2, 3]);
        assert_eq!(serde_json::to_string(&p).unwrap(), "\"AQID\"");
        assert_eq!(serde_json::from_str::<ProofBytes>("\"AQID\"").unwrap(), p);
        assert_eq!(format!("{p:?}"), "ProofBytes(3 bytes)");
        assert!(serde_json::from_str::<ProofBytes>("\"***\"").is_err());
        let huge = format!("\"{}\"", "A".repeat(MAX_PROOF_BYTES / 3 * 4 + 8));
        assert!(serde_json::from_str::<ProofBytes>(&huge).is_err());
    }
}
