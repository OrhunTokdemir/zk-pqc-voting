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

use p3_air::{Air, AirBuilder, BaseAir};
use p3_matrix::dense::RowMajorMatrix;
use zkv_core::derive::{Commitment, SecretField};
use zkv_core::election::ElectionId;
use zkv_core::field::{DIGEST_LEN, Digest, F};
use zkv_core::merkle::{MerklePath, depth_supported};
use zkv_core::poseidon2::{Domain, EXT_LEN};

use crate::CircuitError;
use crate::rows::{Ext, MAX_CONSTRAINT_DEGREE, P2Air, Primary, Program, Row, p2_air};

/// Public values layout.
pub mod pv {
    use super::{DIGEST_LEN, EXT_LEN};
    pub const ROOT: usize = 0;
    pub const ELECTION_ID: usize = ROOT + DIGEST_LEN;
    pub const COMMITMENT: usize = ELECTION_ID + EXT_LEN;
    pub const LEN: usize = COMMITMENT + DIGEST_LEN;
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

/// Private witness: s and the path of the eligibility leaf.
pub struct PermitWitness<'a> {
    pub secret: &'a SecretField,
    pub path: &'a MerklePath,
}

/// AIR of the permit proof for an eligibility tree of `depth` levels.
pub struct PermitAir {
    p2: P2Air,
    depth: usize,
    program: Program,
}

impl PermitAir {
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
        rows.push(Row::Tagged {
            primary: Primary::Secret,
            ext: Ext::ElectionId,
            domain: Domain::Commitment,
            output: Some(pv::COMMITMENT),
        });
        let program = Program {
            rows,
            root_row: depth + 1,
            pv_root: pv::ROOT,
            pv_election_id: pv::ELECTION_ID,
        };
        program.assert_well_formed();
        Ok(Self {
            p2: p2_air(),
            depth,
            program,
        })
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    pub fn program(&self) -> &Program {
        &self.program
    }

    /// Trace for the witness. A path of another depth is an error; a wrong witness is not detected
    /// here (its trace violates the constraints).
    pub fn generate_trace(
        &self,
        w: &PermitWitness<'_>,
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

impl BaseAir<F> for PermitAir {
    fn width(&self) -> usize {
        self.program.width()
    }

    fn num_public_values(&self) -> usize {
        pv::LEN
    }

    fn max_constraint_degree(&self) -> Option<usize> {
        Some(MAX_CONSTRAINT_DEGREE)
    }
}

impl<AB: AirBuilder<F = F>> Air<AB> for PermitAir {
    fn eval(&self, builder: &mut AB) {
        self.program.eval(&self.p2, builder);
    }
}
