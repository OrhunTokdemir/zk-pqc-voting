// SPDX-License-Identifier: MIT OR Apache-2.0

//! Shared core of the voting system: values and their derivations, Poseidon2 input layouts,
//! Merkle tree, canonical serialization and the election manifest.
//!
//! `H` is one Poseidon2 permutation over BabyBear (width 16) truncated to 8 elements, exactly what
//! one row of the circuits computes. The functions in [`derive`] are the out-of-circuit reference
//! implementation the circuits are tested against (docs/decisions.md, phase 1).
//!
//! | Value | Definition |
//! |---|---|
//! | s | 32-byte seed on the voter's device; its 8 field elements come from RFC 9380 hash_to_field |
//! | K | `H(s ‖ 0⁷ ‖ REGISTRATION)` |
//! | eligibility leaf | `H(K ‖ election_id ‖ ELIGIBILITY)` |
//! | C_e | `H(s ‖ election_id ‖ COMMITMENT)` |
//! | N_e | `H(s ‖ election_id ‖ NULLIFIER)`, from s, never from K |
//! | receipt leaf | `H(N_e ‖ vote ‖ 0⁵ ‖ RECEIPT)` |
//! | Merkle node | `H(left ‖ right)` |
//!
//! The BabyBear⁸ profile computes the same values with the wide suite: width-32 Poseidon2, 15-element
//! digests, and Merkle nodes tagged `H(left ‖ right ‖ 0 ‖ MERKLE)` ([`poseidon2_wide`], [`suite`],
//! [`derive::wide`]; docs/decisions.md, "Faz 11b").

pub mod codec;
pub mod derive;
pub mod domains;
pub mod election;
mod error;
pub mod field;
pub mod h2f;
pub mod manifest;
pub mod merkle;
pub mod packet;
pub mod poseidon2;
pub mod poseidon2_wide;
pub mod profile;
pub mod statement;
pub mod suite;

pub use derive::{Commitment, EligibilityLeaf, Nullifier, RegistrationKey, Secret, receipt_leaf};
pub use election::{ElectionId, Vote};
pub use error::Error;
pub use field::{Digest, F, WideDigest};
pub use packet::{
    AnyPacket, CHAIN_PACKET_VERSION, ChainPacket, RESULT_PACKET_VERSION, ResultPacket,
};
