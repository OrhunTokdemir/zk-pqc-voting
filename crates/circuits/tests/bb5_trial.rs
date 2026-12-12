// SPDX-License-Identifier: MIT OR Apache-2.0

//! Time-boxed trial (docs/decisions.md, "Varsayılan profil"): can `Plonky3-recursion@3a69ba6`
//! verify **BabyBear⁵ hiding** ballot proofs in-circuit using only library components
//! (`FriRecursionBackendD5`, the hiding MMCS targets, the BabyBear D1 Poseidon2 table)?
//!
//! The only code written here is configuration glue of the kind `crate::aggregate` already has for
//! BabyBear⁴, plus a lane-lifting adapter for the native permutation (as upstream does for
//! KoalaBear⁵). No constraints are added. Ignored by default: `make test-heavy`.
//!
//! **Result (2026-12-12):** the in-circuit verifier accepts an honest BabyBear⁵ hiding proof at
//! witness level and rejects a wrong public input and another voter's proof, but the outer proof
//! cannot be prepared: the hiding path leaves a private input outside every ALU op (the batch
//! prover refuses it), and even a non-hiding BabyBear⁵ proof fails because no audited Statement
//! table is built for D5. Both need library changes, so the trial stopped and the `mevcut`
//! (BabyBear⁴) profile stays (docs/decisions.md). The canary test below asserts these two failures:
//! when it fails after a Plonky3-recursion upgrade, standart-128 aggregation is worth retrying.

mod common;

use common::Election;
use p3_baby_bear::{BabyBear, Poseidon2BabyBear};
use p3_challenger::DuplexChallenger;
use p3_circuit::ops::{generate_poseidon2_trace, generate_recompose_trace};
use p3_circuit::{CircuitBuilder, StatementExport};
use p3_circuit::{CircuitRunner, NonPrimitiveOpId};
use p3_circuit_prover::{
    AirVariant, BatchStarkProver, ConstraintProfile, StatementAirBuilder, StatementPreprocessor,
    StatementProver, TablePacking,
};
use p3_commit::ExtensionMmcs;
use p3_dft::Radix2DitParallel;
use p3_field::extension::BinomialExtensionField;
use p3_field::{BasedVectorSpace, Field, PrimeCharacteristicRing};
use p3_fri::{FriParameters, HidingFriPcs, TwoAdicFriPcs};
use p3_lookup::logup::LogUpGadget;
use p3_merkle_tree::{MerkleTreeHidingMmcs, MerkleTreeMmcs};
use p3_recursion::pcs::fri::{
    FriProofTargets, HidingFriProofTargets, InputProofTargets, MerkleCapTargets,
    RecExtensionValMmcs, RecValHidingMmcs, RecValMmcs, Witness as FriWitness,
};
use p3_recursion::pcs::{
    restore_fri_query_paths, restore_hiding_fri_query_paths, set_fri_mmcs_private_data,
};
use p3_recursion::{
    FriRecursionBackend, FriRecursionConfig, FriVerifierParams, NativeFriParams, OpeningTranscript,
    PcsRecursionBackend, Poseidon2Config, RecursionInput, RecursiveAir, StarkVerifierInputsBuilder,
    VerificationError, merge_hiding_random_openings, observe_opened_values,
    verify_p3_uni_proof_circuit,
};
use p3_symmetric::{PaddingFreeSponge, Permutation, TruncatedPermutation};
use p3_uni_stark::{StarkConfig, StarkGenericConfig, Val, prove, verify};
use rand::SeedableRng;
use rand::rngs::StdRng;
use zk_pqc_voting_circuits::ballot::{BallotAir, BallotPublic, BallotWitness, pv};
use zkv_core::election::Vote;
use zkv_core::poseidon2::perm;

type F = BabyBear;
const D: usize = 5;
type C5 = BinomialExtensionField<F, D>;
type Perm = Poseidon2BabyBear<16>;
type Hash = PaddingFreeSponge<Perm, 16, 8, 8>;
type Compress = TruncatedPermutation<Perm, 2, 8, 16>;
type ValMmcs = MerkleTreeHidingMmcs<
    <F as Field>::Packing,
    <F as Field>::Packing,
    Hash,
    Compress,
    StdRng,
    2,
    8,
    4,
