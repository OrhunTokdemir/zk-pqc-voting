// SPDX-License-Identifier: MIT OR Apache-2.0

//! Recursive aggregation of ballot proofs into **group proofs** (adapted from
//! `plonky3-test-with-wasm@90ee868`, `aggregate.rs`).
//!
//! After voting closes, the aggregator sorts the accepted ballots by nullifier and splits them into
//! groups of `2^group_depth` slots (at most [`MAX_GROUP_DEPTH`], chosen from the memory budget; see
//! [`crate::election`]). A group is a Plonky3-recursion circuit that runs the [`BallotAir`] STARK
//! verifier once per slot and then proves, from the ballots' public values:
//!
//! - every ballot has the same voting root and election id;
//! - the *active* slots form a non-empty prefix (the last group may be partly filled; an inactive
//!   slot holds a copy of an active ballot and contributes nothing);
//! - the active nullifiers are **strictly increasing** by their 62-bit key ([`nullifier_key`]), so
//!   no nullifier repeats inside the group, and the last one is below the `next_key` the group
//!   commits to;
//! - the tally, and a receipt root over `H(N_e ‖ vote ‖ 0⁵ ‖ RECEIPT)` (zero leaf when inactive).
//!
//! The public statement ([`AggregateStatement`], layout [`Layout`]) is a *state transition*
//! `[initial state, final state, count]`. A [`State`] is the boundary nullifier key, the voting
//! root, the election id, the running tally and a running receipt commitment
//! `acc' = H(acc ‖ receipt_root)`. A group's initial key is its first nullifier key and its final
//! key is the next group's first key, so the chain condition `finalᵢ = initialᵢ₊₁` proves that
//! nullifiers increase strictly across *all* groups: nobody voted twice anywhere. [`crate::merge`]
//! checks that continuity inside a merge circuit; without merging the verifier checks it on the
//! public statements ([`AggregateStatement::chain`]).
//!
//! Each group is proven with a non-hiding FRI config ([`AggConfig`]): it only attests to values
//! that are already public, and an unsalted preprocessing commitment lets anyone rebuild the
//! verifier key ([`AggregateVerifier::derive_group`]) instead of trusting the aggregator's.

use p3_baby_bear::BabyBear;
use p3_challenger::DuplexChallenger;
use p3_circuit::ops::{Poseidon2PermCall, generate_poseidon2_trace, generate_recompose_trace};
use p3_circuit::{
    Circuit, CircuitBuilder, CircuitRunner, ExprId, NonPrimitiveOpId, StatementExport,
    StatementSchema,
};
use p3_circuit_prover::{
    AirVariant, BatchStarkProof, BatchStarkProver, CircuitVerifier, ConstraintProfile,
    PreparedCircuitProver, StatementAirBuilder, StatementPreprocessor, StatementProver,
    TablePacking,
};
use p3_commit::ExtensionMmcs;
use p3_dft::Radix2DitParallel;
use p3_field::{Field, PrimeCharacteristicRing, PrimeField32};
use p3_fri::{FriParameters, TwoAdicFriPcs};
use p3_lookup::logup::LogUpGadget;
use p3_merkle_tree::MerkleTreeMmcs;
use p3_poseidon2_circuit_air::BabyBearD4Width16;
use p3_recursion::pcs::fri::{
    FriProofTargets, HidingFriProofTargets, InputProofTargets, MerkleCapTargets,
    RecExtensionValMmcs, RecValHidingMmcs, RecValMmcs, Witness as FriWitness,
};
use p3_recursion::pcs::{
    restore_fri_query_paths, restore_hiding_fri_query_paths, set_fri_mmcs_private_data,
};
use p3_recursion::{
    FriRecursionBackend, FriRecursionBackendForExt, FriRecursionConfig, FriVerifierParams,
    NativeFriParams, OpeningTranscript, PcsRecursionBackend, Poseidon2Config, RecursionInput,
    RecursiveAir, StarkVerifierInputsBuilder, VerificationError, merge_hiding_random_openings,
    observe_opened_values, verify_p3_uni_proof_circuit,
};
use p3_symmetric::{PaddingFreeSponge, TruncatedPermutation};
use p3_uni_stark::{StarkConfig, StarkGenericConfig, Val};
use rand::SeedableRng;
use rand::rngs::StdRng;
use zkv_core::derive::{Nullifier, Secret};
use zkv_core::election::{ElectionId, Vote};
use zkv_core::field::{DIGEST_LEN, Digest, F};
use zkv_core::merkle::{MerklePath, depth_supported, root_from_path};
use zkv_core::poseidon2::{Domain, EXT_LEN, compress, perm};

use crate::ballot::{Ballot, BallotAir, BallotPublic, ElectionShape, MAX_CHOICES, MIN_CHOICES, pv};
use crate::receipts::Receipts;
use crate::stark::{
    Challenge, ChallengeMmcs, Challenger as LeafChallenger, Config, EXTENSION_DEGREE,
    Pcs as LeafPcs, Proof, deserialize, fri_params, hiding_mmcs, plain_mmcs, verifier_config,
};

/// Extension degree of the recursion circuit (the challenge field of the ballot proofs).
const D: usize = EXTENSION_DEGREE;

/// Largest group: `2^MAX_GROUP_DEPTH` ballots per group proof. Group proving memory grows roughly
/// linearly with the group size (source measurement: ~9.4 GB for 32 ballots).
pub const MAX_GROUP_DEPTH: usize = 5;
/// Most ballots in one aggregation: `2^MAX_TURNOUT_DEPTH` (the largest election tree, S2.4).
pub const MAX_TURNOUT_DEPTH: usize = zkv_core::merkle::MAX_ELECTION_DEPTH;

const _: () = assert!(1 << MAX_GROUP_DEPTH == zkv_core::manifest::MAX_GROUP_SIZE as usize);

/// Layout of a group (and merged) statement: `[initial, final, count]`, each state being
/// `key[2] ‖ voting_root[8] ‖ election_id[7] ‖ tally[choices] ‖ acc[8]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub choices: usize,
}

impl Layout {
    /// Boundary nullifier key (2 limbs).
    pub const KEY: usize = 0;
    pub const ROOT: usize = Self::KEY + 2;
    pub const ELECTION_ID: usize = Self::ROOT + DIGEST_LEN;
    pub const TALLY: usize = Self::ELECTION_ID + EXT_LEN;
    /// Bit width of `count` in the merge layer's range checks (counts up to 2047).
    pub const COUNT_BITS: u8 = 11;

    pub const fn new(choices: u32) -> Self {
        Self {
            choices: choices as usize,
        }
    }

    /// Running receipt commitment.
    pub const fn acc(&self) -> usize {
        Self::TALLY + self.choices
    }

    /// Width of one state.
    pub const fn state(&self) -> usize {
        self.acc() + DIGEST_LEN
    }

    pub const fn count(&self) -> usize {
        2 * self.state()
    }

    /// Statement length; never zero.
    #[allow(clippy::len_without_is_empty)]
    pub const fn len(&self) -> usize {
        self.count() + 1
    }
}

const _: () = assert!((1usize << MAX_TURNOUT_DEPTH) < (1 << Layout::COUNT_BITS));

/// Ordering key of a nullifier: its first two limbs, compared as canonical integers (62 bits).
/// Equal nullifiers have equal keys, so strictly increasing keys rule out a repeated nullifier.
/// (Distinct voters share a key with probability ~2^-62 per pair; that only makes aggregation
/// fail, it never accepts a double vote.)
pub fn nullifier_key(nullifier: &Nullifier) -> [F; 2] {
    [nullifier.0.0[0], nullifier.0.0[1]]
}

/// Final key of the last group: above every real key.
pub const KEY_END: [F; 2] = [F::NEG_ONE, F::NEG_ONE];

fn key_u64(k: &[F; 2]) -> u64 {
    (u64::from(k[0].as_canonical_u32()) << 32) | u64::from(k[1].as_canonical_u32())
}

/// `a < b` for nullifier keys.
pub fn key_lt(a: &[F; 2], b: &[F; 2]) -> bool {
    key_u64(a) < key_u64(b)
}

/// One end of a state transition (see the module docs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub key: [F; 2],
    pub root: Digest,
    pub election_id: ElectionId,
    pub tally: Vec<u32>,
    pub acc: Digest,
}

