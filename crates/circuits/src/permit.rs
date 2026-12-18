// SPDX-License-Identifier: MIT OR Apache-2.0

//! Proof 1, the **permit proof** (*izin ispatı*): "my eligibility leaf is in the signed eligibility
//! tree, and C_e comes from the same s".
//!
//! Public: eligibility root, election id, C_e. Private: s and the Merkle path. The leaf and K stay
//! private, so e-Devlet, which knows every K, cannot tell whose permit it signs.
//!
//! | row | computes | input |
//! |---|---|---|
//! | 0 | K = H(s ‖ 0⁷ ‖ REGISTRATION) | s |
//! | 1 | leaf = H(K ‖ election_id ‖ ELIGIBILITY) | row 0's output |
//! | 2 ..= d+1 | Merkle levels; row d+1 gives the eligibility root | row before |
//! | d+2 | C_e = H(s ‖ election_id ‖ COMMITMENT) | s |
//!
//! The AIR is generic over the hash suite ([`PermitAirOf`]): [`PermitAir`] is the BabyBear⁴ profile's,
//! [`PermitAirWide`] the BabyBear⁸ profile's. The wide statement type is in [`crate::stark_bb8`].

use p3_air::{Air, AirBuilder, BaseAir};
use p3_matrix::dense::RowMajorMatrix;
use zkv_core::derive::{Commitment, SecretField};
use zkv_core::election::ElectionId;
use zkv_core::field::{DIGEST_LEN, Digest, F};
use zkv_core::merkle::{MerklePath, depth_supported};
use zkv_core::poseidon2::{Domain, EXT_LEN};
use zkv_core::suite::{Narrow, Wide};

use crate::CircuitError;
use crate::rows::{CircuitSuite, Ext, MAX_CONSTRAINT_DEGREE, Primary, Program, Row};

/// Public values layout for digests of `d` elements: `[root d, election id 7, C_e d]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pv {
    pub root: usize,
    pub election_id: usize,
    pub commitment: usize,
    pub len: usize,
}

impl Pv {
    pub const fn new(d: usize) -> Self {
        let election_id = d;
        let commitment = election_id + EXT_LEN;
        Self {
            root: 0,
            election_id,
            commitment,
            len: commitment + d,
        }
    }
}

/// Public values layout of the narrow suite.
pub mod pv {
    use super::{DIGEST_LEN, Pv};
    const PV: Pv = Pv::new(DIGEST_LEN);
    pub const ROOT: usize = PV.root;
    pub const ELECTION_ID: usize = PV.election_id;
    pub const COMMITMENT: usize = PV.commitment;
    pub const LEN: usize = PV.len;
}

/// The statement of a permit proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PermitPublic {
    pub eligibility_root: Digest,
    pub election_id: ElectionId,
    pub commitment: Commitment,
}

impl PermitPublic {
    pub fn to_fields(&self) -> Vec<F> {
        let mut v = Vec::with_capacity(pv::LEN);
        v.extend_from_slice(&self.eligibility_root.0);
        v.extend_from_slice(self.election_id.elements());
        v.extend_from_slice(&self.commitment.0.0);
        v
    }
}

/// Private witness: s and the path of the eligibility leaf (of the suite's digests).
pub struct PermitWitness<'a, D = Digest> {
    pub secret: &'a SecretField,
    pub path: &'a MerklePath<D>,
}

/// AIR of the permit proof for an eligibility tree of `depth` levels, over the hash suite `S`.
pub struct PermitAirOf<S: CircuitSuite> {
    p2: S::P2Air,
    depth: usize,
    program: Program<S>,
    pv: Pv,
}

/// The BabyBear⁴ profile's permit AIR (width 16).
pub type PermitAir = PermitAirOf<Narrow>;
/// The BabyBear⁸ profile's permit AIR (width 32).
pub type PermitAirWide = PermitAirOf<Wide>;

impl<S: CircuitSuite> PermitAirOf<S> {
    pub fn new(depth: usize) -> Result<Self, CircuitError> {
        if !depth_supported(depth) {
            return Err(CircuitError::Depth(depth));
        }
        let mut rows = vec![
            Row::Tagged {
                primary: Primary::Secret,
                ext: Ext::Zeros,
                domain: Domain::Registration,
                output: None,
            },
            Row::Tagged {
                primary: Primary::Previous,
                ext: Ext::ElectionId,
                domain: Domain::Eligibility,
                output: None,
            },
        ];
        rows.extend(core::iter::repeat_n(Row::Level, depth));
        let pv = Pv::new(S::DIGEST_LEN);
        rows.push(Row::Tagged {
            primary: Primary::Secret,
            ext: Ext::ElectionId,
            domain: Domain::Commitment,
            output: Some(pv.commitment),
        });
        Ok(Self {
            p2: S::p2_air(),
            depth,
            program: Program::new(rows, depth + 1, pv.root, pv.election_id),
            pv,
        })
    }

    /// The public values layout.
    pub fn pv(&self) -> Pv {
        self.pv
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    pub fn program(&self) -> &Program<S> {
        &self.program
    }

    /// Trace for the witness. A path of another depth is an error; a wrong witness is not detected
    /// here (its trace violates the constraints).
    pub fn generate_trace(
        &self,
        w: &PermitWitness<'_, S::Digest>,
        election_id: &ElectionId,
    ) -> Result<RowMajorMatrix<F>, CircuitError> {
        if w.path.depth() != self.depth || w.path.bits.len() != self.depth {
            return Err(CircuitError::Depth(w.path.depth()));
        }
        Ok(self
            .program
            .generate_trace(w.secret.elements(), election_id.elements(), w.path))
    }
}

impl<S: CircuitSuite> BaseAir<F> for PermitAirOf<S> {
    fn width(&self) -> usize {
        self.program.width()
    }

    fn num_public_values(&self) -> usize {
        self.pv.len
    }

    fn max_constraint_degree(&self) -> Option<usize> {
        Some(MAX_CONSTRAINT_DEGREE)
    }
}

impl<AB: AirBuilder<F = F>, S: CircuitSuite> Air<AB> for PermitAirOf<S> {
    fn eval(&self, builder: &mut AB) {
        self.program.eval(&self.p2, builder);
    }
}
