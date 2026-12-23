// SPDX-License-Identifier: MIT OR Apache-2.0

//! Shared machinery of the voter circuits (adapted from `plonky3-test-with-wasm@90ee868`, `air.rs`): one
//! Poseidon2 permutation per trace row, and a short *program* saying what each row hashes.
//!
//! The program is generic over the hash suite ([`zkv_core::suite`]): [`Narrow`] (width 16, 8-element digests)
//! for the BabyBear⁴ profile, [`Wide`] (width 32, 15-element digests, tagged Merkle nodes) for the BabyBear⁸
//! profile. [`CircuitSuite`] adds what the AIR needs of a suite: Plonky3's Poseidon2 AIR of that width.
//!
//! Columns of a row: the Poseidon2 columns of `p3-poseidon2-air`, then
//!
//! | columns | content |
//! |---|---|
//! | `secret[8]` | s as field elements, the same on every row |
//! | `sibling[D]` | Merkle sibling of a level row (`D` = the suite's digest length) |
//! | `bit` | direction of a level row: 1 = the running node is the right child |
//! | `sel[n]` | one-hot row role: `sel[r] = 1` exactly on row `r` of the program |
//!
//! The selectors form a shift register pinned on the first row, so a prover cannot move a role to another
//! row. Rows after the program are padding: unconstrained permutations of zeros. Every input layout is the
//! one in `zkv_core::suite`, and trace generation builds rows with the same functions, so in-circuit values
//! equal the out-of-circuit reference (`zkv_core::derive`).
//!
//! **Every input cell of a program row is constrained.** The narrow suite's layout has no free cell. The wide
//! suite has some (s's zero padding, the zeros after the election id, a Merkle node's zero and tag), and each
//! is constrained here: a free cell would let a prover hash something other than the reference value, for
//! example a second N_e for the same s. For the narrow suite these extra constraints are empty, so its AIR
//! (columns, constraints and their order) is exactly the one before the suites existed.

use core::borrow::Borrow;
use core::marker::PhantomData;

use p3_air::{Air, AirBuilder, WindowAccess};
use p3_baby_bear::{
    BABYBEAR_POSEIDON2_HALF_FULL_ROUNDS, BABYBEAR_POSEIDON2_PARTIAL_ROUNDS_16,
    BABYBEAR_POSEIDON2_PARTIAL_ROUNDS_32, BABYBEAR_POSEIDON2_RC_16_EXTERNAL_FINAL,
    BABYBEAR_POSEIDON2_RC_16_EXTERNAL_INITIAL, BABYBEAR_POSEIDON2_RC_16_INTERNAL,
    BABYBEAR_POSEIDON2_RC_32_EXTERNAL_FINAL, BABYBEAR_POSEIDON2_RC_32_EXTERNAL_INITIAL,
    BABYBEAR_POSEIDON2_RC_32_INTERNAL, BABYBEAR_S_BOX_DEGREE, GenericPoseidon2LinearLayersBabyBear,
};
use p3_field::PrimeCharacteristicRing;
use p3_matrix::dense::RowMajorMatrix;
use p3_poseidon2_air::{Poseidon2Air, Poseidon2Cols, RoundConstants, generate_trace_rows};
use p3_uni_stark::SubAirBuilder;
use zkv_core::derive::SECRET_ELEMS;
use zkv_core::field::F;
use zkv_core::merkle::MerklePath;
use zkv_core::poseidon2::{Domain, EXT_LEN};
use zkv_core::suite::{self, Narrow, Suite, SuiteDigest, Wide};

use crate::CircuitError;

pub const SBOX_DEGREE: u64 = BABYBEAR_S_BOX_DEGREE;
pub const SBOX_REGISTERS: usize = 1;
/// Full rounds on each side; the same for both widths (8 full rounds in all).
pub const HALF_FULL_ROUNDS: usize = BABYBEAR_POSEIDON2_HALF_FULL_ROUNDS;
/// Partial rounds of the narrow suite (width 16).
pub const PARTIAL_ROUNDS: usize = BABYBEAR_POSEIDON2_PARTIAL_ROUNDS_16;
/// Partial rounds of the wide suite (width 32).
pub const PARTIAL_ROUNDS_WIDE: usize = BABYBEAR_POSEIDON2_PARTIAL_ROUNDS_32;

