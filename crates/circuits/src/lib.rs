// SPDX-License-Identifier: MIT OR Apache-2.0

//! STARK circuits of the voting system (ported from `plonky3-test-with-wasm@90ee868`):
//!
//! - [`permit`]: proof 1, eligibility (*izin ispatı*); e-Devlet checks it before signing C_e.
//! - [`ballot`]: proof 2, the ballot (*oy ispatı*); the voting server checks it.
//! - `aggregate`, `merge`, `election` (feature `aggregation`, native only): the recursive
//!   aggregation of all ballot proofs into one proof of `(voting root, election id, receipt
//!   commitment, tally, count)`.
//! - [`receipts`]: receipt trees, so each voter checks their own `(N_e, vote)`.
//! - [`security`]: soundness estimates of the parameter profiles.
//! - [`stark`]: the BabyBear⁴ profile's STARK configuration and voter proofs; [`stark_bb8`]: the BabyBear⁸
//!   profile's (wide hash suite, no aggregation; docs/proof-profiles.md).
//!
//! Both voter proofs are zero knowledge (hiding FRI); the aggregation proofs are not (they only
//! attest to public values). Every value is computed as in `zkv_core::derive`, the out-of-circuit
//! reference the circuits are tested against.
//!
//! NOT AUDITED: research code.

#[cfg(feature = "aggregation")]
pub mod aggregate;
pub mod ballot;
#[cfg(feature = "aggregation")]
pub mod election;
#[cfg(feature = "aggregation")]
pub mod merge;
pub mod permit;
#[cfg(feature = "aggregation")]
pub mod publish;
pub mod receipts;
pub mod rows;
pub mod security;
pub mod stark;
pub mod stark_bb8;
pub mod voter;

/// Errors of the circuits crate. Messages carry no private value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CircuitError {
    #[error("unsupported tree depth {0}")]
    Depth(usize),
    #[error("unsupported number of choices {0}")]
    Choices(u32),
    #[error("vote {0} is not a valid choice")]
    Vote(u32),
    #[error("wrong number of items: {0}")]
    Count(usize),
    #[error("proof over a trace of another height (degree_bits {0})")]
    Height(usize),
    #[error("randomness unavailable")]
    Rng,
    #[error("proving failed: {0}")]
    Prove(String),
    #[error("verification failed: {0}")]
    Verify(String),
}