impl State {
    fn push_fields(&self, v: &mut Vec<F>) {
        v.extend_from_slice(&self.key);
        v.extend_from_slice(&self.root.0);
        v.extend_from_slice(self.election_id.elements());
        v.extend(self.tally.iter().map(|&t| F::from_u32(t)));
        v.extend_from_slice(&self.acc.0);
    }

    fn from_u32s(v: &[u32], layout: Layout) -> Self {
        let f = |at: usize| F::from_u32(v[at]);
        Self {
            key: [f(Layout::KEY), f(Layout::KEY + 1)],
            root: Digest(core::array::from_fn(|j| f(Layout::ROOT + j))),
            election_id: ElectionId(core::array::from_fn(|j| f(Layout::ELECTION_ID + j))),
            tally: v[Layout::TALLY..layout.acc()].to_vec(),
            acc: Digest(core::array::from_fn(|j| f(layout.acc() + j))),
        }
    }
}

/// Public statement of a group or merged proof.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AggregateStatement {
    pub initial: State,
    pub fin: State,
    /// Number of ballots covered.
    pub count: u32,
}

impl AggregateStatement {
    pub fn choices(&self) -> u32 {
        self.fin.tally.len() as u32
    }

    pub fn layout(&self) -> Layout {
        Layout::new(self.choices())
    }

    /// Statement of one group, computed natively.
    ///
    /// `entries` are the group's active `(nullifier, vote)` pairs in slot order, `slots` its size,
    /// `initial_tally` / `initial_acc` the running values before it and `next_key` the first key of
    /// the following group ([`KEY_END`] for the last one).
    pub fn for_group(
        shape: &ElectionShape,
        entries: &[(Nullifier, Vote)],
        slots: usize,
        initial_tally: Vec<u32>,
        initial_acc: Digest,
        next_key: [F; 2],
    ) -> Result<Self, AggregateError> {
        if initial_tally.len() != shape.choices as usize {
            return Err(AggregateError::WrongCount(initial_tally.len()));
        }
        let mut tally = initial_tally.clone();
        for &(_, vote) in entries {
            *tally
                .get_mut(vote.0 as usize)
                .ok_or(AggregateError::WrongCount(vote.0 as usize))? += 1;
        }
        let receipt_root = Receipts::padded(entries, slots)
            .map_err(|_| AggregateError::WrongCount(entries.len()))?
            .root();
        let first = entries.first().map_or(next_key, |(n, _)| nullifier_key(n));
        Ok(Self {
            initial: State {
                key: first,
                root: shape.voting_root,
                election_id: shape.election_id,
                tally: initial_tally,
                acc: initial_acc,
            },
            fin: State {
                key: next_key,
                root: shape.voting_root,
                election_id: shape.election_id,
                tally,
                acc: compress(&initial_acc, &receipt_root),
            },
            count: entries.len() as u32,
        })
    }

    /// Statement of a whole election held in one group (all ballots, `slots >= entries.len()`).
    pub fn for_single_group(
        shape: &ElectionShape,
        entries: &[(Nullifier, Vote)],
        slots: usize,
    ) -> Result<Self, AggregateError> {
        Self::for_group(
            shape,
            entries,
            slots,
            vec![0; shape.choices as usize],
            Digest::ZERO,
            KEY_END,
        )
    }

    /// Compose consecutive statements: each one's final state must equal the next one's initial
    /// state. This is exactly what the merge circuit enforces.
    pub fn chain(parts: &[Self]) -> Result<Self, AggregateError> {
        let first = parts.first().ok_or(AggregateError::WrongCount(0))?;
        for (i, w) in parts.windows(2).enumerate() {
            if w[0].fin != w[1].initial {
                return Err(AggregateError::Chain(format!(
                    "group {} ends in a different state than group {} starts",
                    i,
                    i + 1
                )));
            }
        }
        let count = parts.iter().map(|p| p.count).sum();
        Ok(Self {
            initial: first.initial.clone(),
            fin: parts.last().expect("non-empty").fin.clone(),
            count,
        })
    }

    /// Does this statement describe the whole election `shape`? It must keep the signed voting
    /// root and the election id, start from an empty tally and receipt commitment, and its tally
    /// must add up to its ballot count.
    pub fn check_election(&self, shape: &ElectionShape) -> Result<(), String> {
        if self.initial.root != shape.voting_root || self.fin.root != shape.voting_root {
            return Err("voting root differs from the signed root".into());
        }
        if self.initial.election_id != shape.election_id
            || self.fin.election_id != shape.election_id
        {
            return Err("election id differs".into());
        }
        if self.choices() != shape.choices || self.initial.tally.len() != self.fin.tally.len() {
            return Err("number of choices differs from the manifest".into());
        }
        if self.initial.tally.iter().any(|&t| t != 0) || self.initial.acc != Digest::ZERO {
            return Err("does not start from an empty tally and receipt commitment".into());
        }
        if self.fin.tally.iter().map(|&t| u64::from(t)).sum::<u64>() != u64::from(self.count) {
            return Err("tally does not add up to the ballot count".into());
        }
        if self.fin.key != KEY_END {
            return Err("does not end at the last group".into());
        }
        Ok(())
    }

    pub fn voting_root(&self) -> Digest {
        self.fin.root
    }

    pub fn election_id(&self) -> ElectionId {
        self.fin.election_id
    }

    /// Tally added by the ballots under this statement.
    pub fn tally(&self) -> Vec<u32> {
        self.fin
            .tally
            .iter()
            .zip(&self.initial.tally)
            .map(|(f, i)| f.wrapping_sub(*i))
            .collect()
    }

    /// The receipt commitment a voter checks their receipt against
    /// ([`crate::receipts::receipt_commitment`]).
    pub fn receipt_commitment(&self) -> Digest {
        self.fin.acc
    }

    pub fn to_fields(&self) -> Vec<F> {
        let mut v = Vec::with_capacity(self.layout().len());
        self.initial.push_fields(&mut v);
        self.fin.push_fields(&mut v);
        v.push(F::from_u32(self.count));
        v
    }

    /// Rejects a length that fits no supported choice count and non-canonical values.
    pub fn from_u32s(v: &[u32]) -> Option<Self> {
        // len = 2 · (25 + choices) + 1
        let choices = v.len().checked_sub(1)?.checked_div(2)?.checked_sub(25)?;
        let layout = Layout { choices };
        if layout.len() != v.len()
            || !(MIN_CHOICES as usize..=MAX_CHOICES as usize).contains(&choices)
            || v.iter().any(|&x| x >= F::ORDER_U32)
        {
            return None;
        }
        Some(Self {
            initial: State::from_u32s(&v[..layout.state()], layout),
            fin: State::from_u32s(&v[layout.state()..layout.count()], layout),
            count: v[layout.count()],
        })
    }

