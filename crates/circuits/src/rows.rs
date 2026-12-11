// SPDX-License-Identifier: MIT OR Apache-2.0

//! Shared machinery of the two voter circuits (adapted from `plonky3-test-with-wasm@90ee868`,
//! `air.rs`): one Poseidon2 permutation per trace row, and a short *program* saying what each row
//! hashes.
//!
//! Columns of a row: the Poseidon2 columns of `p3-poseidon2-air`, then
//!
//! | columns | content |
//! |---|---|
//! | `secret[8]` | s as field elements, the same on every row |
//! | `sibling[8]` | Merkle sibling of a level row |
//! | `bit` | direction of a level row: 1 = the running node is the right child |
//! | `sel[n]` | one-hot row role: `sel[r] = 1` exactly on row `r` of the program |
//!
//! The selectors form a shift register pinned on the first row, so a prover cannot move a role to
//! another row. Rows after the program are padding: unconstrained permutations of zeros. Every input
//! layout is the one in `zkv_core::poseidon2`, and trace generation builds rows with the same
//! functions, so in-circuit values equal the out-of-circuit reference (`zkv_core::derive`).

use core::borrow::Borrow;

use p3_air::{Air, AirBuilder, WindowAccess};
use p3_baby_bear::{
    BABYBEAR_POSEIDON2_HALF_FULL_ROUNDS, BABYBEAR_POSEIDON2_PARTIAL_ROUNDS_16,
    BABYBEAR_POSEIDON2_RC_16_EXTERNAL_FINAL, BABYBEAR_POSEIDON2_RC_16_EXTERNAL_INITIAL,
    BABYBEAR_POSEIDON2_RC_16_INTERNAL, BABYBEAR_S_BOX_DEGREE, GenericPoseidon2LinearLayersBabyBear,
};
use p3_field::PrimeCharacteristicRing;
use p3_matrix::dense::RowMajorMatrix;
use p3_poseidon2_air::{Poseidon2Air, Poseidon2Cols, RoundConstants, generate_trace_rows};
use p3_uni_stark::SubAirBuilder;
use zkv_core::field::{DIGEST_LEN, Digest, F};
use zkv_core::merkle::MerklePath;
use zkv_core::poseidon2::{
    Domain, EXT_LEN, EXT_OFFSET, State, TAG_INDEX, WIDTH, compress_input, hash, tagged_input,
};

pub const SBOX_DEGREE: u64 = BABYBEAR_S_BOX_DEGREE;
pub const SBOX_REGISTERS: usize = 1;
pub const HALF_FULL_ROUNDS: usize = BABYBEAR_POSEIDON2_HALF_FULL_ROUNDS;
pub const PARTIAL_ROUNDS: usize = BABYBEAR_POSEIDON2_PARTIAL_ROUNDS_16;

/// Trace height (2^8 rows). The hiding PCS needs `height >= 2 · (queries + 4 · opening points)`,
/// 92 with 38 queries; the soundness estimates in [`crate::security`] use this height.
pub const LOG_TRACE_ROWS: usize = 8;
pub const TRACE_ROWS: usize = 1 << LOG_TRACE_ROWS;

/// Constraint degree of every row (Poseidon2 with one S-box register, and the Merkle mux).
pub const MAX_CONSTRAINT_DEGREE: usize = 3;

pub type P2Air = Poseidon2Air<
    F,
    GenericPoseidon2LinearLayersBabyBear,
    WIDTH,
    SBOX_DEGREE,
    SBOX_REGISTERS,
    HALF_FULL_ROUNDS,
    PARTIAL_ROUNDS,
>;
type P2Cols<T> =
    Poseidon2Cols<T, WIDTH, SBOX_DEGREE, SBOX_REGISTERS, HALF_FULL_ROUNDS, PARTIAL_ROUNDS>;

/// Poseidon2 columns of one row.
pub const P2_COLS: usize = p3_poseidon2_air::num_cols::<
    WIDTH,
    SBOX_DEGREE,
    SBOX_REGISTERS,
    HALF_FULL_ROUNDS,
    PARTIAL_ROUNDS,
>();
const SECRET: usize = P2_COLS;
const SIBLING: usize = SECRET + DIGEST_LEN;
const BIT: usize = SIBLING + DIGEST_LEN;
/// Columns before the selectors.
pub const BASE_COLS: usize = BIT + 1;