/// Trace height (2^8 rows). The hiding PCS needs `height >= 2 · (queries + D · opening points)`, D the degree of
/// the extension field and two opening points: 92 with the BabyBear⁴ profile's 38 queries, 184 with the
/// BabyBear⁸ profile's 76. The soundness estimates in [`crate::security`] use this height, and the verifiers
/// accept no other ([`check_height`]).
pub const LOG_TRACE_ROWS: usize = 8;
pub const TRACE_ROWS: usize = 1 << LOG_TRACE_ROWS;

/// `degree_bits` of every honest voter proof: log₂ of the trace height, plus one because the hiding PCS
/// commits to the trace interleaved with as many random rows.
const PROOF_DEGREE_BITS: usize = LOG_TRACE_ROWS + 1;

/// Refuses a voter proof whose trace is not [`TRACE_ROWS`] high.
///
/// The height is a field of the proof, so its prover chooses it, and the STARK verifier accepts every height
/// whose constraints hold: an eligible voter can repeat the padding rows. Every native verifier of a voter
/// proof calls this first, for two reasons:
///
/// - The aggregation circuit is built for proofs of one shape. One counted ballot of another height would
///   make the aggregation of the whole election fail, after the voting has closed.
/// - The published bit levels ([`crate::security`]) are computed for this height; soundness falls as the
///   trace grows.
pub(crate) fn check_height(degree_bits: usize) -> Result<(), CircuitError> {
    if degree_bits == PROOF_DEGREE_BITS {
        Ok(())
    } else {
        Err(CircuitError::Height(degree_bits))
    }
}

/// Constraint degree of every row (Poseidon2 with one S-box register, and the Merkle mux).
pub const MAX_CONSTRAINT_DEGREE: usize = 3;

/// Poseidon2 AIR of the narrow suite.
pub type P2Air = Poseidon2Air<
    F,
    GenericPoseidon2LinearLayersBabyBear,
    { zkv_core::poseidon2::WIDTH },
    SBOX_DEGREE,
    SBOX_REGISTERS,
    HALF_FULL_ROUNDS,
    PARTIAL_ROUNDS,
>;
type P2Cols<T> = Poseidon2Cols<
    T,
    { zkv_core::poseidon2::WIDTH },
    SBOX_DEGREE,
    SBOX_REGISTERS,
    HALF_FULL_ROUNDS,
    PARTIAL_ROUNDS,
>;

/// Poseidon2 AIR of the wide suite.
pub type P2AirWide = Poseidon2Air<
    F,
    GenericPoseidon2LinearLayersBabyBear,
    { zkv_core::poseidon2_wide::WIDTH },
    SBOX_DEGREE,
    SBOX_REGISTERS,
    HALF_FULL_ROUNDS,
    PARTIAL_ROUNDS_WIDE,
>;
type P2ColsWide<T> = Poseidon2Cols<
    T,
    { zkv_core::poseidon2_wide::WIDTH },
    SBOX_DEGREE,
    SBOX_REGISTERS,
    HALF_FULL_ROUNDS,
    PARTIAL_ROUNDS_WIDE,
>;

/// Poseidon2 columns of one row, narrow suite.
pub const P2_COLS: usize = p3_poseidon2_air::num_cols::<
    { zkv_core::poseidon2::WIDTH },
    SBOX_DEGREE,
    SBOX_REGISTERS,
    HALF_FULL_ROUNDS,
    PARTIAL_ROUNDS,
>();
/// Poseidon2 columns of one row, wide suite.
pub const P2_COLS_WIDE: usize = p3_poseidon2_air::num_cols::<
    { zkv_core::poseidon2_wide::WIDTH },
    SBOX_DEGREE,
    SBOX_REGISTERS,
    HALF_FULL_ROUNDS,
    PARTIAL_ROUNDS_WIDE,
>();

