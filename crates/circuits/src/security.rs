// SPDX-License-Identifier: MIT OR Apache-2.0

//! Soundness estimates of the STARK parameter profiles, computed with Plonky3's own calculator
//! (`p3-security`, through `p3-uni-stark`'s `StarkSecurityParams`; both `=0.9.0-rc.2`).
//!
//! Three regimes, as Plonky3 reports them:
//! - **legacy**: the old ethSTARK estimate `queries · log_blowup + grinding` for the low-degree test,
//!   with the other terms as below. Historical comparison only.
//! - **conjectured** (*tahmini*): the random-words conjecture of ePrint 2025/2010; the usual basis for
//!   deployed STARKs, not a proof.
//! - **proven** (*kanıtlanabilir*): round-by-round soundness (ePrint 2024/1553, Johnson-bound MCA of
//!   2026/2056).
//!
//! Each estimate is the minimum over named terms (AIR composition, DEEP-ALI, the low-degree test's
//! query and commit phases, the batch-combination round) and the collision resistance of the
//! commitment hash. The hash term is kept apart: digests are 8 BabyBear elements (~247 bits), so the
//! collision bound is ~123.6 bits by the birthday bound, which is how NIST grades hash collisions
//! (a 256-bit hash collision is category 2). BHT's quantum algorithm would give ~82 bits as a
//! theoretical lower bound; it needs ~2^82 quantum-accessible memory and is not counted
//! (docs/decisions.md).
//!
//! The quantum figures are a **heuristic**: every soundness term halved (QROM analysis of the BCS
//! transform, Chiesa–Manohar–Spooner 2019; Grover halves the grinding as well). They are not proofs.
//!
//! The AIR shapes are read off the circuits themselves with `p3_security::shape::StarkAirParams::from_air`
//! ([`AirShape::of`]); [`stark_params`] then counts the batched openings exactly as
//! `StarkSecurityParams::from_air` does (a test checks both agree for every extension degree). The
//! worst case is reported: the deepest trees, since every Merkle level adds a selector column and its
//! constraints ([`ballot_shape`], [`permit_shape`]). The aggregation proof is a batch-STARK over
//! several tables: [`batch_estimate`] composes the same terms over every table (feature
//! `aggregation`; the shapes come from `aggregate::table_shapes`, example `aggregation_security`).

use p3_air::{Air, AirLayout, BaseAir, SymbolicAirBuilder};
use p3_field::PrimeCharacteristicRing;
use p3_field::coset::TwoAdicMultiplicativeCoset;
use p3_security::fri::{FriRegime, conjectured_error, legacy_conjectured_error};
use p3_security::report::{COLLISION_LABEL, RegimeReport};
use p3_security::shape::StarkAirParams as P3AirShape;
use p3_security::shape::{InstanceShape, StarkAirParams};
use p3_security::stark::{
    conjectured_security_report, legacy_security_report, proven_security_report,
};
use p3_uni_stark::{GrindingSites, OpeningShape, StarkSecurityParams, num_batched_openings};
use zkv_core::field::{DIGEST_LEN, F, P};
use zkv_core::merkle::{MAX_DEPTH, MAX_ELECTION_DEPTH};

use crate::ballot::{BallotAir, MAX_CHOICES};
use crate::permit::PermitAir;
use crate::rows::LOG_TRACE_ROWS;
use crate::stark::Challenge;

/// log2 of the BabyBear modulus (~30.907).
pub fn log2_p() -> f64 {
    f64::from(P).log2()
}

/// Collision resistance of an 8-element Poseidon2 digest by the birthday bound: ~123.6 bits.
pub fn digest_collision_bits() -> f64 {
    DIGEST_LEN as f64 * log2_p() / 2.0
}

/// BHT quantum collision bound for the same digest: ~82.4 bits (theoretical lower bound only).
pub fn digest_bht_bits() -> f64 {
    DIGEST_LEN as f64 * log2_p() / 3.0
}

/// FRI parameters (`p3_fri::FriParameters` without the MMCS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fri {
    pub log_blowup: usize,
    pub log_final_poly_len: usize,
    pub max_log_arity: usize,
    pub num_queries: usize,
    pub batch_pow_bits: usize,
    pub commit_pow_bits: usize,
    pub query_pow_bits: usize,
}