>;
type PlainMmcs = MerkleTreeMmcs<<F as Field>::Packing, <F as Field>::Packing, Hash, Compress, 2, 8>;
type ChallengeMmcs = ExtensionMmcs<F, C5, ValMmcs>;
type Challenger = DuplexChallenger<F, Perm, 16, 8>;
type Pcs = HidingFriPcs<F, Radix2DitParallel<F>, ValMmcs, ChallengeMmcs, StdRng>;

/// The base-field challenger/Merkle permutation the D5 backend requires.
const POSEIDON2: Poseidon2Config = Poseidon2Config::BABY_BEAR_D1_W16;
/// standart-128: 5 random codewords (at least the extension degree), same FRI as the ballot proof.
const RANDOM_CODEWORDS: usize = 5;

fn fri_params<M>(mmcs: M) -> FriParameters<M> {
    FriParameters {
        log_blowup: 3,
        log_final_poly_len: 0,
        max_log_arity: 3,
        num_queries: 38,
        batch_proof_of_work_bits: 0,
        commit_proof_of_work_bits: 0,
        query_proof_of_work_bits: 16,
        mmcs,
    }
}

fn hiding_mmcs(rng: StdRng) -> ValMmcs {
    ValMmcs::new(
        Hash::new(perm().clone()),
        Compress::new(perm().clone()),
        0,
        rng,
    )
}

fn plain_mmcs() -> PlainMmcs {
    PlainMmcs::new(Hash::new(perm().clone()), Compress::new(perm().clone()), 0)
}

#[derive(Clone)]
struct Leaf5 {
    inner: StarkConfig<Pcs, C5, Challenger>,
    native: NativeFriParams,
    verifier: FriVerifierParams,
}

impl Leaf5 {
    fn new(seed: u64) -> Self {
        let params = fri_params(ChallengeMmcs::new(hiding_mmcs(StdRng::seed_from_u64(
            seed + 1,
        ))));
        let native = NativeFriParams::try_from_native::<F, _>(&params).unwrap();
        let verifier = FriVerifierParams::with_mmcs(
            params.log_blowup,
            params.log_final_poly_len,
            params.max_log_arity,
            params.commit_proof_of_work_bits,
            params.query_proof_of_work_bits,
            params.num_queries,
            POSEIDON2,
        );
        let pcs = Pcs::new(
            Radix2DitParallel::default(),
            hiding_mmcs(StdRng::seed_from_u64(seed)),
            params,
            RANDOM_CODEWORDS,
            StdRng::seed_from_u64(seed + 2),
        );
        Self {
            inner: StarkConfig::new(pcs, Challenger::new(perm().clone())),
            native,
            verifier,
        }
    }
}

impl StarkGenericConfig for Leaf5 {
    type Pcs = Pcs;
    type Challenge = C5;
    type Challenger = Challenger;

    fn pcs(&self) -> &Pcs {
        self.inner.pcs()
    }

    fn initialise_challenger(&self) -> Challenger {
        self.inner.initialise_challenger()
    }
}

/// Base-field lanes carried in the constant coefficient (upstream `LiftPermToQuintic`, binomial).
#[derive(Clone)]
struct Lift;

impl Permutation<[C5; 16]> for Lift {
    fn permute(&self, input: [C5; 16]) -> [C5; 16] {
        let base: [F; 16] = core::array::from_fn(|i| input[i].as_basis_coefficients_slice()[0]);
        perm().permute(base).map(C5::from)
    }

    fn permute_mut(&self, input: &mut [C5; 16]) {
        *input = self.permute(*input);
    }
}

type RecMmcs = RecValHidingMmcs<F, 8, 4, Hash, Compress, StdRng>;
type InputProof = InputProofTargets<F, C5, RecMmcs>;
type OpeningProof =
    HidingFriProofTargets<F, C5, RecExtensionValMmcs<F, C5, 8, RecMmcs>, InputProof, FriWitness<F>>;

impl FriRecursionConfig for Leaf5 {
    type Commitment = MerkleCapTargets<F, 8>;
    type InputProof = InputProof;
    type OpeningProof = OpeningProof;
    type RawOpeningProof = <Pcs as p3_commit::Pcs<C5, Challenger>>::Proof;

    const DIGEST_ELEMS: usize = 8;

    fn native_fri_validation_params(&self) -> Option<NativeFriParams> {
        Some(self.native)
    }