    pub fn to_u32s(&self) -> Vec<u32> {
        self.to_fields()
            .iter()
            .map(|x| x.as_canonical_u32())
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AggregateError {
    /// No ballots, too many for one group, or a shape that does not fit the election.
    #[error("wrong count or shape: {0}")]
    WrongCount(usize),
    #[error("ballot {0}: malformed proof")]
    MalformedProof(usize),
    #[error("ballot {0}: {1}")]
    InvalidChild(usize, String),
    #[error("ballots {0} and {1} have the same nullifier")]
    DuplicateNullifier(usize, usize),
    /// Two distinct nullifiers share an ordering key (~2^-62 per pair); cannot be aggregated.
    #[error("ballots {0} and {1} share a nullifier key")]
    KeyCollision(usize, usize),
    /// Consecutive statements do not chain.
    #[error("chain: {0}")]
    Chain(String),
    /// The recursion circuit could not be built or its witness does not satisfy it.
    #[error("circuit: {0}")]
    Circuit(String),
    #[error("prove: {0}")]
    Prove(String),
    #[error("verify: {0}")]
    Verify(String),
}

fn circuit_err(e: impl core::fmt::Debug) -> AggregateError {
    AggregateError::Circuit(format!("{e:?}"))
}

// -------------------------------------------------------------------------------------------------
// Input (leaf) config: lets the ballot STARKs of `crate::stark` be verified in-circuit.
// A BabyBear port of the upstream `koala_bear_d4_poseidon2_salted` built-in.

/// Poseidon2 permutation the recursive verifier uses for the challenger and Merkle hashing.
pub const POSEIDON2_CIRCUIT: Poseidon2Config = Poseidon2Config::BABY_BEAR_D4_W16;

/// FRI parameters of a ballot proof, in the two forms the recursion crate checks.
#[derive(Clone)]
pub struct LeafRecursionParams {
    native: NativeFriParams,
    verifier: FriVerifierParams,
}

impl LeafRecursionParams {
    pub(crate) fn new<M>(params: &FriParameters<M>) -> Self {
        Self {
            native: NativeFriParams::try_from_native::<F, _>(params).expect("valid FRI parameters"),
            verifier: FriVerifierParams::with_mmcs(
                params.log_blowup,
                params.log_final_poly_len,
                params.max_log_arity,
                params.commit_proof_of_work_bits,
                params.query_proof_of_work_bits,
                params.num_queries,
                POSEIDON2_CIRCUIT,
            ),
        }
    }
}

type LeafRecMmcs = RecValHidingMmcs<F, 8, 4, Hash, Compress, StdRng>;
type LeafInputProof = InputProofTargets<F, Challenge, LeafRecMmcs>;
type LeafOpeningProof = HidingFriProofTargets<
    F,
    Challenge,
    RecExtensionValMmcs<F, Challenge, 8, LeafRecMmcs>,
    LeafInputProof,
    FriWitness<F>,
>;

impl FriRecursionConfig for Config {
    type Commitment = MerkleCapTargets<F, 8>;
    type InputProof = LeafInputProof;
    type OpeningProof = LeafOpeningProof;
    type RawOpeningProof = <LeafPcs as p3_commit::Pcs<Challenge, LeafChallenger>>::Proof;

    const DIGEST_ELEMS: usize = 8;

    fn native_fri_validation_params(&self) -> Option<NativeFriParams> {
        Some(self.recursion.native)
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
        circuit: &mut CircuitBuilder<Challenge>,
    ) -> Result<(), VerificationError> {
        enable_circuit_ops(circuit);
        Ok(())
    }

    fn pcs_verifier_params(&self) -> &FriVerifierParams {
        &self.recursion.verifier
    }

    fn set_fri_private_data(
        _config: &Self,
        runner: &mut CircuitRunner<'_, Challenge>,
        op_ids: &[NonPrimitiveOpId],
        opening_proof: &Self::RawOpeningProof,
        transcript: OpeningTranscript<Self>,
    ) -> Result<(), &'static str> {
        // Verification only: these instances never commit, so their RNG is never drawn from.
        let input_hiding_mmcs = hiding_mmcs(StdRng::seed_from_u64(0));
        let fri_params = fri_params(ChallengeMmcs::new(hiding_mmcs(StdRng::seed_from_u64(0))));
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
            fri_params.batch_proof_of_work_bits,
        );
        let claims: Vec<_> = commitments_with_opening_points
            .into_iter()
            .map(Into::into)
            .collect();
        let query_paths = restore_hiding_fri_query_paths(
            &fri_params,
            &input_hiding_mmcs,
            &plain_mmcs(),
            &plain_mmcs(),
            &opening_proof.1,
            &mut challenger,
            &claims,
        )
        .map_err(|_| "Failed to restore salted FRI query paths")?;
        set_fri_mmcs_private_data::<F, Challenge, 8>(
            runner,
            op_ids,
            &query_paths,
            POSEIDON2_CIRCUIT,
        )
    }
}

// -------------------------------------------------------------------------------------------------
// Output config: plain (non-hiding) FRI over the same Poseidon2/BabyBear primitives.

type Perm = p3_baby_bear::Poseidon2BabyBear<16>;
type Hash = PaddingFreeSponge<Perm, 16, 8, 8>;
type Compress = TruncatedPermutation<Perm, 2, 8, 16>;
type AggMmcs = MerkleTreeMmcs<<F as Field>::Packing, <F as Field>::Packing, Hash, Compress, 2, 8>;
type AggChallengeMmcs = ExtensionMmcs<F, Challenge, AggMmcs>;
type AggChallenger = DuplexChallenger<F, Perm, 16, 8>;
type AggPcs = TwoAdicFriPcs<F, Radix2DitParallel<F>, AggMmcs, AggChallengeMmcs>;
type AggRecMmcs = RecValMmcs<F, 8, Hash, Compress>;
type AggInputProof = InputProofTargets<F, Challenge, AggRecMmcs>;
type AggOpeningProof = FriProofTargets<
    F,
    Challenge,
    RecExtensionValMmcs<F, Challenge, 8, AggRecMmcs>,
    AggInputProof,
    FriWitness<F>,
>;

fn agg_mmcs() -> AggMmcs {
    AggMmcs::new(Hash::new(perm().clone()), Compress::new(perm().clone()), 0)
}

/// Aggregation FRI parameters (source values): blowup 8 (the circuit tables have a higher
/// constraint degree than the ballot AIR), 40 queries, 16-bit grinding, arity 2.
pub fn agg_fri_params<M>(mmcs: M) -> FriParameters<M> {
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
pub struct AggConfig {
    inner: StarkConfig<AggPcs, Challenge, AggChallenger>,
    native_fri_params: NativeFriParams,
    fri_verifier_params: FriVerifierParams,
}

impl AggConfig {
    pub fn new() -> Self {
        let params = agg_fri_params(AggChallengeMmcs::new(agg_mmcs()));
        let native_fri_params =
            NativeFriParams::try_from_native::<F, _>(&params).expect("valid FRI parameters");
        let fri_verifier_params = FriVerifierParams::with_mmcs(
            params.log_blowup,
            params.log_final_poly_len,
            params.max_log_arity,
            params.commit_proof_of_work_bits,
            params.query_proof_of_work_bits,
            params.num_queries,
            POSEIDON2_CIRCUIT,
        );
        let pcs = AggPcs::new(Radix2DitParallel::default(), agg_mmcs(), params);
        Self {
            inner: StarkConfig::new(pcs, AggChallenger::new(perm().clone())),
            native_fri_params,
            fri_verifier_params,
        }
    }
}

impl Default for AggConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl StarkGenericConfig for AggConfig {
    type Pcs = AggPcs;
    type Challenge = Challenge;
    type Challenger = AggChallenger;

    fn pcs(&self) -> &Self::Pcs {
        self.inner.pcs()
    }

    fn initialise_challenger(&self) -> Self::Challenger {
        self.inner.initialise_challenger()
    }
}

/// Lets the aggregate itself be verified by a further recursion layer (the merges), and gives the
/// backend the table provers for proving under this config.
impl FriRecursionConfig for AggConfig {
    type Commitment = MerkleCapTargets<F, 8>;
    type InputProof = AggInputProof;
    type OpeningProof = AggOpeningProof;
    type RawOpeningProof = <AggPcs as p3_commit::Pcs<Challenge, AggChallenger>>::Proof;

    const DIGEST_ELEMS: usize = 8;

    fn native_fri_validation_params(&self) -> Option<NativeFriParams> {
        Some(self.native_fri_params)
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
        circuit: &mut CircuitBuilder<Challenge>,
    ) -> Result<(), VerificationError> {
        enable_circuit_ops(circuit);
        Ok(())
    }

    fn pcs_verifier_params(&self) -> &FriVerifierParams {
        &self.fri_verifier_params
    }

    fn set_fri_private_data(
        _config: &Self,
        runner: &mut CircuitRunner<'_, Challenge>,
        op_ids: &[NonPrimitiveOpId],
        opening_proof: &Self::RawOpeningProof,
        transcript: OpeningTranscript<Self>,
    ) -> Result<(), &'static str> {
        let fri_params = agg_fri_params(AggChallengeMmcs::new(agg_mmcs()));
        let OpeningTranscript {
            mut challenger,
            commitments_with_opening_points,
        } = transcript;
        observe_opened_values::<Self>(
            &mut challenger,
            &commitments_with_opening_points,
            fri_params.batch_proof_of_work_bits,
        );
        let claims: Vec<_> = commitments_with_opening_points
            .into_iter()
            .map(Into::into)
            .collect();
        let query_paths = restore_fri_query_paths(
            &fri_params,
            &agg_mmcs(),
            &agg_mmcs(),
            opening_proof,
            &mut challenger,
            &claims,
        )
        .map_err(|_| "Failed to restore FRI query paths")?;
        set_fri_mmcs_private_data::<F, Challenge, 8>(
            runner,
            op_ids,
            &query_paths,
            POSEIDON2_CIRCUIT,
        )
    }
}

