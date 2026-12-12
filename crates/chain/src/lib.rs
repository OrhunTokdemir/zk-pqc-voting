// SPDX-License-Identifier: MIT OR Apache-2.0

//! Ethereum client, network profiles and budget guard (docs/decisions.md, "Faz 7").
//!
//! The election's result packet ([`zkv_core::ChainPacket`]) is written as SSTORE2 pointer contracts and
//! registered in `ProofRegistry`; the list of nullifiers N_e goes to `NullifierRegistry`. Everything is
//! kept under the sending account (the writer), so the verifier reads the institution's records only.
//!
//! - [`profile`]: settings from the configuration, the network a profile points at, its pricing rules.
//! - [`guard`]: budget, gas price cap and the mainnet confirmation, checked before anything is sent.
//! - [`client`]: the connection; refuses a node that reports another chain than the profile names.
//! - [`contracts`]: Solidity bindings (from `contracts/src/interfaces`), addresses, deployment.
//! - [`writer`] / [`reader`]: write and read back; a cut-off write resumes where it stopped.
//! - [`price`]: Etherscan gas and ETH prices, for the cost reports.
//! - [`preview`]: the whole write on a local copy (fork) of a live network, nothing sent to it.
//!
//! Secrets (RPC URLs with API keys, private keys, the Etherscan key) never reach an error message, a log
//! line or a command line: see [`secret`].

pub mod cast;
pub mod client;
pub mod contracts;
mod error;
pub mod guard;
pub mod plan;
pub mod preview;
pub mod price;
pub mod profile;
pub mod reader;
pub mod secret;
pub mod units;
pub mod writer;

/// The alloy release this crate is built on, for callers that need its types (addresses, …).
pub use alloy;
pub use client::Chain;
pub use contracts::Contracts;
pub use error::Error;
pub use guard::{Confirm, Flags, Policy};
pub use profile::{Fork, NullifierMode, Settings, Target};
