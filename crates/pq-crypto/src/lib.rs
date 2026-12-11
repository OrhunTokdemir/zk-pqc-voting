// SPDX-License-Identifier: MIT OR Apache-2.0

//! Post-quantum signatures and the symmetric primitives around them.
//!
//! - [`mldsa`]: ML-DSA-65 (FIPS 204, NIST category 3). Signing exists only with the `aws-lc` backend
//!   (servers, CLIs); the `libcrux` backend, used in the browser, only verifies. Messages are
//!   domain-separated by a length-prefixed label ([`mldsa::domain_message`]); the FIPS 204 context
//!   string stays empty because aws-lc-rs supports only the empty context.
//! - [`kdf`]: Argon2id with the OWASP minimum as a floor.
//! - [`aead`] (`aws-lc` only): AES-256-GCM with random 96-bit nonces. The browser uses WebCrypto.
//! - [`hash`]: SHA-256 and SHA3-256.

#[cfg(feature = "aws-lc")]
pub mod aead;
mod error;
pub mod hash;
pub mod kdf;
pub mod mldsa;

pub use error::Error;