fn enable_circuit_ops(circuit: &mut CircuitBuilder<Challenge>) {
    circuit.enable_poseidon2_perm::<BabyBearD4Width16, _>(
        generate_poseidon2_trace::<Challenge, BabyBearD4Width16>,
        perm().clone(),
    );
    circuit.enable_recompose::<BabyBear>(generate_recompose_trace::<BabyBear, Challenge>);
    circuit.set_recompose_coeff_ctl_for_decompose_links(true);
}

// -------------------------------------------------------------------------------------------------
// Circuit.

type Backend = FriRecursionBackendForExt<D, 16, 8, Poseidon2Config>;
type ChildInputs = StarkVerifierInputsBuilder<
    Config,
    <Config as FriRecursionConfig>::Commitment,
    <Config as FriRecursionConfig>::OpeningProof,
>;

fn backend() -> Backend {
    FriRecursionBackend::<16, 8, _>::new(POSEIDON2_CIRCUIT).for_extension_degree::<D>()
}

/// Allocated verifier inputs of one child proof.
struct ChildSlot {
    inputs: ChildInputs,
    op_ids: Vec<NonPrimitiveOpId>,
}

struct AggCircuit {
    circuit: Circuit<Challenge>,
    slots: Vec<ChildSlot>,
    schema: StatementSchema,
}

/// Base-field value of an extension target, constrained to have zero higher coefficients.
fn base_value(b: &mut CircuitBuilder<Challenge>, x: ExprId) -> Result<ExprId, AggregateError> {
    let coeffs = b
        .decompose_ext_to_base_coeffs_with_coeff_lookups::<BabyBear>(x)
        .map_err(circuit_err)?;
    for &c in &coeffs[1..] {
        b.assert_zero(c);
    }
    Ok(coeffs[0])
}

/// Pack base values into extension limbs of a Poseidon2 state (`D` coefficients each).
fn limbs(
    b: &mut CircuitBuilder<Challenge>,
    vals: &[ExprId],
) -> Result<Vec<ExprId>, AggregateError> {
    vals.chunks(D)
        .map(|c| {
            b.recompose_base_coeffs_to_ext_with_coeff_lookups::<BabyBear>(c)
                .map_err(circuit_err)
        })
        .collect()
}

/// One width-16 Poseidon2 permutation over the 16 base values of `state` (as `16 / D` extension
/// limbs); returns the first 8 outputs, matching the native `zkv_core::poseidon2::hash`.
fn perm_digest(
    b: &mut CircuitBuilder<Challenge>,
    state: &[ExprId; 16],
) -> Result<Vec<ExprId>, AggregateError> {
    let inputs = limbs(b, state)?;
    let (_, outputs) = b
        .add_poseidon2_perm(&Poseidon2PermCall {
            config: POSEIDON2_CIRCUIT,
            new_start: true,
            merkle_path: false,
            mmcs_bit: None,
            mmcs_bit2: None,
            inputs: inputs.into_iter().map(Some).collect(),
            out_ctl: vec![true, true],
            return_all_outputs: false,
            absorb_len: 0,
        })
        .map_err(circuit_err)?;
    let mut digest = Vec::with_capacity(DIGEST_LEN);
    for out in outputs.into_iter().take(DIGEST_LEN / D) {
        let limb = out.ok_or_else(|| circuit_err("missing Poseidon2 output"))?;
        digest.extend(
            b.decompose_ext_to_base_coeffs_with_coeff_lookups::<BabyBear>(limb)
                .map_err(circuit_err)?,
        );
    }
    Ok(digest)
}

/// `H(left ‖ right)` in-circuit.
fn compress_in_circuit(
    b: &mut CircuitBuilder<Challenge>,
    left: &[ExprId],
    right: &[ExprId],
) -> Result<Vec<ExprId>, AggregateError> {
    let mut state = [left[0]; 16];
    state[..DIGEST_LEN].copy_from_slice(&left[..DIGEST_LEN]);
    state[DIGEST_LEN..].copy_from_slice(&right[..DIGEST_LEN]);
    perm_digest(b, &state)
}

/// Receipt leaf `H(N_e ‖ vote ‖ 0⁵ ‖ RECEIPT)` in-circuit (layout of `zkv_core::poseidon2`).
fn receipt_leaf_in_circuit(
    b: &mut CircuitBuilder<Challenge>,
    nullifier: &[ExprId],
    vote: ExprId,
    zero: ExprId,
    tag: ExprId,
) -> Result<Vec<ExprId>, AggregateError> {
    let mut state = [zero; 16];
    state[..DIGEST_LEN].copy_from_slice(&nullifier[..DIGEST_LEN]);
    state[zkv_core::poseidon2::EXT_OFFSET] = vote;
    state[zkv_core::poseidon2::TAG_INDEX] = tag;
    perm_digest(b, &state)
}

/// A base-field circuit input (public input wire with zero higher coefficients).
fn base_input(b: &mut CircuitBuilder<Challenge>) -> Result<ExprId, AggregateError> {
    let t = b.public_input();
    base_value(b, t)
}

/// Canonical bits of a nullifier key, most significant first (2 × 31 bits).
/// `decompose_to_bits` pins every limb to its canonical representation, so a key has exactly one
/// bit string.
fn key_bits(
    b: &mut CircuitBuilder<Challenge>,
    key: [ExprId; 2],
) -> Result<Vec<ExprId>, AggregateError> {
    let mut out = Vec::with_capacity(62);
    for limb in key {
        let mut bits = b
            .decompose_to_bits::<BabyBear>(limb, 31)
            .map_err(circuit_err)?;
        bits.reverse();
        out.extend(bits);
    }
    Ok(out)
}

/// `1` if `x < y` as unsigned integers (MSB-first boolean bit strings of equal length), else `0`.
fn less_than(b: &mut CircuitBuilder<Challenge>, x: &[ExprId], y: &[ExprId], one: ExprId) -> ExprId {
    let mut lt = b.define_const(Challenge::ZERO);
    let mut eq = one;
    for (&xi, &yi) in x.iter().zip(y) {
        // lt += eq · (1 − xᵢ) · yᵢ: the first differing bit has xᵢ = 0, yᵢ = 1.
        let not_x = b.sub(one, xi);
        let t = b.mul(not_x, yi);
        let et = b.mul(eq, t);
        lt = b.add(lt, et);
        // eq · (1 − (xᵢ − yᵢ)²): still equal so far.
        let d = b.sub(xi, yi);
        let d2 = b.mul(d, d);
        let same = b.sub(one, d2);
        eq = b.mul(eq, same);
    }
    lt
}

/// `1 / ∏_{j ≠ c} (c − j)` for `j, c ∈ 0..n`: the Lagrange weights of the vote indicators.
fn indicator_weights(n: u32) -> Vec<F> {
    (0..n)
        .map(|c| {
            let denom = (0..n)
                .filter(|&j| j != c)
                .map(|j| F::from_u32(c) - F::from_u32(j))
                .product::<F>();
            denom.inverse()
        })
        .collect()
}

/// Allowed group shapes: an election tree depth, a choice count and `1..=MAX_GROUP_DEPTH`.
fn check_shape(tree_depth: usize, choices: u32, group_depth: usize) -> Result<(), AggregateError> {
    if !depth_supported(tree_depth)
        || !(MIN_CHOICES..=MAX_CHOICES).contains(&choices)
        || !(1..=MAX_GROUP_DEPTH).contains(&group_depth)
    {
        return Err(AggregateError::WrongCount(1usize << group_depth.min(31)));
    }
    Ok(())
}