    fn with_fri_opening_proof<'a, A, T>(
        prev: &RecursionInput<'a, Self, A>,
        f: impl FnOnce(&Self::RawOpeningProof) -> T,
    ) -> T
    where
        A: RecursiveAir<Val<Self>, Self::Challenge, LogUpGadget>,
    {
        match prev {
            RecursionInput::UniStark { proof, .. } => f(&proof.opening_proof),
            RecursionInput::BatchStark { proof, .. } => f(&proof.proof.opening_proof),
        }
    }

    fn prepare_circuit_for_verification(
        &self,
        circuit: &mut CircuitBuilder<C5>,
    ) -> Result<(), VerificationError> {
        circuit.enable_poseidon2_perm_base::<p3_poseidon2_circuit_air::BabyBearD1Width16, _>(
            generate_poseidon2_trace::<C5, p3_poseidon2_circuit_air::BabyBearD1Width16>,
            Lift,
        );
        circuit.enable_recompose::<F>(generate_recompose_trace::<F, C5>);
        circuit.set_recompose_coeff_ctl_for_decompose_links(true);
        Ok(())
    }

    fn pcs_verifier_params(&self) -> &FriVerifierParams {
        &self.verifier
    }

    fn set_fri_private_data(
        _config: &Self,
        runner: &mut CircuitRunner<'_, C5>,
        op_ids: &[NonPrimitiveOpId],
        opening_proof: &Self::RawOpeningProof,
        transcript: OpeningTranscript<Self>,
    ) -> Result<(), &'static str> {
        let input_mmcs = hiding_mmcs(StdRng::seed_from_u64(0));
        let fri = fri_params(ChallengeMmcs::new(hiding_mmcs(StdRng::seed_from_u64(0))));
        let OpeningTranscript {
            mut challenger,
            mut commitments_with_opening_points,
        } = transcript;
        merge_hiding_random_openings::<Self>(
            &mut commitments_with_opening_points,
            &opening_proof.0,
        )
        .map_err(|_| "Failed to merge hiding FRI random openings")?;
        observe_opened_values::<Self>(
            &mut challenger,
            &commitments_with_opening_points,
            fri.batch_proof_of_work_bits,
        );
        let claims: Vec<_> = commitments_with_opening_points
            .into_iter()
            .map(Into::into)
            .collect();
        let paths = restore_hiding_fri_query_paths(
            &fri,
            &input_mmcs,
            &plain_mmcs(),
            &plain_mmcs(),
            &opening_proof.1,
            &mut challenger,
            &claims,
        )
        .map_err(|_| "Failed to restore salted FRI query paths")?;
        set_fri_mmcs_private_data::<F, C5, 8>(runner, op_ids, &paths, POSEIDON2)
    }
}

type Proof5 = p3_uni_stark::Proof<Leaf5>;

/// A BabyBear⁵ hiding ballot proof (depth 2, 3 choices) and its public values.
fn ballot5(e: &Election, i: usize, vote: u32) -> (Proof5, Vec<F>) {
    let s = &e.voters[i];
    let air = BallotAir::new(e.depth, 3).unwrap();
    let public = BallotPublic {
        voting_root: e.voting.root(),
        election_id: e.id,
        nullifier: s.nullifier(&e.id),
        vote: Vote(vote),
    };
    let trace = air
        .generate_trace(
            &BallotWitness {
                secret: &s.field(),
                path: &e.voting_path(s),
            },
            &e.id,
        )
        .unwrap();
    let pis = public.to_fields();
    let proof = prove(&Leaf5::new(1000 + i as u64), &air, trace, &pis).unwrap();
    verify(&Leaf5::new(0), &air, &proof, &pis).expect("native BabyBear⁵ verification");
    (proof, pis)
}

