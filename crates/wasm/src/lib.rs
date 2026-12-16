// SPDX-License-Identifier: MIT OR Apache-2.0

//! The voter's side of the system for the browser (WebAssembly), single-threaded, run in a Web Worker
//! (docs/decisions.md, "Faz 9").
//!
//! - [`device`]: what the device keeps, sends and checks. No I/O, no browser; tested natively.
//! - [`phrase`], [`pin`]: the recovery phrase of s, and the rules for the PIN.
//! - [`vault`]: the encrypted record the browser stores, opened by the PIN.
//! - [`exchange`]: an anonymous request encrypted for the relay (OHTTP) and its answer.
//! - `webcrypto` and `voter` (browser only): AES-256-GCM from WebCrypto, and the `Voter` object JavaScript
//!   holds.
//! - [`verify`]: public checks of proofs and receipts, without any secret.
//!
//! **s never reaches JavaScript.** No function takes or returns it; JavaScript carries finished requests,
//! answers and encrypted records. The one exception is the recovery phrase, which the voter asks to see.
//!
//! Signatures are verified with libcrux; this crate never signs (docs/decisions.md).

pub mod device;
pub mod error;
pub mod exchange;
pub mod phrase;
pub mod pin;
pub mod vault;
pub mod verify;
#[cfg(target_arch = "wasm32")]
pub mod voter;
#[cfg(target_arch = "wasm32")]
mod webcrypto;

pub use error::Error;

/// Crate version, for the page's diagnostics.
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").into()
}
