// SPDX-License-Identifier: MIT OR Apache-2.0

//! What this server publishes on Arweave: the manifest, the eligibility and voting trees, and at closing
//! every counted ballot's proof (in N_e order) and the (N_e, vote) list. The helper is shared with the
//! aggregator, which publishes the aggregate proof: see [`zkv_db::arweave`].

pub use zkv_db::arweave::{Upload, publish};