/// Build the group circuit for `2^group_depth` slots of ballots with this tree depth and choice
/// count. Its shape depends only on those and on the shape of `template` (any such ballot proof),
/// never on values.
///
/// Public inputs, after the children's: `active[slots]`, `initial_tally[choices]`,
/// `initial_acc[8]`, `next_key[2]` (see [`GroupProver::prove`]).
fn build_group_circuit(
    cfg: &Config,
    backend: &Backend,
    template: &Proof,
    tree_depth: usize,
    choices: u32,
    group_depth: usize,
) -> Result<AggCircuit, AggregateError> {
    check_shape(tree_depth, choices, group_depth)?;
    let n = 1usize << group_depth;
    let air = BallotAir::new(tree_depth, choices).map_err(circuit_err)?;
    let layout = Layout::new(choices);
    let mut b = CircuitBuilder::<Challenge>::new();
    PcsRecursionBackend::<Config, BallotAir, D>::prepare_circuit(backend, cfg, &mut b)
        .map_err(circuit_err)?;

    // 1. Verify every slot's ballot STARK and read its public values as base-field targets.
    let mut slots = Vec::with_capacity(n);
    let mut pvs: Vec<Vec<ExprId>> = Vec::with_capacity(n);
    for _ in 0..n {
        let inputs =
            ChildInputs::try_allocate(&mut b, template, None, pv::LEN).map_err(circuit_err)?;
        let op_ids = verify_p3_uni_proof_circuit::<
            BallotAir,
            Config,
            <Config as FriRecursionConfig>::Commitment,
            <Config as FriRecursionConfig>::InputProof,
            <Config as FriRecursionConfig>::OpeningProof,
            _,
            16,
            8,
        >(
            cfg,
            &air,
            &mut b,
            &inputs.proof_targets,
            &inputs.air_public_targets,
            &inputs.preprocessed_commit,
            cfg.pcs_verifier_params(),
            POSEIDON2_CIRCUIT,
        )
        .map_err(circuit_err)?;
        pvs.push(
            inputs
                .air_public_targets
                .iter()
                .map(|&t| base_value(&mut b, t))
                .collect::<Result<_, _>>()?,
        );
        slots.push(ChildSlot { inputs, op_ids });
    }

    // 2. The same voting root and election id everywhere.
    for child in &pvs[1..] {
        for j in 0..DIGEST_LEN {
            b.connect(child[pv::ROOT + j], pvs[0][pv::ROOT + j]);
        }
        for j in 0..EXT_LEN {
            b.connect(child[pv::ELECTION_ID + j], pvs[0][pv::ELECTION_ID + j]);
        }
    }

    // 3. Witness inputs.
    let act: Vec<ExprId> = (0..n)
        .map(|_| base_input(&mut b))
        .collect::<Result<_, _>>()?;
    let init_tally: Vec<ExprId> = (0..layout.choices)
        .map(|_| base_input(&mut b))
        .collect::<Result<_, _>>()?;
    let init_acc: Vec<ExprId> = (0..DIGEST_LEN)
        .map(|_| base_input(&mut b))
        .collect::<Result<_, _>>()?;
    let next_key = [base_input(&mut b)?, base_input(&mut b)?];

    let zero = b.define_const(Challenge::ZERO);
    let one = b.define_const(Challenge::ONE);

    // 4. Active slots are a non-empty prefix: act ∈ {0,1}, act[0] = 1, act[i] ≤ act[i−1].
    b.connect(act[0], one);
    for i in 0..n {
        let am1 = b.sub(act[i], one);
        let p = b.mul(act[i], am1);
        b.assert_zero(p);
        if i > 0 {
            let gap = b.sub(one, act[i - 1]);
            let p = b.mul(act[i], gap);
            b.assert_zero(p);
        }
    }

    // 5. Strictly increasing nullifier keys over the active slots, and last active < next_key.
    let keys: Vec<[ExprId; 2]> = pvs
        .iter()
        .map(|c| [c[pv::NULLIFIER], c[pv::NULLIFIER + 1]])
        .collect();
    let bits: Vec<Vec<ExprId>> = keys
        .iter()
        .map(|&k| key_bits(&mut b, k))
        .collect::<Result<_, _>>()?;
    for i in 1..n {
        let lt = less_than(&mut b, &bits[i - 1], &bits[i], one);
        let miss = b.sub(lt, one);
        let p = b.mul(act[i], miss);
        b.assert_zero(p);
    }
    // The last active key: Σ (act[i] − act[i+1]) · key[i]; exactly one weight is 1.
    let mut last = [zero, zero];
    for i in 0..n {
        let w = if i + 1 < n {
            b.sub(act[i], act[i + 1])
        } else {
            act[i]
        };
        for l in 0..2 {
            let t = b.mul(w, keys[i][l]);
            last[l] = b.add(last[l], t);
        }
    }
    let last_bits = key_bits(&mut b, last)?;
    let next_bits = key_bits(&mut b, next_key)?;
    let lt = less_than(&mut b, &last_bits, &next_bits, one);
    b.connect(lt, one);

    // 6. Receipt leaves (zero when inactive) and the group's receipt root, paired like
    //    `MerkleTree::new`.
    let tag = b.define_const(Challenge::from(Domain::Receipt.tag()));
    let mut level = Vec::with_capacity(n);
    for (i, child) in pvs.iter().enumerate() {
        let leaf = receipt_leaf_in_circuit(
            &mut b,
            &child[pv::NULLIFIER..pv::NULLIFIER + DIGEST_LEN],
            child[pv::VOTE],
            zero,
            tag,
        )?;
        let mut masked = Vec::with_capacity(DIGEST_LEN);
        for x in leaf {
            let m = b.mul(act[i], x);
            masked.push(base_value(&mut b, m)?);
        }
        level.push(masked);
    }
    for _ in 0..group_depth {
        let mut next = Vec::with_capacity(level.len() / 2);
        for pair in level.chunks(2) {
            next.push(compress_in_circuit(&mut b, &pair[0], &pair[1])?);
        }
        level = next;
    }
    let receipt_root = level.pop().expect("tree has a root");

    // 7. Running tally. Each child's AIR pins vote ∈ 0..choices; the Lagrange indicators
    //    1[v = c] = w_c · ∏_{j≠c} (v − j) are exact there, and count only for active slots.
    let consts: Vec<ExprId> = (0..choices)
        .map(|j| b.define_const(Challenge::from_u32(j)))
        .collect();
    let weights: Vec<ExprId> = indicator_weights(choices)
        .into_iter()
        .map(|w| b.define_const(Challenge::from(w)))
        .collect();
    let mut tally = init_tally.clone();
    let mut count = zero;
    for (i, child) in pvs.iter().enumerate() {
        let v = child[pv::VOTE];
        let diffs: Vec<ExprId> = consts.iter().map(|&c| b.sub(v, c)).collect();
        // prefix[c] = ∏_{j<c} (v − j), suffix[c] = ∏_{j>c} (v − j).
        let mut prefix = Vec::with_capacity(layout.choices);
        let mut acc = one;
        for &d in &diffs {
            prefix.push(acc);
            acc = b.mul(acc, d);
        }
        let mut suffix = vec![one; layout.choices];
        let mut acc = one;
        for c in (0..layout.choices).rev() {
            suffix[c] = acc;
            acc = b.mul(acc, diffs[c]);
        }
        for c in 0..layout.choices {
            let p = b.mul(prefix[c], suffix[c]);
            let ind = b.mul(p, weights[c]);
            let t = b.mul(act[i], ind);
            tally[c] = b.add(tally[c], t);
        }
        count = b.add(count, act[i]);
    }

    // 8. Receipt commitment: acc' = H(acc ‖ receipt_root).
    let acc = compress_in_circuit(&mut b, &init_acc, &receipt_root)?;

    // 9. Statement `[initial, final, count]` in `Layout` order.
    let root = &pvs[0][pv::ROOT..pv::ROOT + DIGEST_LEN];
    let eid = &pvs[0][pv::ELECTION_ID..pv::ELECTION_ID + EXT_LEN];
    let mut exports: Vec<ExprId> = Vec::with_capacity(layout.len());
    exports.extend(keys[0]);
    exports.extend_from_slice(root);
    exports.extend_from_slice(eid);
    exports.extend(&init_tally);
    exports.extend(&init_acc);
    exports.extend(next_key);
    exports.extend_from_slice(root);
    exports.extend_from_slice(eid);
    exports.extend(&tally);
    exports.extend(&acc);
    exports.push(count);
    let exports: Vec<_> = exports.into_iter().map(StatementExport::Base).collect();
    let schema = b
        .set_statement_exports::<BabyBear>(&exports)
        .map_err(circuit_err)?;
    debug_assert_eq!(schema.base_len(), layout.len());

    let circuit = b.build().map_err(circuit_err)?;
    Ok(AggCircuit {
        circuit,
        slots,
        schema,
    })
}