macro_rules! verifier_circuit {
    ($name:ident, $leaf:ty, $make:expr, $input:ty, $opening:ty) => {
/// Build the one-proof verifier circuit (exporting the ballot's public values as its statement)
/// and run it on `(proof, pis)`; with `outer`, also prove the run with the BabyBear⁵ aggregation
/// config and verify that proof against the statement.
fn $name(
    template: &p3_uni_stark::Proof<$leaf>,
    proof: &p3_uni_stark::Proof<$leaf>,
    pis: &[F],
    outer: bool,
) -> Result<(), String> {
    let cfg = $make;
    let air = BallotAir::new(2, 3).unwrap();
    let backend = FriRecursionBackend::<16, 8, _>::new_d5(POSEIDON2);
    let mut b = CircuitBuilder::<C5>::new();
    PcsRecursionBackend::<$leaf, BallotAir, D>::prepare_circuit(&backend, &cfg, &mut b)
        .map_err(|e| format!("prepare: {e:?}"))?;
    let inputs = StarkVerifierInputsBuilder::<$leaf, MerkleCapTargets<F, 8>, $opening>::try_allocate(
        &mut b, template, None, pv::LEN,
    )
    .map_err(|e| format!("allocate: {e:?}"))?;
    let op_ids = verify_p3_uni_proof_circuit::<
        BallotAir,
        $leaf,
        MerkleCapTargets<F, 8>,
        $input,
        $opening,
        _,
        16,
        8,
    >(
        &cfg,
        &air,
        &mut b,
        &inputs.proof_targets,
        &inputs.air_public_targets,
        &inputs.preprocessed_commit,
        cfg.pcs_verifier_params(),
        POSEIDON2,
    )
    .map_err(|e| format!("verifier circuit: {e:?}"))?;
    let mut exports = Vec::with_capacity(pv::LEN);
    for &t in &inputs.air_public_targets {
        let coeffs = b
            .decompose_ext_to_base_coeffs_with_coeff_lookups::<BabyBear>(t)
            .map_err(|e| format!("decompose: {e:?}"))?;
        for &c in &coeffs[1..] {
            b.assert_zero(c);
        }
        exports.push(StatementExport::Base(coeffs[0]));
    }
    let schema = b
        .set_statement_exports::<BabyBear>(&exports)
        .map_err(|e| format!("exports: {e:?}"))?;
    let circuit = b.build().map_err(|e| format!("build: {e:?}"))?;
    let public = inputs
        .try_pack_public_values(pis, proof, &None)
        .map_err(|e| format!("pack public: {e:?}"))?;
    let private = inputs
        .try_pack_private_values(proof)
        .map_err(|e| format!("pack private: {e:?}"))?;
    let mut runner = circuit.runner();
    runner
        .set_public_inputs(&public)
        .map_err(|e| format!("public: {e:?}"))?;
    runner
        .set_private_inputs(&private)
        .map_err(|e| format!("private: {e:?}"))?;
    let input = RecursionInput::UniStark {
        proof,
        air: &air,
        public_inputs: pis.to_vec(),
        preprocessed_commit: None,
    };
    PcsRecursionBackend::<$leaf, BallotAir, D>::set_private_data(
        &backend,
        &cfg,
        &mut runner,
        &op_ids,
        &input,
    )
    .map_err(|e| format!("private data: {e}"))?;
    let traces = runner.run().map_err(|e| format!("run: {e:?}"))?;
    if !outer {
        return Ok(());
    }
    let t = std::time::Instant::now();
    let mut prover = BatchStarkProver::new(Agg5::new())
        .with_table_packing(TablePacking::new(1, 4))
        .with_alu_variant(AirVariant::Baseline);
    for p in PcsRecursionBackend::<Agg5, BallotAir, D>::non_primitive_provers(&backend, D) {
        prover.register_table_prover(p);
    }
    prover.register_table_prover(Box::new(StatementProver::<D>::new(schema.clone())));
    let mut preprocessors =
        PcsRecursionBackend::<Agg5, BallotAir, D>::non_primitive_preprocessors(&backend);
    preprocessors.push(Box::new(StatementPreprocessor::new(schema.clone())));
    let mut air_builders =
        PcsRecursionBackend::<Agg5, BallotAir, D>::non_primitive_air_builders(&backend);
    air_builders.push(Box::new(StatementAirBuilder::<D>::new(schema.clone())));
    let prepared = prover
        .prepare_circuit::<C5, D>(&circuit, &preprocessors, &air_builders, ConstraintProfile::Standard)
        .map_err(|e| format!("prepare outer: {e:?}"))?;
    let out = prepared.prove(&traces).map_err(|e| format!("outer prove: {e:?}"))?;
    eprintln!(
        "outer BabyBear⁵ proof of one in-circuit verification: {:?}, {} KiB",
        t.elapsed(),
        postcard::to_allocvec(&out).unwrap().len() / 1024
    );
    let verifier = prepared.verifier();
    verifier
        .verify(&out, pis)
        .map_err(|e| format!("outer verify: {e:?}"))?;
    // The outer proof binds the statement.
    let mut other = pis.to_vec();
    other[pv::VOTE] += F::ONE;
    if verifier.verify(&out, &other).is_ok() {
        return Err("outer proof accepted another statement".into());
    }
    Ok(())
}
    };
}