/// The constants of `default_babybear_poseidon2_16`, which `zkv_core::poseidon2` uses natively.
pub fn round_constants()
-> RoundConstants<F, { zkv_core::poseidon2::WIDTH }, HALF_FULL_ROUNDS, PARTIAL_ROUNDS> {
    RoundConstants::new(
        BABYBEAR_POSEIDON2_RC_16_EXTERNAL_INITIAL,
        BABYBEAR_POSEIDON2_RC_16_INTERNAL,
        BABYBEAR_POSEIDON2_RC_16_EXTERNAL_FINAL,
    )
}

/// The constants of `default_babybear_poseidon2_32`, which `zkv_core::poseidon2_wide` uses natively.
pub fn round_constants_wide()
-> RoundConstants<F, { zkv_core::poseidon2_wide::WIDTH }, HALF_FULL_ROUNDS, PARTIAL_ROUNDS_WIDE> {
    RoundConstants::new(
        BABYBEAR_POSEIDON2_RC_32_EXTERNAL_INITIAL,
        BABYBEAR_POSEIDON2_RC_32_INTERNAL,
        BABYBEAR_POSEIDON2_RC_32_EXTERNAL_FINAL,
    )
}

/// The narrow suite's Poseidon2 AIR.
pub fn p2_air() -> P2Air {
    Poseidon2Air::new(round_constants())
}

/// What the row program needs of a hash suite: Plonky3's Poseidon2 AIR of the suite's width, and where its
/// input and output cells are in a row. Implemented for [`Narrow`] and [`Wide`] only.
pub trait CircuitSuite: Suite {
    /// The Poseidon2 AIR of one row.
    type P2Air: Sync + Send;
    /// Its columns.
    const P2_COLS: usize;

    /// The AIR, with the constants of the suite's native permutation.
    fn p2_air() -> Self::P2Air;
    /// The Poseidon2 constraints, on the first [`Self::P2_COLS`] columns.
    fn eval_p2<AB: AirBuilder<F = F>>(air: &Self::P2Air, builder: &mut AB);
    /// The permutation's input cells (`WIDTH` of them) among a row's Poseidon2 columns.
    fn inputs<T>(p2_row: &[T]) -> &[T];
    /// The permutation's output cells (`WIDTH`): the state after the last full round.
    fn outputs<T>(p2_row: &[T]) -> &[T];
    /// The Poseidon2 columns of the trace for these row inputs.
    fn generate_p2(inputs: Vec<Self::State>) -> RowMajorMatrix<F>;
}

impl CircuitSuite for Narrow {
    type P2Air = P2Air;
    const P2_COLS: usize = P2_COLS;

    fn p2_air() -> P2Air {
        p2_air()
    }

    fn eval_p2<AB: AirBuilder<F = F>>(air: &P2Air, builder: &mut AB) {
        let mut sub = SubAirBuilder::<AB, P2Air, AB::Var>::new(builder, 0..P2_COLS);
        air.eval(&mut sub);
    }

    fn inputs<T>(p2_row: &[T]) -> &[T] {
        let cols: &P2Cols<T> = p2_row.borrow();
        &cols.inputs
    }

    fn outputs<T>(p2_row: &[T]) -> &[T] {
        let cols: &P2Cols<T> = p2_row.borrow();
        &cols.ending_full_rounds[HALF_FULL_ROUNDS - 1].post
    }

    fn generate_p2(inputs: Vec<Self::State>) -> RowMajorMatrix<F> {
        generate_trace_rows::<
            F,
            GenericPoseidon2LinearLayersBabyBear,
            { zkv_core::poseidon2::WIDTH },
            SBOX_DEGREE,
            SBOX_REGISTERS,
            HALF_FULL_ROUNDS,
            PARTIAL_ROUNDS,
        >(inputs, &round_constants(), 0)
    }
}

impl CircuitSuite for Wide {
    type P2Air = P2AirWide;
    const P2_COLS: usize = P2_COLS_WIDE;

    fn p2_air() -> P2AirWide {
        Poseidon2Air::new(round_constants_wide())
    }

    fn eval_p2<AB: AirBuilder<F = F>>(air: &P2AirWide, builder: &mut AB) {
        let mut sub = SubAirBuilder::<AB, P2AirWide, AB::Var>::new(builder, 0..P2_COLS_WIDE);
        air.eval(&mut sub);
    }