/// Commit to the circuit relation once; returns the batch prover over [`AggConfig`].
fn prepare(
    agg: &AggCircuit,
    backend: &Backend,
) -> Result<PreparedCircuitProver<AggConfig>, AggregateError> {
    let mut prover = BatchStarkProver::new(AggConfig::new())
        .with_table_packing(TablePacking::new(1, 4))
        .with_alu_variant(AirVariant::Baseline);
    for p in PcsRecursionBackend::<AggConfig, BallotAir, D>::non_primitive_provers(backend, D) {
        prover.register_table_prover(p);
    }
    prover.register_table_prover(Box::new(StatementProver::<D>::new(agg.schema.clone())));
    let mut preprocessors =
        PcsRecursionBackend::<AggConfig, BallotAir, D>::non_primitive_preprocessors(backend);
    preprocessors.push(Box::new(StatementPreprocessor::new(agg.schema.clone())));
    let mut air_builders =
        PcsRecursionBackend::<AggConfig, BallotAir, D>::non_primitive_air_builders(backend);
    air_builders.push(Box::new(StatementAirBuilder::<D>::new(agg.schema.clone())));
    prover
        .prepare_circuit::<Challenge, D>(
            &agg.circuit,
            &preprocessors,
            &air_builders,
            ConstraintProfile::Standard,
        )
        .map_err(|e| AggregateError::Prove(format!("{e:?}")))
}

/// The tables of an aggregation (group or merge) proof, read off the AIRs its verifier fixes
/// (`security::batch_estimate`). The AIRs are rebuilt from the committed relation as the library's
/// own verifier does: primitive tables from the row counts, the others through the backend's
/// table provers and the built-in Statement table. Constraints and degrees include the LogUp
/// argument (`p3_batch_stark::symbolic`), with the lookups the verifier committed to.
pub fn table_shapes(
    verifier: &CircuitVerifier<AggConfig>,
) -> Result<Vec<crate::security::TableShape>, AggregateError> {
    use p3_air::{AirLayout, BaseAir};
    use p3_batch_stark::symbolic::{get_log_num_quotient_chunks, get_symbolic_constraints};
    use p3_circuit::ops::NpoTypeId;
    use p3_circuit_prover::{NonPrimitiveTableEntry, reconstruct_circuit_table_airs};

    let err = |e: String| AggregateError::Circuit(format!("table shapes: {e}"));
    let relation = verifier.relation();
    let schema = relation.statement_layout().schema();
    let backend = backend();
    let mut provers =
        PcsRecursionBackend::<AggConfig, BallotAir, D>::non_primitive_provers(&backend, D);
    provers.push(Box::new(StatementProver::<D>::new(schema.clone())));
    let npo_airs = relation
        .non_primitives()
        .iter()
        .map(|npo| {
            let prover = provers
                .iter()
                .find(|p| p.op_type() == *npo.op_type())
                .ok_or_else(|| format!("no table prover for {:?}", npo.op_type()))?;
            let public_values = if *npo.op_type() == NpoTypeId::statement() {
                vec![F::ZERO; schema.base_len()]
            } else {
                npo.public_values().to_vec()
            };
            let entry = NonPrimitiveTableEntry {
                op_type: npo.op_type().clone(),
                rows: npo.rows(),
                lanes: npo.lanes(),
                public_values,
                air_variant: npo.air_variant(),
            };
            prover.batch_air_from_table_entry(verifier.config(), D, D as u32, &entry)
        })
        .collect::<Result<Vec<_>, String>>()
        .map_err(err)?;
    let airs = reconstruct_circuit_table_airs::<AggConfig, D>(relation, &npo_airs)
        .map_err(|e| err(format!("{e:?}")))?;
    let lookups = &verifier.common_data().lookups;
    let degree_bits = relation.trace_degree_bits();
    if lookups.len() != airs.len() || degree_bits.len() != airs.len() {
        return Err(err("tables, lookups and degrees disagree".into()));
    }
    let gadget = LogUpGadget::new();
    Ok(airs
        .iter()
        .zip(lookups)
        .zip(degree_bits)
        .map(|((air, lookups), &log_rows)| {
            let layout = AirLayout::from_air(air);
            let (base, ext) =
                get_symbolic_constraints::<F, Challenge, _, _>(air, layout, lookups, &gadget);
            let max_constraint_degree = base
                .iter()
                .map(|c| c.degree_multiple())
                .chain(ext.iter().map(|c| c.degree_multiple()))
                .max()
                .unwrap_or(0)
                .max(1);
            let log_chunks = get_log_num_quotient_chunks::<F, Challenge, _, _>(
                air,
                layout,
                1 << log_rows,
                lookups,
                0,
                &gadget,
            );
            crate::security::TableShape {
                log_rows,
                main_width: BaseAir::<F>::width(air),
                main_next: !air.main_next_row_columns().is_empty(),
                preprocessed_width: air.preprocessed_width(),
                preprocessed_next: !air.preprocessed_next_row_columns().is_empty(),
                num_constraints: base.len() + ext.len(),
                max_constraint_degree,
                num_quotient_chunks: 1 << log_chunks,
                num_lookups: lookups.len(),
                lookup_messages: lookups.iter().map(|l| l.elements.len()).sum(),
                max_message_width: lookups
                    .iter()
                    .flat_map(|l| l.elements.iter().map(Vec::len))
                    .max()
                    .unwrap_or(0),
            }
        })
        .collect())
}

/// Openings of a proof, per table: `(log rows, main width, main next, preprocessed width,
/// preprocessed next, quotient chunks, permutation columns)`. Checks [`table_shapes`] against a
/// real proof.
#[doc(hidden)]
pub fn opened_shapes(proof: &AggProof) -> Vec<(usize, usize, bool, usize, bool, usize, usize)> {
    proof
        .proof
        .opened_values
        .instances
        .iter()
        .zip(&proof.proof.degree_bits)
        .map(|(o, &bits)| {
            let b = &o.base_opened_values;
            (
                bits,
                b.trace_local.len(),
                b.trace_next.is_some(),
                b.preprocessed.as_ref().map_or(0, |p| p.local.len()),
                b.preprocessed.as_ref().is_some_and(|p| p.next.is_some()),
                b.quotient_chunks.len(),
                o.permutation_local.len(),
            )
        })
        .collect()
}

// -------------------------------------------------------------------------------------------------
// Public API.

pub type AggProof = BatchStarkProof<AggConfig>;

/// A ballot ready for a group: its proof and the public values it proves.
pub type Child = (Proof, Vec<F>);

/// A group circuit, committed once and reused for every group of the same shape.
pub struct GroupProver {
    shape: ElectionShape,
    group_depth: usize,
    cfg: Config,
    backend: Backend,
    agg: AggCircuit,
    prover: PreparedCircuitProver<AggConfig>,
}

impl GroupProver {
    /// Build and commit the circuit for `2^group_depth` slots of this election's ballots.
    /// `template` is any ballot proof of the same tree depth (only its shape is used).
    pub fn new(
        template: &Proof,
        shape: &ElectionShape,
        group_depth: usize,
    ) -> Result<Self, AggregateError> {
        check_shape(shape.tree_depth, shape.choices, group_depth)?;
        let cfg = verifier_config();
        let backend = backend();
        let agg = build_group_circuit(
            &cfg,
            &backend,
            template,
            shape.tree_depth,
            shape.choices,
            group_depth,
        )?;
        let prover = prepare(&agg, &backend)?;
        Ok(Self {
            shape: *shape,
            group_depth,
            cfg,
            backend,
            agg,
            prover,
        })
    }

    pub fn slots(&self) -> usize {
        1 << self.group_depth
    }

    pub fn group_depth(&self) -> usize {
        self.group_depth
    }

    pub fn shape(&self) -> &ElectionShape {
        &self.shape
    }

    /// Verifier key of this shape. Anyone can rebuild it ([`AggregateVerifier::derive_group`]).
    pub fn verifier(&self) -> AggregateVerifier {
        AggregateVerifier {
            verifier: self.prover.verifier(),
            choices: self.shape.choices,
        }
    }