verifier_circuit!(
    run_verifier_circuit,
    Leaf5,
    Leaf5::new(0),
    InputProof,
    OpeningProof
);
verifier_circuit!(
    run_plain_verifier_circuit,
    Agg5,
    Agg5::new(),
    AggInputProof,
    AggOpeningProof
);

// Outer (aggregation) config: plain FRI over BabyBear⁵, aggregation FRI parameters.

type AggMmcs = MerkleTreeMmcs<<F as Field>::Packing, <F as Field>::Packing, Hash, Compress, 2, 8>;
type AggChallengeMmcs = ExtensionMmcs<F, C5, AggMmcs>;
type AggPcs = TwoAdicFriPcs<F, Radix2DitParallel<F>, AggMmcs, AggChallengeMmcs>;
type AggRecMmcs = RecValMmcs<F, 8, Hash, Compress>;
type AggInputProof = InputProofTargets<F, C5, AggRecMmcs>;
type AggOpeningProof =
    FriProofTargets<F, C5, RecExtensionValMmcs<F, C5, 8, AggRecMmcs>, AggInputProof, FriWitness<F>>;

fn agg_fri<M>(mmcs: M) -> FriParameters<M> {
    FriParameters {
        log_blowup: 3,
        log_final_poly_len: 0,
        max_log_arity: 1,
        num_queries: 40,
        batch_proof_of_work_bits: 0,
        commit_proof_of_work_bits: 0,
        query_proof_of_work_bits: 16,
        mmcs,
    }
}

#[derive(Clone)]
struct Agg5 {
    inner: StarkConfig<AggPcs, C5, Challenger>,
    native: NativeFriParams,
    verifier: FriVerifierParams,
}

impl Agg5 {
    fn new() -> Self {
        let params = agg_fri(AggChallengeMmcs::new(plain_mmcs()));
        let native = NativeFriParams::try_from_native::<F, _>(&params).unwrap();
        let verifier = FriVerifierParams::with_mmcs(
            params.log_blowup,
            params.log_final_poly_len,
            params.max_log_arity,
            params.commit_proof_of_work_bits,
            params.query_proof_of_work_bits,
            params.num_queries,
            POSEIDON2,
        );
        let pcs = AggPcs::new(Radix2DitParallel::default(), plain_mmcs(), params);
        Self {
            inner: StarkConfig::new(pcs, Challenger::new(perm().clone())),
            native,
            verifier,
        }
    }
}

impl StarkGenericConfig for Agg5 {
    type Pcs = AggPcs;
    type Challenge = C5;
    type Challenger = Challenger;

    fn pcs(&self) -> &AggPcs {
        self.inner.pcs()
    }

    fn initialise_challenger(&self) -> Challenger {
        self.inner.initialise_challenger()
    }
}

impl FriRecursionConfig for Agg5 {
    type Commitment = MerkleCapTargets<F, 8>;
    type InputProof = AggInputProof;
    type OpeningProof = AggOpeningProof;
    type RawOpeningProof = <AggPcs as p3_commit::Pcs<C5, Challenger>>::Proof;

    const DIGEST_ELEMS: usize = 8;

    fn native_fri_validation_params(&self) -> Option<NativeFriParams> {
        Some(self.native)
    }

