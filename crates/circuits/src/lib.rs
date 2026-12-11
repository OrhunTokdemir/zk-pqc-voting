// SPDX-License-Identifier: MIT OR Apache-2.0

//! STARK circuits: eligibility proof, ballot proof and recursive aggregation.
//!
//! Phase 1 holds only [`security`]: the soundness estimates of the parameter profiles. The circuits
//! themselves are ported in phase 2.

pub mod security;
