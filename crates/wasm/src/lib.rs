// SPDX-License-Identifier: MIT OR Apache-2.0

//! WebAssembly bindings for the browser: proving and verification.
//!
//! Phase 1 links the shared core and ML-DSA verification (libcrux) so the wasm32 build checks that
//! they compile for the browser. The bindings themselves come in phase 2, running in a Web Worker,
//! single-threaded.

pub use zkv_core as core;
pub use zkv_pq_crypto as pq_crypto;
