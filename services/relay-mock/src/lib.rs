// SPDX-License-Identifier: MIT OR Apache-2.0

//! The OHTTP relay and gateway (phase 6; docs/decisions.md, "Faz 6"), two processes that must not
//! work together:
//!
//! ```text
//! voter device ──(IP visible, content encrypted)──▶ relay ──▶ gateway ──(content visible, IP not)──▶
//!                                                              e-Devlet (permits) / voting server
//! ```
//!
//! - [`relay`]: sees each device's address and limits it, but forwards only ciphertext of fixed sizes,
//!   with none of the device's headers. It holds no key and keeps no log.
//! - [`gateway`]: decrypts each request (RFC 9458, `zkv_ohttp`), forwards it to the one target its
//!   allow list names, and encrypts the answer. It accepts connections only from the relay's addresses,
//!   so the only address it ever sees is the relay's.
//!
//! Both are mocks in the sense that one operator runs them here; in a real deployment two independent
//! operators would, and a voter's anonymity rests on them not pooling what they see (the known limit
//! of OHTTP, written down in docs/decisions.md).

pub mod gateway;
pub mod relay;
pub mod settings;

use std::time::Duration;

/// How long the relay waits for the gateway and the gateway for its target. Covers the voting server's
/// wait for the verifier's decision (`DECISION_WAIT`, 1 s) and e-Devlet's wait for a proof slot (5 s)
/// with room to spare.
pub const UPSTREAM_TIMEOUT: Duration = Duration::from_secs(30);

/// Requests one process handles at once; more are answered "busy" at once instead of queueing, so a
/// flood cannot pile up memory (each request holds up to 1.25 MiB).
pub const MAX_IN_FLIGHT: usize = 64;