impl Fri {
    pub const fn regime(&self) -> FriRegime {
        FriRegime {
            log_blowup: self.log_blowup,
            num_queries: self.num_queries,
            log_final_poly_len: self.log_final_poly_len,
            max_log_arity: self.max_log_arity,
            commit_pow_bits: self.commit_pow_bits,
            query_pow_bits: self.query_pow_bits,
        }
    }

    pub const fn with_queries(self, num_queries: usize) -> Self {
        Self {
            num_queries,
            ..self
        }
    }
}

/// Parameters of one proof system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProofParams {
    /// Degree of the BabyBear extension the challenges live in (4, 5 or 8).
    pub extension_degree: usize,
    pub fri: Fri,
    /// `Some(n)`: hiding FRI (zero knowledge) with `n` random codewords; `n >= extension_degree`.
    pub hiding_random_codewords: Option<usize>,
}

impl ProofParams {
    /// Bits of the challenge field, rounded down.
    pub fn modulus_bits(&self) -> usize {
        (self.extension_degree as f64 * log2_p()).floor() as usize
    }

    pub fn openings(&self) -> OpeningShape {
        match self.hiding_random_codewords {
            Some(n) => OpeningShape::hiding(n),
            None => OpeningShape::new(),
        }
    }
}

/// A named parameter profile: ballot (and permit) proof, and aggregation proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    pub name: &'static str,
    pub ballot: ProofParams,
    pub aggregation: ProofParams,
}

const BALLOT_FRI: Fri = Fri {
    log_blowup: 3,
    log_final_poly_len: 0,
    max_log_arity: 3,
    num_queries: 38,
    batch_pow_bits: 0,
    commit_pow_bits: 0,
    query_pow_bits: 16,
};

const AGGREGATION_FRI: Fri = Fri {
    log_blowup: 3,
    log_final_poly_len: 0,
    max_log_arity: 1,
    num_queries: 40,
    batch_pow_bits: 0,
    commit_pow_bits: 0,
    query_pow_bits: 16,
};

/// The parameters of `plonky3-test-with-wasm@90ee868` (`stark.rs`, `aggregate.rs`).
pub const MEVCUT: Profile = Profile {
    name: "mevcut",
    ballot: ProofParams {
        extension_degree: 4,
        fri: BALLOT_FRI,
        hiding_random_codewords: Some(4),
    },
    aggregation: ProofParams {
        extension_degree: 4,
        fri: AGGREGATION_FRI,
        hiding_random_codewords: None,
    },
};

/// Smallest change reaching 128 conjectured soundness bits: BabyBear⁵, same FRI.
pub const STANDART_128: Profile = Profile {
    name: "standart-128",
    ballot: ProofParams {
        extension_degree: 5,
        fri: BALLOT_FRI,
        hiding_random_codewords: Some(5),
    },
    aggregation: ProofParams {
        extension_degree: 5,
        fri: AGGREGATION_FRI,
        hiding_random_codewords: None,
    },
};

/// Soundness terms above 200 conjectured bits (> 100 under the quantum heuristic): BabyBear⁸ and
/// more queries, same blowup and grinding.
pub const YUKSEK: Profile = Profile {
    name: "yüksek",
    ballot: ProofParams {
        extension_degree: 8,
        fri: BALLOT_FRI.with_queries(62),
        hiding_random_codewords: Some(8),
    },
    aggregation: ProofParams {
        extension_degree: 8,
        fri: AGGREGATION_FRI.with_queries(62),
        hiding_random_codewords: None,
    },
};

pub const PROFILES: [Profile; 3] = [MEVCUT, STANDART_128, YUKSEK];

/// Conjectured soundness target of `standart-128`.
pub const TARGET_STANDARD: f64 = 128.0;
/// Conjectured soundness target of `yüksek` (> 100 bits after halving).
pub const TARGET_HIGH: f64 = 200.0;

