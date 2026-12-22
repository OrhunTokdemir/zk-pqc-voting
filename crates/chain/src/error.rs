// SPDX-License-Identifier: MIT OR Apache-2.0

/// Errors of the chain crate. Messages never hold a secret: RPC errors pass through
/// [`crate::secret::Redactor`] before they become an [`Error::Rpc`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// A missing or invalid setting.
    #[error("configuration: {0}")]
    Config(String),
    /// A guard said no (budget, price cap, confirmation, wrong chain). Nothing was sent.
    #[error("refused: {0}")]
    Refused(String),
    /// The next writes would pass the spending limit. Nothing more was sent; what was sent before is on the
    /// chain, and a later run goes on from there once the limit is higher.
    #[error("refused: {message}")]
    OverBudget {
        message: String,
        /// What the remaining writes are estimated to cost, wei (gas × current price, with the margin).
        needed_wei: u128,
    },
    /// The node or the transport failed; the message is redacted.
    #[error("rpc: {0}")]
    Rpc(String),
    /// A transaction (or its simulation) reverted; the contract's error when it could be decoded.
    #[error("reverted: {0}")]
    Reverted(String),
    /// What the chain holds is not what was expected (length, SHA-256, order, another packet).
    #[error("on-chain data: {0}")]
    Mismatch(String),
    /// Nothing is recorded for this writer and election.
    #[error("not found: {0}")]
    NotFound(String),
    /// Local input (files, artifacts) could not be used.
    #[error("{0}")]
    Input(String),
}
