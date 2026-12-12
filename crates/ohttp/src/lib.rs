// SPDX-License-Identifier: MIT OR Apache-2.0

//! Oblivious HTTP (RFC 9458) for the voter's anonymous requests (docs/decisions.md, "Faz 6").
//!
//! The voter's device sends its permit, commitment, ballot and status requests through two parties that
//! must not work together:
//!
//! - the **relay** (`relay-mock`) sees the device's IP address but only ciphertext, and
//! - the **gateway** (`ohttp-gateway`) decrypts the request and forwards it to e-Devlet or the voting
//!   server, but only ever sees the relay's address.
//!
//! This crate is the cryptographic part both ends share (the relay needs none of it except the size rules
//! in [`padding`]):
//!
//! - [`config`]: the gateway's public key configuration (RFC 9458 §3, `application/ohttp-keys`).
//! - [`client`]: the device encrypts a request to the gateway and later decrypts the answer.
//! - [`gateway`]: the gateway derives its key pair, decrypts a request and encrypts the answer.
//! - [`padding`]: the request inside the encryption is binary HTTP (RFC 9292) padded with zeros to a fixed
//!   size, so the relay cannot tell a status query from a ballot by its length.
//! - [`delay`]: the random wait a device applies before sending (timing correlation).
//!
//! **Algorithms** ([`suite`]): KEM X-Wing (ML-KEM-768 + X25519 hybrid, `0x647a`) by default, pure
//! ML-KEM-768 (`0x0041`) as the configurable alternative; KDF HKDF-SHA256; AEAD AES-256-GCM.
//!
//! **No cryptography of our own.** Every cryptographic operation (KEM, HPKE key schedule, export, HKDF,
//! AEAD, key derivation) is a call into `hpke-rs` with the `libcrux` provider. This crate only writes the
//! RFC 9458 framing around those calls: the 7-byte header, the HPKE `info` string, and the order of the
//! documented steps that derive the response key. The framing is checked against the RFC's own example
//! (Appendix A) and against the RFC author's independent implementation (`ohttp` crate) in the tests.

pub mod client;
pub mod config;
pub mod delay;
pub mod gateway;
pub mod padding;
mod response;
pub mod suite;

#[cfg(test)]
mod tests;

pub use client::{ClientResponse, encapsulate};
pub use config::{KeyConfig, decode_list, encode_list};
pub use gateway::{GatewayKey, ServerResponse};
pub use suite::{Aead, Kdf, Kem, SymmetricSuite};

/// Media type of an encapsulated request (RFC 9458 §9.2), the body the relay forwards.
pub const REQUEST_MEDIA_TYPE: &str = "message/ohttp-req";
/// Media type of an encapsulated response (RFC 9458 §9.3).
pub const RESPONSE_MEDIA_TYPE: &str = "message/ohttp-res";

/// What went wrong. The variants are fixed words: nothing of the input is ever carried in an error, so an
/// error can be logged or answered without leaking a voter's request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The bytes do not have the expected structure or length.
    #[error("malformed message")]
    Malformed,
    /// An algorithm identifier this crate does not offer.
    #[error("unsupported algorithm")]
    Unsupported,
    /// The request names a key (key id or KEM) the gateway does not hold.
    #[error("unknown key")]
    UnknownKey,
    /// Authenticated decryption failed: the message was altered or encrypted to another key.
    #[error("decryption failed")]
    Decrypt,
    /// The cryptographic library refused an operation (bad key material, for example).
    #[error("cryptographic operation failed")]
    Crypto,
    /// The system random number generator failed.
    #[error("no randomness")]
    Random,
    /// A message is larger than the largest padded size.
    #[error("message too large")]
    TooLarge,
}

pub type Result<T> = core::result::Result<T, Error>;