    /// Prove one group without native checks.
    ///
    /// `children` are the active ballots in slot order (1 to `slots`); the remaining slots get
    /// copies of the first one and stay inactive. The statement is computed natively from the
    /// children's public values; the proof only verifies if the circuit accepts it.
    pub fn prove(
        &self,
        children: &[Child],
        initial_tally: Vec<u32>,
        initial_acc: Digest,
        next_key: [F; 2],
    ) -> Result<(AggProof, AggregateStatement), AggregateError> {
        let n = self.slots();
        if children.is_empty() || children.len() > n {
            return Err(AggregateError::WrongCount(children.len()));
        }
        if initial_tally.len() != self.shape.choices as usize {
            return Err(AggregateError::WrongCount(initial_tally.len()));
        }
        let air = BallotAir::new(self.shape.tree_depth, self.shape.choices).map_err(circuit_err)?;
        let filled: Vec<&Child> = (0..n)
            .map(|i| children.get(i).unwrap_or(&children[0]))
            .collect();

        let mut public = Vec::new();
        let mut private = Vec::new();
        for (i, (slot, (proof, pis))) in self
            .agg
            .slots
            .iter()
            .zip(filled.iter().copied())
            .enumerate()
        {
            let bad = |e: VerificationError| AggregateError::InvalidChild(i, format!("{e:?}"));
            public.extend(
                slot.inputs
                    .try_pack_public_values(pis, proof, &None)
                    .map_err(bad)?,
            );
            private.extend(slot.inputs.try_pack_private_values(proof).map_err(bad)?);
        }
        public.extend((0..n).map(|i| Challenge::from_bool(i < children.len())));
        public.extend(initial_tally.iter().map(|&t| Challenge::from_u32(t)));
        public.extend(initial_acc.0.map(Challenge::from));
        public.extend(next_key.map(Challenge::from));

        let traces = {
            let mut runner = self.agg.circuit.runner();
            runner.set_public_inputs(&public).map_err(circuit_err)?;
            runner.set_private_inputs(&private).map_err(circuit_err)?;
            for (i, (slot, (proof, pis))) in self
                .agg
                .slots
                .iter()
                .zip(filled.iter().copied())
                .enumerate()
            {
                let input = RecursionInput::UniStark {
                    proof,
                    air: &air,
                    public_inputs: pis.clone(),
                    preprocessed_commit: None,
                };
                PcsRecursionBackend::<Config, BallotAir, D>::set_private_data(
                    &self.backend,
                    &self.cfg,
                    &mut runner,
                    &slot.op_ids,
                    &input,
                )
                .map_err(|e| AggregateError::InvalidChild(i, e.to_string()))?;
            }
            runner.run().map_err(circuit_err)?
        };

        let statement = AggregateStatement::for_group(
            &self.shape,
            &entries_of(children)?,
            n,
            initial_tally,
            initial_acc,
            next_key,
        )?;
        let proof = self
            .prover
            .prove(&traces)
            .map_err(|e| AggregateError::Prove(format!("{e:?}")))?;
        Ok((proof, statement))
    }
}

/// `(nullifier, vote)` of each child, in order. A child whose public values are not a ballot
/// statement is an error.
pub fn entries_of(children: &[Child]) -> Result<Vec<(Nullifier, Vote)>, AggregateError> {
    children
        .iter()
        .enumerate()
        .map(|(i, (_, pis))| {
            BallotPublic::from_fields(pis)
                .map(|p| (p.nullifier, p.vote))
                .ok_or(AggregateError::MalformedProof(i))
        })
        .collect()
}

/// Smallest group depth (at least 1) whose `2^depth` slots hold `n` ballots.
pub fn group_depth_for(n: usize) -> usize {
    n.max(2).next_power_of_two().trailing_zeros() as usize
}

/// Native checks of every ballot, then sort by nullifier key.
///
/// Rejects a repeated nullifier, an out-of-range vote, a malformed proof and any ballot STARK that
/// does not verify for this election. Returns the children in strictly increasing key order.
pub fn verified_sorted_children(
    ballots: &[Ballot],
    shape: &ElectionShape,
) -> Result<Vec<Child>, AggregateError> {
    let order = sort_ballots(ballots)?;
    let mut children = Vec::with_capacity(ballots.len());
    for i in order {
        let ballot = &ballots[i];
        let proof = ballot
            .verify(shape)
            .map_err(|e| AggregateError::InvalidChild(i, e.to_string()))?;
        children.push((
            proof,
            shape.public(ballot.nullifier, ballot.vote).to_fields(),
        ));
    }
    Ok(children)
}

/// `(proof, public values)` of every ballot in nullifier-key order without verifying anything
/// (only decoding). Duplicates stay adjacent, so the group circuit must reject them. For attack
/// experiments: [`verified_sorted_children`] is the normal path.
pub fn unchecked_sorted_children(
    ballots: &[Ballot],
    shape: &ElectionShape,
) -> Result<Vec<Child>, AggregateError> {
    let mut order: Vec<usize> = (0..ballots.len()).collect();
    order.sort_by_key(|&i| key_u64(&nullifier_key(&ballots[i].nullifier)));
    order
        .into_iter()
        .map(|i| {
            let b = &ballots[i];
            let proof = deserialize(&b.proof).ok_or(AggregateError::MalformedProof(i))?;
            Ok((proof, shape.public(b.nullifier, b.vote).to_fields()))
        })
        .collect()
}

/// Ballot indices in strictly increasing nullifier-key order. Rejects a repeated nullifier
/// (`DuplicateNullifier`, original indices) and the negligible case of two distinct nullifiers
/// with the same key (`KeyCollision`).
pub fn sort_ballots(ballots: &[Ballot]) -> Result<Vec<usize>, AggregateError> {
    let key = |i: usize| key_u64(&nullifier_key(&ballots[i].nullifier));
    let mut order: Vec<usize> = (0..ballots.len()).collect();
    order.sort_by_key(|&i| key(i));
    for w in order.windows(2) {
        if key(w[0]) == key(w[1]) {
            let (a, b) = (w[0].min(w[1]), w[0].max(w[1]));
            return Err(if ballots[a].nullifier == ballots[b].nullifier {
                AggregateError::DuplicateNullifier(a, b)
            } else {
                AggregateError::KeyCollision(a, b)
            });
        }
    }
    Ok(order)
}

/// A single-group aggregate: the proof, its statement and the receipts of its ballots.
pub struct AggregateBundle {
    pub proof: AggProof,
    pub statement: AggregateStatement,
    /// Kept by the aggregator to hand each voter their path; not part of the proof.
    pub receipts: Receipts,
}

/// One group holding the whole election (up to `2^MAX_GROUP_DEPTH` ballots): native checks, sort,
/// prove. Larger elections go through [`crate::election`].
pub fn aggregate(
    ballots: &[Ballot],
    shape: &ElectionShape,
) -> Result<AggregateBundle, AggregateError> {
    if ballots.is_empty() || ballots.len() > 1 << MAX_GROUP_DEPTH {
        return Err(AggregateError::WrongCount(ballots.len()));
    }
    let children = verified_sorted_children(ballots, shape)?;
    aggregate_unchecked(&children, shape)
}

/// Prove one whole-election group of children, in the given order, without native checks.
///
/// Exposed so tests can show the *circuit* rejects bad children; use [`aggregate`].
#[doc(hidden)]
pub fn aggregate_unchecked(
    children: &[Child],
    shape: &ElectionShape,
) -> Result<AggregateBundle, AggregateError> {
    if children.is_empty() || children.len() > 1 << MAX_GROUP_DEPTH {
        return Err(AggregateError::WrongCount(children.len()));
    }
    let group = GroupProver::new(&children[0].0, shape, group_depth_for(children.len()))?;
    let (proof, statement) = group.prove(
        children,
        vec![0; shape.choices as usize],
        Digest::ZERO,
        KEY_END,
    )?;
    let receipts = Receipts::padded(&entries_of(children)?, group.slots())
        .map_err(|_| AggregateError::WrongCount(children.len()))?;
    Ok(AggregateBundle {
        proof,
        statement,
        receipts,
    })
}