/// The constants of `default_babybear_poseidon2_16`, which `zkv_core::poseidon2` uses natively.
pub fn round_constants() -> RoundConstants<F, WIDTH, HALF_FULL_ROUNDS, PARTIAL_ROUNDS> {
    RoundConstants::new(
        BABYBEAR_POSEIDON2_RC_16_EXTERNAL_INITIAL,
        BABYBEAR_POSEIDON2_RC_16_INTERNAL,
        BABYBEAR_POSEIDON2_RC_16_EXTERNAL_FINAL,
    )
}

pub fn p2_air() -> P2Air {
    Poseidon2Air::new(round_constants())
}

/// First input field of a tagged row (`zkv_core::poseidon2` layout, indices `0..8`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primary {
    /// s.
    Secret,
    /// The previous row's output (e.g. K for the eligibility leaf).
    Previous,
}

/// Second input field of a tagged row (indices `8..15`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ext {
    Zeros,
    /// The election id, from the public values.
    ElectionId,
}

/// What one row of the program hashes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// `primary ‖ ext ‖ tag`; with `output = Some(i)` the digest must equal public values `i..i + 8`.
    Tagged {
        primary: Primary,
        ext: Ext,
        domain: Domain,
        output: Option<usize>,
    },
    /// One Merkle level over the previous row's output: `bit ? sibling ‖ node : node ‖ sibling`.
    Level,
}

/// A row program and where its public values are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub rows: Vec<Row>,
    /// Row whose output is the tree root (the last level).
    pub root_row: usize,
    /// Public value offsets of the root and the election id.
    pub pv_root: usize,
    pub pv_election_id: usize,
}

impl Program {
    pub fn num_selectors(&self) -> usize {
        self.rows.len()
    }

