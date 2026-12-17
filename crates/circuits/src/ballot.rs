// SPDX-License-Identifier: MIT OR Apache-2.0

//! Proof 2, the **ballot proof** (*oy ispatı*, adapted from the source `VoterAir`): "my C_e is in
//! the frozen voting tree, N_e is derived from the same s, and my vote is a valid choice".
//!
//! Public: voting root, election id, N_e, vote. Private: s and the Merkle path.
//!
//! | row | computes | input |
//! |---|---|---|
//! | 0 | leaf C_e = H(s ‖ election_id ‖ COMMITMENT) | s |
//! | 1 ..= d | Merkle levels; row d gives the voting root | row before |
//! | d+1 | N_e = H(s ‖ election_id ‖ NULLIFIER) | s |
//!
//! The vote is constrained to `0..choices` (candidates, then the blank vote if the manifest has
//! one; question S2.3). Like every public value it is also bound to the proof through the
//! Fiat–Shamir transcript, so changing it invalidates the proof.

use p3_air::{Air, AirBuilder, BaseAir};
use p3_field::PrimeCharacteristicRing;
use p3_matrix::dense::RowMajorMatrix;
use zkv_core::derive::{Nullifier, SecretField};
use zkv_core::election::{ElectionId, Vote};
use zkv_core::field::{DIGEST_LEN, Digest, F};
use zkv_core::manifest::MAX_CANDIDATES;
use zkv_core::merkle::{MerklePath, depth_supported};
use zkv_core::poseidon2::{Domain, EXT_LEN};

use crate::CircuitError;
use crate::rows::{Ext, MAX_CONSTRAINT_DEGREE, P2Air, Primary, Program, Row, p2_air};

/// Most choices a ballot can have: every candidate plus the blank vote.
pub const MAX_CHOICES: u32 = MAX_CANDIDATES as u32 + 1;
/// Fewest choices (`Manifest::validate` asks for two).
pub const MIN_CHOICES: u32 = 2;

/// Public values layout.
pub mod pv {
    use super::{DIGEST_LEN, EXT_LEN};
    pub const ROOT: usize = 0;
    pub const ELECTION_ID: usize = ROOT + DIGEST_LEN;
    pub const NULLIFIER: usize = ELECTION_ID + EXT_LEN;
    pub const VOTE: usize = NULLIFIER + DIGEST_LEN;
    pub const LEN: usize = VOTE + 1;
}

/// The statement of a ballot proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BallotPublic {
    pub voting_root: Digest,
    pub election_id: ElectionId,
    pub nullifier: Nullifier,
    pub vote: Vote,
}

impl BallotPublic {
    pub fn to_fields(&self) -> Vec<F> {
        let mut v = Vec::with_capacity(pv::LEN);
        v.extend_from_slice(&self.voting_root.0);
        v.extend_from_slice(self.election_id.elements());
        v.extend_from_slice(&self.nullifier.0.0);
        v.push(F::from_u32(self.vote.0));
        v
    }

    /// Inverse of [`Self::to_fields`]; `None` on a wrong length or a vote that is not a `u32`.
    pub fn from_fields(v: &[F]) -> Option<Self> {
        use p3_field::PrimeField32;
        if v.len() != pv::LEN {
            return None;
        }
        let digest = |at: usize| Digest(v[at..at + DIGEST_LEN].try_into().expect("length"));
        Some(Self {
            voting_root: digest(pv::ROOT),
            election_id: ElectionId(
                v[pv::ELECTION_ID..pv::ELECTION_ID + EXT_LEN]
                    .try_into()
                    .expect("length"),
            ),
            nullifier: Nullifier(digest(pv::NULLIFIER)),
            vote: Vote(v[pv::VOTE].as_canonical_u32()),
        })
    }
}

/// Private witness: s and the path of C_e in the voting tree.
pub struct BallotWitness<'a> {
    pub secret: &'a SecretField,
    pub path: &'a MerklePath,
}

/// AIR of the ballot proof for a voting tree of `depth` levels and `choices` valid votes.
pub struct BallotAir {
    p2: P2Air,
    depth: usize,
    choices: u32,
    program: Program,
}