/// Verifier key for group proofs of one shape: the committed circuit relation.
#[derive(Clone)]
pub struct AggregateVerifier {
    verifier: CircuitVerifier<AggConfig>,
    choices: u32,
}

impl AggregateVerifier {
    /// Rebuild the key for groups of `2^group_depth` ballots of this tree depth and choice count,
    /// from scratch. Proves one throwaway ballot (random voter, random path) only to learn the
    /// child proof shape; the key does not depend on it.
    pub fn derive_group(
        tree_depth: usize,
        choices: u32,
        group_depth: usize,
    ) -> Result<Self, AggregateError> {
        check_shape(tree_depth, choices, group_depth)?;
        Self::from_template(
            &throwaway_ballot(tree_depth, choices)?,
            tree_depth,
            choices,
            group_depth,
        )
    }

    /// Key for groups of `2^group_depth` slots from any ballot proof of this tree depth.
    pub fn from_template(
        template: &Proof,
        tree_depth: usize,
        choices: u32,
        group_depth: usize,
    ) -> Result<Self, AggregateError> {
        check_shape(tree_depth, choices, group_depth)?;
        let backend = backend();
        let agg = build_group_circuit(
            &verifier_config(),
            &backend,
            template,
            tree_depth,
            choices,
            group_depth,
        )?;
        Ok(Self {
            verifier: prepare(&agg, &backend)?.verifier(),
            choices,
        })
    }

    pub fn verify(
        &self,
        proof: &AggProof,
        statement: &AggregateStatement,
    ) -> Result<(), AggregateError> {
        if statement.choices() != self.choices
            || statement.initial.tally.len() != self.choices as usize
        {
            return Err(AggregateError::Verify(
                "statement has another choice count".into(),
            ));
        }
        self.verifier
            .verify(proof, &statement.to_fields())
            .map_err(|e| AggregateError::Verify(format!("{e:?}")))
    }

    pub fn choices(&self) -> u32 {
        self.choices
    }

    /// The underlying circuit verifier (the merge layer takes it as a child authority).
    pub fn circuit_verifier(&self) -> &CircuitVerifier<AggConfig> {
        &self.verifier
    }

    pub fn from_circuit_verifier(verifier: CircuitVerifier<AggConfig>, choices: u32) -> Self {
        Self { verifier, choices }
    }
}

/// A valid ballot proof for a random voter on a random path of `tree_depth` levels (only the
/// proof's shape matters, so the siblings are random digests).
fn throwaway_ballot(tree_depth: usize, choices: u32) -> Result<Proof, AggregateError> {
    let prove_err = |e: crate::CircuitError| AggregateError::Prove(e.to_string());
    let secret = Secret::random().map_err(|_| AggregateError::Prove("randomness".into()))?;
    let election_id =
        ElectionId::random().map_err(|_| AggregateError::Prove("randomness".into()))?;
    let siblings = (0..tree_depth)
        .map(|_| {
            Secret::random()
                .map(|s| s.commitment(&election_id).0)
                .map_err(|_| AggregateError::Prove("randomness".into()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let path = MerklePath {
        siblings,
        bits: vec![false; tree_depth],
    };
    let root = root_from_path(&secret.commitment(&election_id).0, &path)
        .ok_or_else(|| AggregateError::Prove("throwaway path".into()))?;
    crate::stark::prove_ballot(&crate::stark::BallotInput {
        secret: &secret,
        election_id: &election_id,
        path: &path,
        voting_root: root,
        vote: Vote(0),
        choices,
    })
    .map(|(proof, _)| proof)
    .map_err(prove_err)
}

pub fn serialize_agg(proof: &AggProof) -> Vec<u8> {
    postcard::to_allocvec(proof).expect("aggregate proof serialization does not fail")
}

pub fn deserialize_agg(bytes: &[u8]) -> Option<AggProof> {
    postcard::from_bytes(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zkv_core::derive::receipt_leaf;

    /// The in-circuit Poseidon2 gadget agrees with `zkv_core`'s receipt leaf and node hash.
    #[test]
    fn in_circuit_poseidon2_matches_native() {
        assert!(
            run_hash_circuit(2, 2).is_ok(),
            "in-circuit hash differs from native"
        );
        // The check has teeth.
        assert!(run_hash_circuit(2, 1).is_err());
    }

    /// Hashes `vote` in-circuit and compares with the native hash of `expected_vote`.
    fn run_hash_circuit(vote: u32, expected_vote: u32) -> Result<(), String> {
        let e = ElectionId::random().unwrap();
        let nf = Secret::random().unwrap().nullifier(&e);
        let other = Secret::random().unwrap().commitment(&e).0;

        let mut b = CircuitBuilder::<Challenge>::new();
        enable_circuit_ops(&mut b);
        let pi: Vec<ExprId> = (0..DIGEST_LEN * 2 + 1).map(|_| b.public_input()).collect();
        let base: Vec<ExprId> = pi.iter().map(|&t| base_value(&mut b, t).unwrap()).collect();
        let zero = b.define_const(Challenge::ZERO);
        let tag = b.define_const(Challenge::from(Domain::Receipt.tag()));
        let leaf =
            receipt_leaf_in_circuit(&mut b, &base[..DIGEST_LEN], base[2 * DIGEST_LEN], zero, tag)
                .unwrap();
        let node = compress_in_circuit(&mut b, &leaf, &base[DIGEST_LEN..2 * DIGEST_LEN]).unwrap();
        let expected_leaf = receipt_leaf(&nf, Vote(expected_vote));
        let expected_node = compress(&expected_leaf, &other);
        for j in 0..DIGEST_LEN {
            let c = b.define_const(Challenge::from(expected_node.0[j]));
            b.connect(node[j], c);
            let c = b.define_const(Challenge::from(expected_leaf.0[j]));
            b.connect(leaf[j], c);
        }
        let circuit = b.build().unwrap();

        let mut inputs: Vec<Challenge> =
            nf.0.0
                .iter()
                .chain(&other.0)
                .map(|&x| Challenge::from(x))
                .collect();
        inputs.push(Challenge::from_u32(vote));
        let mut runner = circuit.runner();
        runner.set_public_inputs(&inputs).unwrap();
        runner.run().map(|_| ()).map_err(|e| format!("{e:?}"))
    }

    #[test]
    fn indicator_weights_select_one_choice() {
        for n in [2u32, 3, 4, 7] {
            let w = indicator_weights(n);
            for v in 0..n {
                for c in 0..n {
                    let ind = (0..n)
                        .filter(|&j| j != c)
                        .map(|j| F::from_u32(v) - F::from_u32(j))
                        .product::<F>()
                        * w[c as usize];
                    assert_eq!(ind, F::from_bool(v == c), "n {n} v {v} c {c}");
                }
            }
        }
    }

    #[test]
    fn statement_round_trips_and_layout() {
        let shape = ElectionShape {
            voting_root: Secret::random()
                .unwrap()
                .commitment(&ElectionId::random().unwrap())
                .0,
            election_id: ElectionId::random().unwrap(),
            tree_depth: 3,
            choices: 4,
        };
        let e = shape.election_id;
        let entries: Vec<_> = (0..3u8)
            .map(|i| {
                (
                    Secret::from_bytes([i; 32]).nullifier(&e),
                    Vote(u32::from(i)),
                )
            })
            .collect();
        let st = AggregateStatement::for_single_group(&shape, &entries, 4).unwrap();
        assert_eq!(st.layout().len(), 2 * (25 + 4) + 1);
        assert_eq!(st.to_fields().len(), st.layout().len());
        assert_eq!(
            AggregateStatement::from_u32s(&st.to_u32s()),
            Some(st.clone())
        );
        assert_eq!(st.tally(), vec![1, 1, 1, 0]);
        assert_eq!(st.check_election(&shape), Ok(()));
        let mut v = st.to_u32s();
        v.pop();
        assert_eq!(AggregateStatement::from_u32s(&v), None);
        let mut v = st.to_u32s();
        v[0] = F::ORDER_U32;
        assert_eq!(AggregateStatement::from_u32s(&v), None);
        // A vote outside the tally is an error, not a panic.
        let bad = [(entries[0].0, Vote(9))];
        assert!(AggregateStatement::for_single_group(&shape, &bad, 2).is_err());
    }
}