    pub fn width(&self) -> usize {
        BASE_COLS + self.num_selectors()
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
    pub fn eval<AB: AirBuilder<F = F>>(&self, p2: &P2Air, builder: &mut AB) {
        // Every row is a valid Poseidon2 permutation.
        {
            let mut sub = SubAirBuilder::<AB, P2Air, AB::Var>::new(builder, 0..P2_COLS);
            p2.eval(&mut sub);
        }

        let n_sel = self.num_selectors();
        let main = builder.main();
        let local: Vec<AB::Var> = main.current_slice().to_vec();
        let next: Vec<AB::Var> = main.next_slice().to_vec();
        let pis: Vec<AB::Expr> = builder.public_values().iter().map(|&p| p.into()).collect();
        let local_p2: &P2Cols<AB::Var> = local[..P2_COLS].borrow();
        let next_p2: &P2Cols<AB::Var> = next[..P2_COLS].borrow();
        let local_out = &local_p2.ending_full_rounds[HALF_FULL_ROUNDS - 1].post[..DIGEST_LEN];
        let local_sel = &local[BASE_COLS..BASE_COLS + n_sel];
        let next_sel = &next[BASE_COLS..BASE_COLS + n_sel];
        let secret = &local[SECRET..SECRET + DIGEST_LEN];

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
            for j in 0..DIGEST_LEN {
                t.assert_eq(next[SECRET + j], local[SECRET + j]);
            }
        }
        builder.assert_bool(local[BIT]);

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
                for j in 0..DIGEST_LEN {
                    b.assert_eq(local_p2.inputs[j], secret[j]);
                }
            }
            for j in 0..EXT_LEN {
                let x = local_p2.inputs[EXT_OFFSET + j];
                match ext {
                    Ext::Zeros => b.assert_zero(x),
                    Ext::ElectionId => b.assert_eq(x, pis[self.pv_election_id + j].clone()),
                }
            }
            b.assert_eq(local_p2.inputs[TAG_INDEX], AB::Expr::from(domain.tag()));
            if let Some(at) = output {
                for j in 0..DIGEST_LEN {
                    b.assert_eq(local_out[j], pis[at + j].clone());
                }
            }
            if primary == Primary::Previous {
                // Checked from the row before: its output is this row's first input field. On the
                // wrap-around (last row -> row 0) `next_sel[r]` is zero, as r > 0.
                let mut b = builder.when(next_sel[r]);
                for j in 0..DIGEST_LEN {
                    b.assert_eq(next_p2.inputs[j], local_out[j]);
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
        let bit: AB::Expr = next[BIT].into();
        {
            let mut b = builder.when(is_level);
            for j in 0..DIGEST_LEN {
                let node: AB::Expr = local_out[j].into();
                let sib: AB::Expr = next[SIBLING + j].into();
                b.assert_eq(
                    next_p2.inputs[j],
                    node.clone() + bit.clone() * (sib.clone() - node.clone()),
                );
                b.assert_eq(
                    next_p2.inputs[DIGEST_LEN + j],
                    sib.clone() + bit.clone() * (node - sib),
                );
            }
        }

        // The last level's output is the public root.
        let mut b = builder.when(local_sel[self.root_row]);
        for j in 0..DIGEST_LEN {
            b.assert_eq(local_out[j], pis[self.pv_root + j].clone());
        }
    }

    /// Execution trace for the witness. Does not check the witness: a wrong one gives a trace that
    /// violates the constraints. Panics if the path length differs from the program's levels.
    pub fn generate_trace(
        &self,
        secret: &[F; DIGEST_LEN],
        election_id: &[F; EXT_LEN],
        path: &MerklePath,
    ) -> RowMajorMatrix<F> {
        let levels = self.rows.iter().filter(|r| matches!(r, Row::Level)).count();
        assert_eq!(path.siblings.len(), levels, "path length");
        assert_eq!(path.bits.len(), levels, "path bits");
        let n_sel = self.num_selectors();
        let width = self.width();

        let mut inputs: Vec<State> = vec![[F::ZERO; WIDTH]; TRACE_ROWS];
        // Per row: (sibling, bit) of a level row.
        let mut level_cols: Vec<Option<(Digest, bool)>> = vec![None; TRACE_ROWS];
        let mut prev = Digest::ZERO;
        let mut level = 0;
        for (r, row) in self.rows.iter().enumerate() {
            inputs[r] = match *row {
                Row::Tagged {
                    primary,
                    ext,
                    domain,
                    ..
                } => {
                    let p = match primary {
                        Primary::Secret => *secret,
                        Primary::Previous => prev.0,
                    };
                    let e = match ext {
                        Ext::Zeros => [F::ZERO; EXT_LEN],
                        Ext::ElectionId => *election_id,
                    };
                    tagged_input(&p, &e, domain)
                }
                Row::Level => {
                    let (sib, right) = (path.siblings[level], path.bits[level]);
                    level_cols[r] = Some((sib, right));
                    level += 1;
                    if right {
                        compress_input(&sib, &prev)
                    } else {
                        compress_input(&prev, &sib)
                    }
                }
            };
            prev = hash(inputs[r]);
        }

        let p2_trace = generate_trace_rows::<
            F,
            GenericPoseidon2LinearLayersBabyBear,
            WIDTH,
            SBOX_DEGREE,
            SBOX_REGISTERS,
            HALF_FULL_ROUNDS,
            PARTIAL_ROUNDS,
        >(inputs, &round_constants(), 0);
        debug_assert_eq!(p2_trace.width, P2_COLS);

        let mut values = Vec::with_capacity(TRACE_ROWS * width);
        for (r, p2_row) in p2_trace.values.as_chunks::<P2_COLS>().0.iter().enumerate() {
            values.extend_from_slice(p2_row);
            values.extend_from_slice(secret);
            match level_cols[r] {
                Some((sib, right)) => {
                    values.extend_from_slice(&sib.0);
                    values.push(F::from_bool(right));
                }
                None => {
                    values.extend_from_slice(&[F::ZERO; DIGEST_LEN]);
                    values.push(F::ZERO);
                }
            }
            values.extend((0..n_sel).map(|s| F::from_bool(s == r)));
        }
        RowMajorMatrix::new(values, width)
    }
}

/// The digest of every row of an honest trace, in order (tests and debugging).
pub fn row_outputs(trace: &RowMajorMatrix<F>, rows: usize) -> Vec<Digest> {
    use p3_matrix::Matrix;
    (0..rows)
        .map(|r| {
            let row: Vec<F> = trace.row(r).expect("row in range").into_iter().collect();
            let p2: &P2Cols<F> = row[..P2_COLS].borrow();
            Digest(
                p2.ending_full_rounds[HALF_FULL_ROUNDS - 1].post[..DIGEST_LEN]
                    .try_into()
                    .expect("digest length"),
            )
        })
        .collect()
}