/// What `StarkSecurityParams::from_air` reads off an AIR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AirShape {
    pub main_width: usize,
    /// The AIR reads the next row (the trace is opened at two points).
    pub main_next: bool,
    pub num_constraints: usize,
    pub max_constraint_degree: usize,
    /// `BaseAir::max_constraint_degree` hint, if the AIR gives one.
    pub degree_hint: Option<usize>,
    pub log_trace_rows: usize,
}

impl AirShape {
    /// Read the shape off an AIR with Plonky3's own `from_air` (no lookups, no preprocessed
    /// columns: `AirLayout::from_air` is exact for these AIRs). The constraint count and degree do
    /// not depend on the challenge field, so the 4-degree one is used for the symbolic pass.
    pub fn of<A>(air: &A) -> Self
    where
        A: BaseAir<F> + Air<SymbolicAirBuilder<F, Challenge>>,
    {
        let p3 = P3AirShape::from_air::<F, Challenge, A>(
            air,
            AirLayout::from_air(air),
            trace_domain(),
            2,
            false,
        );
        Self {
            main_width: air.width(),
            main_next: !air.main_next_row_columns().is_empty(),
            num_constraints: p3.num_constraints,
            max_constraint_degree: p3.max_constraint_degree,
            degree_hint: air.max_constraint_degree(),
            log_trace_rows: LOG_TRACE_ROWS,
        }
    }
}

/// The prover's trace domain (before hiding doubles it).
pub fn trace_domain() -> TwoAdicMultiplicativeCoset<F> {
    TwoAdicMultiplicativeCoset::new(F::ONE, LOG_TRACE_ROWS).expect("small domain")
}

/// Ballot AIR of the deepest election tree. The choice count does not change the shape (one
/// constraint, degree 1 in the trace: the vote is a public value).
pub fn ballot_shape() -> AirShape {
    AirShape::of(&BallotAir::new(MAX_ELECTION_DEPTH, MAX_CHOICES).expect("supported shape"))
}

/// Permit AIR of the deepest eligibility tree.
pub fn permit_shape() -> AirShape {
    AirShape::of(&PermitAir::new(MAX_DEPTH).expect("supported depth"))
}

/// Committed quotient chunks, as `p3_security::shape::StarkAirParams::from_air` counts them.
pub fn num_quotient_chunks(air: &AirShape, is_zk: bool) -> usize {
    let degree = air.degree_hint.map_or(air.max_constraint_degree, |h| {
        h.max(air.max_constraint_degree)
    });
    let zk = usize::from(is_zk);
    ((degree + zk).max(2) - 1).next_power_of_two() << zk
}

/// `StarkSecurityParams` as `from_air` would build them for this shape.
pub fn stark_params(p: &ProofParams, air: &AirShape) -> StarkSecurityParams {
    let openings = p.openings();
    let chunks = num_quotient_chunks(air, openings.is_zk());
    let batched = num_batched_openings(
        air.main_width,
        air.main_next,
        0,
        false,
        chunks,
        p.extension_degree,
        openings,
    );
    StarkSecurityParams::new(
        p.fri.regime(),
        p.modulus_bits(),
        digest_collision_bits().floor() as usize,
        air.num_constraints,
        air.max_constraint_degree,
        2,
        batched,
        chunks,
    )
    .with_grinding(GrindingSites {
        batch_combination: p.fri.batch_pow_bits,
        ..GrindingSites::NONE
    })
}

/// One regime's result.
#[derive(Clone, Debug, PartialEq)]
pub struct RegimeEstimate {
    /// Minimum over every term except the commitment hash.
    pub soundness: f64,
    /// Label of the binding soundness term.
    pub binding: &'static str,
    /// Every term, collision cap included.
    pub terms: Vec<(&'static str, f64)>,
}

impl RegimeEstimate {
    fn from_report(r: &RegimeReport) -> Self {
        let mut e = Self {
            soundness: f64::INFINITY,
            binding: "",
            terms: r.terms().iter().map(|t| (t.label, t.bits.bits())).collect(),
        };
        e.rebind();
        e
    }

    /// Recompute the binding term and soundness from `terms`.
    fn rebind(&mut self) {
        (self.binding, self.soundness) = self
            .terms
            .iter()
            .filter(|(l, _)| *l != COLLISION_LABEL)
            .fold(
                ("", f64::INFINITY),
                |acc, &(l, b)| {
                    if b < acc.1 { (l, b) } else { acc }
                },
            );
    }