    fn inputs<T>(p2_row: &[T]) -> &[T] {
        let cols: &P2ColsWide<T> = p2_row.borrow();
        &cols.inputs
    }

    fn outputs<T>(p2_row: &[T]) -> &[T] {
        let cols: &P2ColsWide<T> = p2_row.borrow();
        &cols.ending_full_rounds[HALF_FULL_ROUNDS - 1].post
    }

    fn generate_p2(inputs: Vec<Self::State>) -> RowMajorMatrix<F> {
        generate_trace_rows::<
            F,
            GenericPoseidon2LinearLayersBabyBear,
            { zkv_core::poseidon2_wide::WIDTH },
            SBOX_DEGREE,
            SBOX_REGISTERS,
            HALF_FULL_ROUNDS,
            PARTIAL_ROUNDS_WIDE,
        >(inputs, &round_constants_wide(), 0)
    }
}

/// First column of s.
const fn secret_col<S: CircuitSuite>() -> usize {
    S::P2_COLS
}

/// First column of the Merkle sibling.
const fn sibling_col<S: CircuitSuite>() -> usize {
    secret_col::<S>() + SECRET_ELEMS
}

/// Column of the direction bit.
const fn bit_col<S: CircuitSuite>() -> usize {
    sibling_col::<S>() + S::DIGEST_LEN
}

/// Columns before the selectors.
pub const fn base_cols<S: CircuitSuite>() -> usize {
    bit_col::<S>() + 1
}

/// Columns before the selectors, narrow suite.
pub const BASE_COLS: usize = base_cols::<Narrow>();

/// First input field of a tagged row (indices `0..DIGEST_LEN`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primary {
    /// s (8 elements; the wide suite pads it with zeros).
    Secret,
    /// The previous row's output (e.g. K for the eligibility leaf).
    Previous,
}

/// Second input field of a tagged row (the 7 elements from `EXT_OFFSET`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ext {
    Zeros,
    /// The election id, from the public values.
    ElectionId,
}

/// What one row of the program hashes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// `primary ‖ ext ‖ tag`; with `output = Some(i)` the digest must equal public values `i..i + D`.
    Tagged {
        primary: Primary,
        ext: Ext,
        domain: Domain,
        output: Option<usize>,
    },
    /// One Merkle level over the previous row's output: `bit ? sibling ‖ node : node ‖ sibling` (then the
    /// suite's Merkle tag, if it has one).
    Level,
}

/// A row program over the hash suite `S`, and where its public values are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program<S> {
    pub rows: Vec<Row>,
    /// Row whose output is the tree root (the last level).
    pub root_row: usize,
    /// Public value offsets of the root and the election id.
    pub pv_root: usize,
    pub pv_election_id: usize,
    suite: PhantomData<S>,
}

impl<S: CircuitSuite> Program<S> {
    /// A program; checked with [`Self::assert_well_formed`].
    pub fn new(rows: Vec<Row>, root_row: usize, pv_root: usize, pv_election_id: usize) -> Self {
        let program = Self {
            rows,
            root_row,
            pv_root,
            pv_election_id,
            suite: PhantomData,
        };
        program.assert_well_formed();
        program
    }

    pub fn num_selectors(&self) -> usize {
        self.rows.len()
    }

    pub fn width(&self) -> usize {
        base_cols::<S>() + self.num_selectors()
    }

    /// Structural checks; a program that fails them is a bug, not bad input.
    pub fn assert_well_formed(&self) {
        assert!(
            self.rows.len() < TRACE_ROWS,
            "program longer than the trace"
        );
        assert!(
            matches!(
                self.rows[0],
                Row::Tagged {
                    primary: Primary::Secret,
                    ..
                }
            ),
            "the first row cannot read a previous row"
        );
        assert!(matches!(self.rows[self.root_row], Row::Level));
    }

