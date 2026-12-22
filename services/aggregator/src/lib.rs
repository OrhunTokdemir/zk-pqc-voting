// SPDX-License-Identifier: MIT OR Apache-2.0

//! Recursive aggregation of an election and its publication.
//!
//! - [`worker`]: the job queue loop (`aggregator run`): the `aggregate` job proves the groups and the
//!   merge and writes the result folder; the `chain_write` job publishes the signed result on Ethereum
//!   and queues the aggregate proof for Arweave.
//! - [`chain_cmd`]: `aggregator chain …`, the operator's commands for the same Ethereum publication
//!   (write, read back, preview); the loop calls the same code.
//! - [`allow`]: the owner's approval of Sepolia spending on the terminal; [`preflight`]: the wallet, the contracts
//!   and the price, checked before the owner is asked.
//! - [`metrics`]: the loop's metrics on the `/metrics` listener.

pub mod allow;
pub mod chain_cmd;
pub mod metrics;
pub mod preflight;
pub mod recount;
pub mod worker;