    /// Overall level: soundness capped by the hash collision bound.
    pub fn total(&self) -> f64 {
        self.soundness.min(digest_collision_bits())
    }

    /// Quantum heuristic: soundness halved (the hash term is graded separately).
    pub fn quantum_soundness(&self) -> f64 {
        self.soundness / 2.0
    }
}

/// Full estimate for a proof with a known AIR shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Estimate {
    pub legacy: RegimeEstimate,
    pub conjectured: RegimeEstimate,
    /// The better of the unique- and list-decoding regimes.
    pub proven: RegimeEstimate,
}

pub fn estimate(p: &ProofParams, air: &AirShape) -> Estimate {
    let s = stark_params(p, air);
    let fri = p.fri.regime();
    let air_params = StarkAirParams {
        num_constraints: s.num_constraints,
        max_constraint_degree: s.air_max_constraint_degree,
        num_quotient_chunks: s.num_quotient_chunks,
        max_combo: s.max_combo,
    };
    // Hiding FRI doubles the committed trace domain.
    let degree_bits = air.log_trace_rows + usize::from(p.openings().is_zk());
    let shape = InstanceShape {
        log_trace_length: degree_bits,
        modulus_bits: s.num_modulus_bits,
        collision_resistance: s.collision_resistance,
        num_batched_functions: s.num_batched_functions,
    };
    let legacy = legacy_security_report(&fri, &air_params, &shape, &[], &s.grinding)
        .expect("FRI has a legacy regime");
    let conjectured = conjectured_security_report(&fri, &air_params, &shape, &[], &s.grinding);
    let proven = proven_security_report(&fri, &air_params, &shape, &[], &s.grinding);
    let proven = match &proven.ldr {
        Some(l) if l.security_bits() > proven.udr.security_bits() => RegimeEstimate::from_report(l),
        _ => RegimeEstimate::from_report(&proven.udr),
    };
    Estimate {
        legacy: RegimeEstimate::from_report(&legacy),
        conjectured: RegimeEstimate::from_report(&conjectured),
        proven,
    }
}

/// Query phase of the low-degree test alone: (legacy, conjectured). An upper bound on what the
/// whole proof can reach; used for the aggregation proof until its table shapes are measured.
pub fn query_phase(p: &ProofParams) -> (f64, f64) {
    let fri = p.fri.regime();
    let shape = InstanceShape {
        log_trace_length: 0,
        modulus_bits: p.modulus_bits(),
        collision_resistance: usize::MAX,
        num_batched_functions: 1,
    };
    (
        legacy_conjectured_error(&fri).bits(),
        conjectured_error(&fri, &shape).bits(),
    )
}

/// Smallest query count whose conjectured ballot soundness reaches `target`, other parameters fixed.
pub fn min_ballot_queries(p: &ProofParams, air: &AirShape, target: f64) -> Option<usize> {
    (1..=200).find(|&q| {
        let mut p = *p;
        p.fri.num_queries = q;
        estimate(&p, air).conjectured.soundness >= target
    })
}

/// One table of a batch-STARK proof (the aggregation proof), as its verifier fixes it: read off
/// the table AIRs the verifier rebuilds (`aggregate::table_shapes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableShape {
    pub log_rows: usize,
    pub main_width: usize,
    pub main_next: bool,
    pub preprocessed_width: usize,
    pub preprocessed_next: bool,
    /// AIR and LogUp constraints together.
    pub num_constraints: usize,
    pub max_constraint_degree: usize,
    pub num_quotient_chunks: usize,
    pub num_lookups: usize,
    /// LogUp messages (one denominator each) per row, over all the table's lookups.
    pub lookup_messages: usize,
    pub max_message_width: usize,
}