    /// Constraints of the program (call from `Air::eval`).
    pub fn eval<AB: AirBuilder<F = F>>(&self, p2: &S::P2Air, builder: &mut AB) {
        // Every row is a valid Poseidon2 permutation.
        S::eval_p2(p2, builder);

        let d = S::DIGEST_LEN;
        let (secret_at, sibling_at, bit_at, base) = (
            secret_col::<S>(),
            sibling_col::<S>(),
            bit_col::<S>(),
            base_cols::<S>(),
        );
        let n_sel = self.num_selectors();
        let main = builder.main();
        let local: Vec<AB::Var> = main.current_slice().to_vec();
        let next: Vec<AB::Var> = main.next_slice().to_vec();
        let pis: Vec<AB::Expr> = builder.public_values().iter().map(|&p| p.into()).collect();
        let local_in = S::inputs(&local[..S::P2_COLS]);
        let next_in = S::inputs(&next[..S::P2_COLS]);
        let local_out = &S::outputs(&local[..S::P2_COLS])[..d];
        let local_sel = &local[base..base + n_sel];
        let next_sel = &next[base..base + n_sel];
        let secret = &local[secret_at..secret_at + SECRET_ELEMS];

        // Selector shift register: row 0 is e_0 and each row shifts the one-hot by one.
        {
            let mut first = builder.when_first_row();
            first.assert_one(local_sel[0]);
            for &s in &local_sel[1..] {
                first.assert_zero(s);
            }
        }
        {
            let mut t = builder.when_transition();
            t.assert_zero(next_sel[0]);
            for r in 1..n_sel {
                t.assert_eq(next_sel[r], local_sel[r - 1]);
            }
            // s is the same on every row.
            for j in 0..SECRET_ELEMS {
                t.assert_eq(next[secret_at + j], local[secret_at + j]);
            }
        }
        builder.assert_bool(local[bit_at]);

        for (r, row) in self.rows.iter().enumerate() {
            let Row::Tagged {
                primary,
                ext,
                domain,
                output,
            } = *row
            else {
                continue;
            };
            let mut b = builder.when(local_sel[r]);
            if primary == Primary::Secret {
                for j in 0..SECRET_ELEMS {
                    b.assert_eq(local_in[j], secret[j]);
                }
                // Wide suite only: s is padded with zeros up to the digest length.
                for &x in &local_in[SECRET_ELEMS..d] {
                    b.assert_zero(x);
                }
            }
            for j in 0..EXT_LEN {
                let x = local_in[S::EXT_OFFSET + j];
                match ext {
                    Ext::Zeros => b.assert_zero(x),
                    Ext::ElectionId => b.assert_eq(x, pis[self.pv_election_id + j].clone()),
                }
            }
            // Wide suite only: zeros between the election id and the tag.
            for &x in &local_in[S::EXT_OFFSET + EXT_LEN..S::TAG_INDEX] {
                b.assert_zero(x);
            }
            b.assert_eq(local_in[S::TAG_INDEX], AB::Expr::from(domain.tag()));
            if let Some(at) = output {
                for j in 0..d {
                    b.assert_eq(local_out[j], pis[at + j].clone());
                }
            }
            if primary == Primary::Previous {
                // Checked from the row before: its output is this row's first input field. On the
                // wrap-around (last row -> row 0) `next_sel[r]` is zero, as r > 0.
                let mut b = builder.when(next_sel[r]);
                for j in 0..d {
                    b.assert_eq(next_in[j], local_out[j]);
                }
            }
        }

        // Level rows: next.input = bit ? sibling ‖ node : node ‖ sibling, node = this row's output.
        // Degree 3: selector · bit · (sibling − node). Not guarded by `is_transition`: on the
        // wrap-around the next-row selectors of level rows (r > 0) are zero.
        let is_level: AB::Expr = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| matches!(row, Row::Level))
            .map(|(r, _)| next_sel[r].into())
            .sum();
        let bit: AB::Expr = next[bit_at].into();
        {
            let mut b = builder.when(is_level);
            for j in 0..d {
                let node: AB::Expr = local_out[j].into();
                let sib: AB::Expr = next[sibling_at + j].into();
                b.assert_eq(
                    next_in[j],
                    node.clone() + bit.clone() * (sib.clone() - node.clone()),
                );
                b.assert_eq(next_in[d + j], sib.clone() + bit.clone() * (node - sib));
            }
            // Wide suite only: the node's zero and its Merkle tag.
            if let Some(tag) = S::MERKLE_TAG {
                for &x in &next_in[2 * d..S::TAG_INDEX] {
                    b.assert_zero(x);
                }
                b.assert_eq(next_in[S::TAG_INDEX], AB::Expr::from(tag.tag()));
            }
        }