    fn with_fri_opening_proof<'a, A, T>(
        prev: &RecursionInput<'a, Self, A>,
        f: impl FnOnce(&Self::RawOpeningProof) -> T,
    ) -> T
    where
        A: RecursiveAir<Val<Self>, Self::Challenge, LogUpGadget>,
    {
        match prev {
            RecursionInput::UniStark { proof, .. } => f(&proof.opening_proof),
            RecursionInput::BatchStark { proof, .. } => f(&proof.proof.opening_proof),
        }
    }

    fn prepare_circuit_for_verification(
        &self,
        circuit: &mut CircuitBuilder<C5>,
    ) -> Result<(), VerificationError> {
        Leaf5::new(0).prepare_circuit_for_verification(circuit)
    }

    fn pcs_verifier_params(&self) -> &FriVerifierParams {
        &self.verifier
    }

    fn set_fri_private_data(
        _config: &Self,
        runner: &mut CircuitRunner<'_, C5>,
        op_ids: &[NonPrimitiveOpId],
        opening_proof: &Self::RawOpeningProof,
        transcript: OpeningTranscript<Self>,
    ) -> Result<(), &'static str> {
        let fri = agg_fri(AggChallengeMmcs::new(plain_mmcs()));
        let OpeningTranscript {
            mut challenger,
            commitments_with_opening_points,
        } = transcript;
        observe_opened_values::<Self>(
            &mut challenger,
            &commitments_with_opening_points,
            fri.batch_proof_of_work_bits,
        );
        let claims: Vec<_> = commitments_with_opening_points
            .into_iter()
            .map(Into::into)
            .collect();
        let paths = restore_fri_query_paths(
            &fri,
            &plain_mmcs(),
            &plain_mmcs(),
            opening_proof,
            &mut challenger,
            &claims,
        )
        .map_err(|_| "Failed to restore FRI query paths")?;
        set_fri_mmcs_private_data::<F, C5, 8>(runner, op_ids, &paths, POSEIDON2)
    }
}

/// Witness level: the library's D5 verifier circuit accepts an honest BabyBear⁵ hiding ballot
/// proof and rejects a wrong public input and another voter's proof.
#[test]
#[ignore = "trial: make test-heavy"]
fn bb5_hiding_proof_satisfies_the_verifier_circuit() {
    let e = Election::new(4, 2);
    let (proof, pis) = ballot5(&e, 0, 1);
    run_verifier_circuit(&proof, &proof, &pis, false).expect("honest proof");
    // Wrong public input (another vote): the circuit is not satisfied.
    let mut bad = pis.clone();
    bad[pv::VOTE] = F::from_u32(2);
    let err = run_verifier_circuit(&proof, &proof, &bad, false).unwrap_err();
    eprintln!("wrong public input: {err:.160}");
    assert!(
        err.starts_with("run:") || err.starts_with("private data:"),
        "{err}"
    );
    // Another voter's proof for these public values: not satisfied.
    let (other, _) = ballot5(&e, 1, 1);
    assert!(run_verifier_circuit(&proof, &other, &pis, false).is_err());
}

/// A non-hiding BabyBear⁵ ballot proof (control only: the product's ballot proof must be zero
/// knowledge).
fn plain_ballot5(e: &Election) -> (p3_uni_stark::Proof<Agg5>, Vec<F>) {
    let s = &e.voters[0];
    let air = BallotAir::new(e.depth, 3).unwrap();
    let pis = BallotPublic {
        voting_root: e.voting.root(),
        election_id: e.id,
        nullifier: s.nullifier(&e.id),
        vote: Vote(1),
    }
    .to_fields();
    let trace = air
        .generate_trace(
            &BallotWitness {
                secret: &s.field(),
                path: &e.voting_path(s),
            },
            &e.id,
        )
        .unwrap();
    let proof = prove(&Agg5::new(), &air, trace, &pis).unwrap();
    verify(&Agg5::new(), &air, &proof, &pis).unwrap();
    (proof, pis)
}

/// Canary for the two library limits that stopped the trial at `Plonky3-recursion@3a69ba6`.
/// If this test fails after an upgrade, the limit is gone: retry standart-128 aggregation.
#[test]
#[ignore = "trial: make test-heavy"]
fn bb5_outer_proof_is_blocked_at_pinned_recursion() {
    let e = Election::new(4, 2);
    let (proof, pis) = ballot5(&e, 0, 1);
    let hiding = run_verifier_circuit(&proof, &proof, &pis, true).unwrap_err();
    eprintln!("BabyBear⁵ hiding, outer proof: {hiding}");
    assert!(hiding.contains("never used as an ALU operand"), "{hiding}");

    let (proof, pis) = plain_ballot5(&e);
    let plain = run_plain_verifier_circuit(&proof, &proof, &pis, true).unwrap_err();
    eprintln!("BabyBear⁵ non-hiding, outer proof: {plain}");
    assert!(
        plain.contains("audited built-in Statement table"),
        "{plain}"
    );
}