/// Soundness of a batch-STARK proof: all tables share one opening batch and one low-degree test.
///
/// Plonky3 0.9.0-rc.2 has no calculator for `p3-batch-stark`, so this composes its single-instance
/// terms with a union bound over the tables, conservatively:
/// - **AIR composition:** every table's constraints (`Σ num_constraints`), as one challenge combines
///   them; worst degree and chunk count.
/// - **DEEP-ALI:** the bound of the tallest table, lowered by `log2(Σ_t ε_t / ε_max)`: each table's
///   out-of-domain error added up (list size cancels in the ratio).
/// - **Batched openings and low-degree test:** the tallest table's domain, the openings of every
///   table (`p3_batch_stark::num_batched_openings`, which counts the LogUp columns too).
/// - **LogUp** (ePrint 2022/1530, `p3_security::logup`): `N·(W+2)/|EF|` with `N` every message of
///   every table over its rows and `W` the widest message (one union over all buses).
#[cfg(feature = "aggregation")]
pub fn batch_estimate(p: &ProofParams, tables: &[TableShape]) -> Estimate {
    use p3_security::deep::deep_ali_error;
    use p3_security::error::ErrorBits;
    use p3_security::logup::{LOGUP_LABEL, LogUpAir, fingerprint_error};
    use p3_security::report::{DEEP_LABEL, SecurityTerm};

    assert!(!tables.is_empty(), "a batch proof has tables");
    let openings = p.openings();
    let zk = usize::from(openings.is_zk());
    let batched = tables
        .iter()
        .map(|t| {
            p3_batch_stark::num_batched_openings(
                t.main_width,
                t.main_next,
                t.preprocessed_width,
                t.preprocessed_next,
                t.num_quotient_chunks,
                t.num_lookups,
                p.extension_degree,
                openings,
            )
        })
        .sum();
    let air_params = StarkAirParams {
        num_constraints: tables.iter().map(|t| t.num_constraints).sum(),
        max_constraint_degree: tables
            .iter()
            .map(|t| t.max_constraint_degree)
            .max()
            .unwrap_or(1),
        num_quotient_chunks: tables
            .iter()
            .map(|t| t.num_quotient_chunks)
            .max()
            .unwrap_or(1),
        max_combo: 2,
    };
    let shape_of = |log_rows: usize| InstanceShape {
        log_trace_length: log_rows + zk,
        modulus_bits: p.modulus_bits(),
        collision_resistance: digest_collision_bits().floor() as usize,
        num_batched_functions: batched,
    };
    let tallest = tables.iter().map(|t| t.log_rows).max().unwrap_or(0);
    let shape = shape_of(tallest);

    // DEEP-ALI over every table, relative to the tallest one alone.
    let deep = |log_rows| deep_ali_error(&air_params, &shape_of(log_rows), 1.0);
    let union = ErrorBits::sum(&tables.iter().map(|t| deep(t.log_rows)).collect::<Vec<_>>());
    let deep_loss = (deep(tallest).bits() - union.bits()).max(0.0);

    // LogUp over every message of every table.
    let messages: f64 = tables
        .iter()
        .map(|t| t.lookup_messages as f64 * (1u64 << (t.log_rows + zk)) as f64)
        .sum();
    let width = tables
        .iter()
        .map(|t| t.max_message_width)
        .max()
        .unwrap_or(1);
    let extras: Vec<SecurityTerm> = (messages >= 1.0)
        .then(|| {
            let bits = fingerprint_error(
                &LogUpAir {
                    num_interactions: messages.ceil() as usize,
                    max_message_width: width,
                },
                &InstanceShape {
                    log_trace_length: 0,
                    ..shape
                },
            );
            SecurityTerm::new(LOGUP_LABEL, bits)
        })
        .into_iter()
        .collect();

    let grinding = GrindingSites {
        batch_combination: p.fri.batch_pow_bits,
        ..GrindingSites::NONE
    };
    let fri = p.fri.regime();
    let adjust = |r: &RegimeReport| {
        let mut e = RegimeEstimate::from_report(r);
        for t in &mut e.terms {
            if t.0 == DEEP_LABEL {
                t.1 -= deep_loss;
            }
        }
        e.rebind();
        e
    };
    let legacy = legacy_security_report(&fri, &air_params, &shape, &extras, &grinding)
        .expect("FRI has a legacy regime");
    let conjectured = conjectured_security_report(&fri, &air_params, &shape, &extras, &grinding);
    let proven = proven_security_report(&fri, &air_params, &shape, &extras, &grinding);
    let proven = match &proven.ldr {
        Some(l) if l.security_bits() > proven.udr.security_bits() => adjust(l),
        _ => adjust(&proven.udr),
    };
    Estimate {
        legacy: adjust(&legacy),
        conjectured: adjust(&conjectured),
        proven,
    }
}