        // The last level's output is the public root.
        let mut b = builder.when(local_sel[self.root_row]);
        for j in 0..d {
            b.assert_eq(local_out[j], pis[self.pv_root + j].clone());
        }
    }

    /// Execution trace for the witness. Does not check the witness: a wrong one gives a trace that
    /// violates the constraints. Panics if the path length differs from the program's levels.
    pub fn generate_trace(
        &self,
        secret: &[F; SECRET_ELEMS],
        election_id: &[F; EXT_LEN],
        path: &MerklePath<S::Digest>,
    ) -> RowMajorMatrix<F> {
        let levels = self.rows.iter().filter(|r| matches!(r, Row::Level)).count();
        assert_eq!(path.siblings.len(), levels, "path length");
        assert_eq!(path.bits.len(), levels, "path bits");
        let n_sel = self.num_selectors();
        let width = self.width();
        let d = S::DIGEST_LEN;

        let mut inputs: Vec<S::State> = vec![S::zero_state(); TRACE_ROWS];
        // Per row: (sibling, bit) of a level row.
        let mut level_cols: Vec<Option<(S::Digest, bool)>> = vec![None; TRACE_ROWS];
        let mut prev = S::Digest::ZERO;
        let mut level = 0;
        for (r, row) in self.rows.iter().enumerate() {
            inputs[r] = match *row {
                Row::Tagged {
                    primary,
                    ext,
                    domain,
                    ..
                } => {
                    let p: &[F] = match primary {
                        Primary::Secret => secret,
                        Primary::Previous => prev.as_slice(),
                    };
                    let e = match ext {
                        Ext::Zeros => [F::ZERO; EXT_LEN],
                        Ext::ElectionId => *election_id,
                    };
                    suite::tagged_input::<S>(p, &e, domain)
                }
                Row::Level => {
                    let (sib, right) = (path.siblings[level], path.bits[level]);
                    level_cols[r] = Some((sib, right));
                    level += 1;
                    if right {
                        suite::compress_input::<S>(&sib, &prev)
                    } else {
                        suite::compress_input::<S>(&prev, &sib)
                    }
                }
            };
            prev = suite::hash::<S>(inputs[r]);
        }

        let p2_trace = S::generate_p2(inputs);
        debug_assert_eq!(p2_trace.width, S::P2_COLS);

        let mut values = Vec::with_capacity(TRACE_ROWS * width);
        for (r, p2_row) in p2_trace.values.chunks_exact(S::P2_COLS).enumerate() {
            values.extend_from_slice(p2_row);
            values.extend_from_slice(secret);
            match level_cols[r] {
                Some((sib, right)) => {
                    values.extend_from_slice(sib.as_slice());
                    values.push(F::from_bool(right));
                }
                None => {
                    values.extend(core::iter::repeat_n(F::ZERO, d));
                    values.push(F::ZERO);
                }
            }
            values.extend((0..n_sel).map(|s| F::from_bool(s == r)));
        }
        RowMajorMatrix::new(values, width)
    }
}

/// The digest of every row of an honest narrow-suite trace, in order (tests and debugging).
pub fn row_outputs(trace: &RowMajorMatrix<F>, rows: usize) -> Vec<zkv_core::field::Digest> {
    row_outputs_of::<Narrow>(trace, rows)
}

/// The digest of every row of an honest trace of suite `S`, in order (tests and debugging).
pub fn row_outputs_of<S: CircuitSuite>(trace: &RowMajorMatrix<F>, rows: usize) -> Vec<S::Digest> {
    use p3_matrix::Matrix;
    (0..rows)
        .map(|r| {
            let row: Vec<F> = trace.row(r).expect("row in range").into_iter().collect();
            S::Digest::from_slice(&S::outputs(&row[..S::P2_COLS])[..S::DIGEST_LEN])
        })
        .collect()
}
