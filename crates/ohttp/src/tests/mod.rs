// SPDX-License-Identifier: MIT OR Apache-2.0

//! Tests of the RFC 9458 framing. They live inside the crate because the RFC example and the cross-test
//! with the `ohttp` crate need suites that only test builds have (X25519, AES-128-GCM; [`crate::suite`]).

mod interop;
mod rfc9458;
mod tampering;

/// Bytes from a hex string that may contain spaces and line breaks (as copied from the RFC).
pub(crate) fn unhex(s: &str) -> Vec<u8> {
    let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    hex::decode(compact).expect("valid hex in a test vector")
}