impl BallotAir {
    pub fn new(depth: usize, choices: u32) -> Result<Self, CircuitError> {
        if !depth_supported(depth) {
            return Err(CircuitError::Depth(depth));
        }
        if !(MIN_CHOICES..=MAX_CHOICES).contains(&choices) {
            return Err(CircuitError::Choices(choices));
        }
        let mut rows = vec![Row::Tagged {
            primary: Primary::Secret,
            ext: Ext::ElectionId,
            domain: Domain::Commitment,
            output: None,
        }];
        rows.extend(core::iter::repeat_n(Row::Level, depth));
        rows.push(Row::Tagged {
            primary: Primary::Secret,
            ext: Ext::ElectionId,
            domain: Domain::Nullifier,
            output: Some(pv::NULLIFIER),
        });
        let program = Program {
            rows,
            root_row: depth,
            pv_root: pv::ROOT,
            pv_election_id: pv::ELECTION_ID,
        };
        program.assert_well_formed();
        Ok(Self {
            p2: p2_air(),
            depth,
            choices,
            program,
        })
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    pub fn choices(&self) -> u32 {
        self.choices
    }

    pub fn program(&self) -> &Program {
        &self.program
    }

    pub fn generate_trace(
        &self,
        w: &BallotWitness<'_>,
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

impl BaseAir<F> for BallotAir {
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

impl<AB: AirBuilder<F = F>> Air<AB> for BallotAir {
    fn eval(&self, builder: &mut AB) {
        self.program.eval(&self.p2, builder);

        // vote ∈ 0..choices: ∏ (vote − c) = 0. The vote is a public value, so the product has
        // trace degree 0 and the constraint degree 1.
        let vote: AB::Expr = builder.public_values()[pv::VOTE].into();
        let range = (0..self.choices)
            .map(|c| vote.clone() - AB::Expr::from_u32(c))
            .product::<AB::Expr>();
        builder.when_first_row().assert_zero(range);
    }
}

/// What the ballot proofs of one election are verified against: the admin-signed voting root, the
/// election id, and the manifest's tree depth and choice count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ElectionShape {
    pub voting_root: Digest,
    pub election_id: ElectionId,
    pub tree_depth: usize,
    pub choices: u32,
}

impl ElectionShape {
    /// The statement a ballot `(nullifier, vote)` of this election proves.
    pub fn public(&self, nullifier: Nullifier, vote: Vote) -> BallotPublic {
        BallotPublic {
            voting_root: self.voting_root,
            election_id: self.election_id,
            nullifier,
            vote,
        }
    }
}

/// A stored ballot: N_e, the vote and the proof bytes. Holds no identity, leaf or path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ballot {
    pub nullifier: Nullifier,
    pub vote: Vote,
    pub proof: Vec<u8>,
}

impl Ballot {
    /// Decode and verify the proof for this election. A vote outside the choices, malformed bytes
    /// and a proof that does not verify are errors.
    pub fn verify(&self, shape: &ElectionShape) -> Result<crate::stark::Proof, CircuitError> {
        if self.proof.len() > crate::stark::MAX_PROOF_BYTES {
            return Err(CircuitError::Verify("proof too large".into()));
        }
        let proof = crate::stark::deserialize(&self.proof)
            .ok_or_else(|| CircuitError::Verify("malformed proof".into()))?;
        crate::stark::verify_ballot(
            &proof,
            &shape.public(self.nullifier, self.vote),
            shape.tree_depth,
            shape.choices,
        )?;
        Ok(proof)
    }
}

/// [`Ballot::verify`] of every ballot, in order: on all cores natively, one after another in a browser.
pub fn verify_ballots(ballots: &[Ballot], shape: &ElectionShape) -> Vec<Result<(), CircuitError>> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use p3_maybe_rayon::prelude::*;
        ballots
            .par_iter()
            .map(|b| b.verify(shape).map(drop))
            .collect()
    }
    #[cfg(target_arch = "wasm32")]
    ballots.iter().map(|b| b.verify(shape).map(drop)).collect()
}