/// Smallest query count whose conjectured query phase reaches `target`.
pub fn min_query_phase_queries(p: &ProofParams, target: f64) -> Option<usize> {
    (1..=200).find(|&q| {
        let mut p = *p;
        p.fri.num_queries = q;
        query_phase(&p).1 >= target
    })
}

#[cfg(test)]
mod tests {
    use p3_uni_stark::{ConjecturedSecurity, LegacySecurity, ProvenSecurity};

    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.05
    }

    fn term(r: &RegimeEstimate, label: &str) -> f64 {
        r.terms
            .iter()
            .find(|(l, _)| *l == label)
            .map(|t| t.1)
            .unwrap()
    }

    #[test]
    fn hash_terms() {
        assert!(close(log2_p(), 30.907));
        assert!(close(digest_collision_bits(), 123.63));
        assert!(close(digest_bht_bits(), 82.42));
        assert_eq!(MEVCUT.ballot.modulus_bits(), 123);
        assert_eq!(STANDART_128.ballot.modulus_bits(), 154);
        assert_eq!(YUKSEK.ballot.modulus_bits(), 247);
    }

    /// `StarkSecurityParams::from_air` with the challenge field of degree `D`.
    fn from_air_d<const D: usize, A>(p: &ProofParams, air: &A) -> StarkSecurityParams
    where
        F: p3_field::extension::BinomiallyExtendable<D>,
        A: BaseAir<F>
            + Air<SymbolicAirBuilder<F, p3_field::extension::BinomialExtensionField<F, D>>>,
    {
        assert_eq!(p.extension_degree, D);
        StarkSecurityParams::from_air::<F, p3_field::extension::BinomialExtensionField<F, D>, A>(
            p.fri.regime(),
            air,
            AirLayout::from_air(air),
            trace_domain(),
            p.modulus_bits(),
            digest_collision_bits().floor() as usize,
            2,
            p.openings(),
            GrindingSites {
                batch_combination: p.fri.batch_pow_bits,
                ..GrindingSites::NONE
            },
        )
    }

    fn assert_same(a: &StarkSecurityParams, b: &StarkSecurityParams) {
        assert_eq!(a.num_constraints, b.num_constraints);
        assert_eq!(a.air_max_constraint_degree, b.air_max_constraint_degree);
        assert_eq!(a.num_batched_functions, b.num_batched_functions);
        assert_eq!(a.num_quotient_chunks, b.num_quotient_chunks);
        assert_eq!(a.max_combo, b.max_combo);
        assert_eq!(a.num_modulus_bits, b.num_modulus_bits);
    }

    /// `stark_params` on the shape read by `AirShape::of` is what Plonky3's `from_air` gives on the
    /// AIR itself, for every profile's extension degree, for both voter proofs.
    #[test]
    fn shape_matches_from_air() {
        let ballot = BallotAir::new(MAX_ELECTION_DEPTH, MAX_CHOICES).unwrap();
        let permit = PermitAir::new(MAX_DEPTH).unwrap();
        for (p, batched) in [
            (MEVCUT.ballot, 734),
            (STANDART_128.ballot, 754),
            (YUKSEK.ballot, 814),
        ] {
            let ours = stark_params(&p, &ballot_shape());
            let theirs = match p.extension_degree {
                4 => from_air_d::<4, _>(&p, &ballot),
                5 => from_air_d::<5, _>(&p, &ballot),
                8 => from_air_d::<8, _>(&p, &ballot),
                d => unreachable!("degree {d}"),
            };
            assert_same(&ours, &theirs);
            assert_eq!(ours.num_quotient_chunks, 8);
            assert_eq!(
                ours.num_batched_functions, batched,
                "D = {}",
                p.extension_degree
            );
            let ours = stark_params(&p, &permit_shape());
            let theirs = match p.extension_degree {
                4 => from_air_d::<4, _>(&p, &permit),
                5 => from_air_d::<5, _>(&p, &permit),
                8 => from_air_d::<8, _>(&p, &permit),
                d => unreachable!("degree {d}"),
            };
            assert_same(&ours, &theirs);
        }
        assert_eq!(num_quotient_chunks(&ballot_shape(), false), 2);
    }

    /// The shapes, and that the deepest tree is the worst case.
    #[test]
    fn air_shapes() {
        let b = ballot_shape();
        // Same as the source `VoterAir` at depth 10.
        assert_eq!((b.main_width, b.num_constraints), (327, 380));
        assert_eq!((b.max_constraint_degree, b.degree_hint), (3, Some(3)));
        assert!(b.main_next);
        let p = permit_shape();
        assert_eq!((p.main_width, p.num_constraints), (334, 409));
        // The choice count does not change the ballot shape.
        assert_eq!(
            AirShape::of(&BallotAir::new(MAX_ELECTION_DEPTH, 2).unwrap()),
            b
        );
        // Shallower trees have fewer columns and constraints.
        let shallow = AirShape::of(&BallotAir::new(1, 2).unwrap());
        assert!(shallow.main_width < b.main_width && shallow.num_constraints < b.num_constraints);
        for profile in PROFILES {
            let deep = estimate(&profile.ballot, &b).conjectured.soundness;
            assert!(estimate(&profile.ballot, &shallow).conjectured.soundness >= deep);
            // The permit proof is as strong as the ballot proof to 0.1 bits.
            assert!((estimate(&profile.ballot, &p).conjectured.soundness - deep).abs() < 0.1);
        }
    }

    // The current parameters: the source comment says "~130 conjectured bits", which is the legacy
    // query-phase estimate alone. With every term, conjectured soundness is ~101.5 bits, bound by
    // the batch-combination round over the 4-degree extension; proven is ~72.9.
    #[test]
    fn current_ballot_parameters() {
        let e = estimate(&MEVCUT.ballot, &ballot_shape());
        assert!(close(term(&e.legacy, "ldt-query-phase"), 130.0));
        assert!(close(term(&e.conjectured, "ldt-query-phase"), 128.1));
        assert!(close(term(&e.conjectured, "ldt-commit-phase"), 108.2));
        assert!(close(term(&e.conjectured, "air-composition"), 114.4));
        assert!(close(term(&e.conjectured, "deep-ali"), 110.8));
        assert!(close(e.conjectured.soundness, 101.5));
        assert_eq!(e.conjectured.binding, "batch-combination");
        assert!(close(e.legacy.soundness, 101.5));
        assert!(close(e.proven.soundness, 72.9));
        assert_eq!(e.proven.binding, "low-degree-test");

        // Plonky3's own entry points agree (they floor and include the collision cap).
        let s = stark_params(&MEVCUT.ballot, &ballot_shape());
        assert_eq!(
            ConjecturedSecurity::compute_from_params(&s, 9).security_bits,
            101
        );
        assert_eq!(
            LegacySecurity::compute_from_params(&s, 9).security_bits,
            101
        );
        assert_eq!(
            ProvenSecurity::compute_from_proof(9, &s).security_bits(),
            72
        );
    }

    #[test]
    fn standard_profile_reaches_128_with_the_fewest_queries() {
        let p = STANDART_128.ballot;
        let e = estimate(&p, &ballot_shape());
        assert!(
            e.conjectured.soundness >= TARGET_STANDARD,
            "{}",
            e.conjectured.soundness
        );
        assert!(close(e.conjectured.soundness, 128.4));
        assert_eq!(e.conjectured.binding, "ldt-query-phase");
        assert_eq!(
            min_ballot_queries(&p, &ballot_shape(), TARGET_STANDARD),
            Some(p.fri.num_queries)
        );
        // The 4-degree extension cannot reach 128 with any query count: the batch term stays ~101.5.
        assert_eq!(
            min_ballot_queries(&MEVCUT.ballot, &ballot_shape(), TARGET_STANDARD),
            None
        );
        // Overall level is capped by the commitment hash (~123.6, graded by the NIST view).
        assert!(close(e.conjectured.total(), digest_collision_bits()));
        assert!(e.proven.soundness < TARGET_STANDARD);
    }

    #[test]
    fn high_profile_exceeds_200_with_the_fewest_queries() {
        let p = YUKSEK.ballot;
        let e = estimate(&p, &ballot_shape());
        assert!(
            e.conjectured.soundness >= TARGET_HIGH,
            "{}",
            e.conjectured.soundness
        );
        assert!(e.conjectured.quantum_soundness() > 100.0);
        assert_eq!(
            min_ballot_queries(&p, &ballot_shape(), TARGET_HIGH),
            Some(p.fri.num_queries)
        );
        assert!(close(e.conjectured.soundness, 200.4));
        assert!(close(e.proven.soundness, 108.8));
    }

    #[test]
    fn aggregation_query_phase() {
        let (legacy, conj) = query_phase(&MEVCUT.aggregation);
        assert!(close(legacy, 136.0));
        assert!(close(conj, 134.0));
        assert!(query_phase(&STANDART_128.aggregation).1 >= TARGET_STANDARD);
        let p = YUKSEK.aggregation;
        assert!(query_phase(&p).1 >= TARGET_HIGH);
        assert_eq!(
            min_query_phase_queries(&p, TARGET_HIGH),
            Some(p.fri.num_queries)
        );
    }

    #[test]
    fn hiding_needs_at_least_extension_degree_random_codewords() {
        for p in PROFILES {
            assert!(p.ballot.hiding_random_codewords.unwrap() >= p.ballot.extension_degree);
            assert!(p.aggregation.hiding_random_codewords.is_none());
            // Source trace: height >= 2 · (queries + 4 · opening points) for the hiding PCS.
            assert!(2 * (p.ballot.fri.num_queries + 4 * 2) <= 1 << ballot_shape().log_trace_rows);
        }
    }

    /// One table without lookups: the batch composition is exactly the single-instance estimate.
    /// Two equal tables: the openings double and the DEEP term loses one bit.
    #[cfg(feature = "aggregation")]
    #[test]
    fn batch_of_one_table_is_the_single_estimate() {
        for p in PROFILES {
            for air in [ballot_shape(), permit_shape()] {
                let t = TableShape {
                    log_rows: air.log_trace_rows,
                    main_width: air.main_width,
                    main_next: air.main_next,
                    preprocessed_width: 0,
                    preprocessed_next: false,
                    num_constraints: air.num_constraints,
                    max_constraint_degree: air.max_constraint_degree,
                    num_quotient_chunks: num_quotient_chunks(&air, p.ballot.openings().is_zk()),
                    num_lookups: 0,
                    lookup_messages: 0,
                    max_message_width: 0,
                };
                let (single, batch) = (estimate(&p.ballot, &air), batch_estimate(&p.ballot, &[t]));
                assert_eq!(single, batch, "{}", p.name);

                let two = batch_estimate(&p.ballot, &[t, t]);
                let deep = |e: &Estimate| term(&e.conjectured, "deep-ali");
                assert!(close(deep(&single) - deep(&two), 1.0));
                assert!(two.conjectured.soundness <= single.conjectured.soundness);
            }
        }
    }

    /// The LogUp term follows `N·(W+2)/|EF|` over every table's rows.
    #[cfg(feature = "aggregation")]
    #[test]
    fn batch_logup_term() {
        let t = TableShape {
            log_rows: 16,
            main_width: 10,
            main_next: true,
            preprocessed_width: 0,
            preprocessed_next: false,
            num_constraints: 10,
            max_constraint_degree: 3,
            num_quotient_chunks: 2,
            num_lookups: 2,
            lookup_messages: 4,
            max_message_width: 6,
        };
        let e = batch_estimate(&MEVCUT.aggregation, &[t, t]);
        // N = 2 tables · 4 messages · 2^16 rows = 2^19; W + 2 = 8.
        assert!(close(
            term(&e.conjectured, "logup-fingerprint"),
            123.0 - 19.0 - 3.0
        ));
    }
}
