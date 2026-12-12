// SPDX-License-Identifier: MIT OR Apache-2.0

//! Groups, recursive aggregation and on-chain publication.
//!
//! Phase 7 brings the publication on Ethereum ([`chain_cmd`]); the aggregation loop over the job queue
//! (`aggregate`, `chain_write` jobs) comes in phase 8 and calls the same code.

pub mod chain_cmd;
