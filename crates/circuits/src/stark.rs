// SPDX-License-Identifier: MIT OR Apache-2.0

//! Zero-knowledge STARK configuration of the two voter proofs (Plonky3 uni-stark with hiding FRI),
//! and prove/verify helpers (adapted from `plonky3-test-with-wasm@90ee868`, `stark.rs`).
//!
//! Parameters are the source's, unchanged (docs/decisions.md): BabyBear⁴ challenges, blowup 8,
//! 38 queries, 16-bit query grinding, folding arity 8, 4 random codewords, salted Merkle commitments
//! with 4 salt elements. Their soundness is in [`crate::security`]. Everything is hash-based
//! (Poseidon2 over BabyBear): no elliptic-curve or factoring assumption.
//!
//! With the `aggregation` feature, [`Config`] also carries what the recursive verifier needs
//! (`crate::aggregate`). Without it (the wasm build) no recursion code is compiled.

use p3_baby_bear::Poseidon2BabyBear;
use p3_challenger::{CanObserve, DuplexChallenger};
use p3_commit::ExtensionMmcs;
use p3_dft::Radix2DitParallel;
use p3_field::extension::BinomialExtensionField;
use p3_field::{Field, PrimeCharacteristicRing};
use p3_fri::{FriParameters, HidingFriPcs};
use p3_merkle_tree::MerkleTreeHidingMmcs;
use p3_symmetric::{PaddingFreeSponge, TruncatedPermutation};
use p3_uni_stark::{StarkConfig, StarkGenericConfig, prove, verify};
use rand::SeedableRng;
use rand::rngs::StdRng;
use zkv_core::derive::Secret;
use zkv_core::election::{ElectionId, Vote};
use zkv_core::field::F;
use zkv_core::merkle::MerklePath;
use zkv_core::poseidon2::perm;

use crate::CircuitError;
use crate::ballot::{BallotAir, BallotPublic, BallotWitness};
use crate::permit::{PermitAir, PermitPublic, PermitWitness};
use crate::rows::check_height;

/// Extension degree of the challenge field.
pub const EXTENSION_DEGREE: usize = 4;

type Perm = Poseidon2BabyBear<16>;
pub(crate) type Hash = PaddingFreeSponge<Perm, 16, 8, 8>;
pub(crate) type Compress = TruncatedPermutation<Perm, 2, 8, 16>;
/// Salted (hiding) Merkle commitments: 4 salt elements per leaf.
pub(crate) type ValMmcs = MerkleTreeHidingMmcs<
    <F as Field>::Packing,
    <F as Field>::Packing,
    Hash,
    Compress,
    StdRng,
    2,
    8,
    4,
>;
/// Unsalted twin of `ValMmcs`, used only to rebuild Merkle paths for the recursive verifier.
#[cfg(feature = "aggregation")]
pub(crate) type PlainMmcs = p3_merkle_tree::MerkleTreeMmcs<
    <F as Field>::Packing,
    <F as Field>::Packing,
    Hash,
    Compress,
    2,
    8,
>;
pub type Challenge = BinomialExtensionField<F, EXTENSION_DEGREE>;
pub(crate) type ChallengeMmcs = ExtensionMmcs<F, Challenge, ValMmcs>;
pub(crate) type Challenger = DuplexChallenger<F, Perm, 16, 8>;
type Dft = Radix2DitParallel<F>;
pub(crate) type Pcs = HidingFriPcs<F, Dft, ValMmcs, ChallengeMmcs, StdRng>;
type Inner = StarkConfig<Pcs, Challenge, Challenger>;
pub type Proof = p3_uni_stark::Proof<Config>;

/// Random codewords mixed into the committed traces (at least the extension degree).
pub const NUM_RANDOM_CODEWORDS: usize = 4;
/// Merkle cap height of every commitment (0 = a single root).
const CAP_HEIGHT: usize = 0;

const _: () = assert!(NUM_RANDOM_CODEWORDS >= EXTENSION_DEGREE);

/// FRI parameters (source values). Few queries and few folding rounds keep the recursive verifier
/// small; batch grinding stays off because the recursive verifier does not support it.
pub fn fri_params<M>(mmcs: M) -> FriParameters<M> {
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

fn os_rng() -> Result<StdRng, CircuitError> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|_| CircuitError::Rng)?;
    Ok(StdRng::from_seed(seed))
}

pub(crate) fn hiding_mmcs(rng: StdRng) -> ValMmcs {
    ValMmcs::new(
        Hash::new(perm().clone()),
        Compress::new(perm().clone()),
        CAP_HEIGHT,
        rng,
    )
}

#[cfg(feature = "aggregation")]
pub(crate) fn plain_mmcs() -> PlainMmcs {
    PlainMmcs::new(
        Hash::new(perm().clone()),
        Compress::new(perm().clone()),
        CAP_HEIGHT,
    )
}

/// STARK config, plus (with `aggregation`) the FRI parameters the recursive verifier needs.
#[derive(Clone)]
pub struct Config {
    inner: Inner,
    #[cfg(feature = "aggregation")]
    pub(crate) recursion: crate::aggregate::LeafRecursionParams,
}

impl StarkGenericConfig for Config {
    type Pcs = Pcs;
    type Challenge = Challenge;
    type Challenger = Challenger;

    fn pcs(&self) -> &Self::Pcs {
        self.inner.pcs()
    }

    fn initialise_challenger(&self) -> Self::Challenger {
        self.inner.initialise_challenger()
    }
}

fn build_config(trace: StdRng, fri: StdRng, codewords: StdRng, start: Challenger) -> Config {
    let params = fri_params(ChallengeMmcs::new(hiding_mmcs(fri)));
    #[cfg(feature = "aggregation")]
    let recursion = crate::aggregate::LeafRecursionParams::new(&params);
    let pcs = Pcs::new(
        Dft::default(),
        hiding_mmcs(trace),
        params,
        NUM_RANDOM_CODEWORDS,
        codewords,
    );
    Config {
        inner: Inner::new(pcs, start),
        #[cfg(feature = "aggregation")]
        recursion,
    }
}

/// Config for proving. Salts and masks come from fresh OS randomness (the browser's
/// `crypto.getRandomValues` in wasm): predictable seeds would let an observer strip the masks and
/// break zero knowledge. Trace commitments, FRI commitments and random codewords get their own RNG.
pub fn prover_config() -> Result<Config, CircuitError> {
    Ok(build_config(
        os_rng()?,
        os_rng()?,
        os_rng()?,
        fresh_challenger(),
    ))
}

/// Config for verifying. A verifier never commits, so its RNGs are never drawn from; fixed seeds
/// keep verification free of any randomness source.
pub fn verifier_config() -> Config {
    fixed_config(fresh_challenger())
}

fn fixed_config(start: Challenger) -> Config {
    build_config(
        StdRng::seed_from_u64(0),
        StdRng::seed_from_u64(0),
        StdRng::seed_from_u64(0),
        start,
    )
}

/// The Fiat–Shamir transcript of the two voter proofs starts empty.
fn fresh_challenger() -> Challenger {
    Challenger::new(perm().clone())
}

/// What a voter device has for proof 1.
pub struct PermitInput<'a> {
    pub secret: &'a Secret,
    pub election_id: &'a ElectionId,
    /// Path of `H(K ‖ election_id ‖ ELIGIBILITY)` in the eligibility tree.
    pub path: &'a MerklePath,
    pub eligibility_root: zkv_core::field::Digest,
}

/// Proof 1. The statement is computed from the witness; the proof only verifies if the leaf really
/// sits under `eligibility_root`.
pub fn prove_permit(input: &PermitInput<'_>) -> Result<(Proof, PermitPublic), CircuitError> {
    let air = PermitAir::new(input.path.depth())?;
    let secret = input.secret.field();
    let public = PermitPublic {
        eligibility_root: input.eligibility_root,
        election_id: *input.election_id,
        commitment: input.secret.commitment(input.election_id),
    };
    let trace = air.generate_trace(
        &PermitWitness {
            secret: &secret,
            path: input.path,
        },
        input.election_id,
    )?;
    let proof = prove(&prover_config()?, &air, trace, &public.to_fields())
        .map_err(|e| CircuitError::Prove(format!("{e:?}")))?;
    Ok((proof, public))
}

/// Verify proof 1 for an eligibility tree of `depth` levels (the manifest's depth).
pub fn verify_permit(
    proof: &Proof,
    public: &PermitPublic,
    depth: usize,
) -> Result<(), CircuitError> {
    check_height(proof.degree_bits)?;
    let air = PermitAir::new(depth)?;
    verify(&verifier_config(), &air, proof, &public.to_fields())
        .map_err(|e| CircuitError::Verify(format!("{e:?}")))
}

/// What a voter device has for proof 2.
pub struct BallotInput<'a> {
    pub secret: &'a Secret,
    pub election_id: &'a ElectionId,
    /// Path of C_e in the voting tree.
    pub path: &'a MerklePath,
    pub voting_root: zkv_core::field::Digest,
    pub vote: Vote,
    /// Valid votes: candidates, plus one for the blank vote (`Manifest::choice_count`).
    pub choices: u32,
}

/// Proof 2. A vote outside `0..choices` is refused before proving.
pub fn prove_ballot(input: &BallotInput<'_>) -> Result<(Proof, BallotPublic), CircuitError> {
    let air = BallotAir::new(input.path.depth(), input.choices)?;
    if input.vote.0 >= input.choices {
        return Err(CircuitError::Vote(input.vote.0));
    }
    let secret = input.secret.field();
    let public = BallotPublic {
        voting_root: input.voting_root,
        election_id: *input.election_id,
        nullifier: input.secret.nullifier(input.election_id),
        vote: input.vote,
    };
    let trace = air.generate_trace(
        &BallotWitness {
            secret: &secret,
            path: input.path,
        },
        input.election_id,
    )?;
    let proof = prove(&prover_config()?, &air, trace, &public.to_fields())
        .map_err(|e| CircuitError::Prove(format!("{e:?}")))?;
    Ok((proof, public))
}

/// Verify proof 2 for a voting tree of `depth` levels and `choices` valid votes (from the manifest).
pub fn verify_ballot(
    proof: &Proof,
    public: &BallotPublic,
    depth: usize,
    choices: u32,
) -> Result<(), CircuitError> {
    check_height(proof.degree_bits)?;
    let air = BallotAir::new(depth, choices)?;
    // Checked natively too: `to_fields` reduces a vote ≥ p modulo p.
    if public.vote.0 >= choices {
        return Err(CircuitError::Vote(public.vote.0));
    }
    verify(&verifier_config(), &air, proof, &public.to_fields())
        .map_err(|e| CircuitError::Verify(format!("{e:?}")))
}

// --- Survey (docs/decisions.md, "Ankette başkasının adına yanıt") -------------------------------------------
//
// After the result every N_e is public, so a survey answer must show that it comes from the one who knows the
// s behind its N_e. The device proves the ballot circuit again, for the same voting root, with its answer
// bound into the proof: the Fiat–Shamir transcript starts with [`SURVEY_DST`] and the answer instead of
// empty. Every challenge of the proof depends on that start, so
// - a ballot proof (published on Arweave) is not a survey answer, and a survey proof is not a ballot;
// - a survey proof for one answer does not verify for the other;
// - without s there is no proof, as for a ballot.
// The circuit, its parameters and its soundness are the ballot proof's ([`crate::security`]). The vote in the
// statement is always 0: the survey proves who answers, not how they voted.

/// Domain-separation tag of a survey proof's transcript (the style of `zkv_core::derive::SECRET_DST`).
pub const SURVEY_DST: &[u8] = b"ZK-PQC-VOTING-V1-SURVEY";

/// A survey answer, as the transcript holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SurveyAnswer {
    /// "My ballot is counted as I cast it."
    Confirm,
    /// "It is not."
    Dispute,
}

impl SurveyAnswer {
    pub(crate) const fn code(self) -> u32 {
        match self {
            Self::Confirm => 1,
            Self::Dispute => 2,
        }
    }
}

/// The transcript's start for a survey answer: every byte of [`SURVEY_DST`], then the answer.
fn survey_challenger(answer: SurveyAnswer) -> Challenger {
    let mut challenger = fresh_challenger();
    for &b in SURVEY_DST {
        challenger.observe(F::from_u32(u32::from(b)));
    }
    challenger.observe(F::from_u32(answer.code()));
    challenger
}

/// What a voter device has for a survey answer: what it had for its ballot, and the answer.
pub struct SurveyInput<'a> {
    pub secret: &'a Secret,
    pub election_id: &'a ElectionId,
    /// Path of C_e in the voting tree.
    pub path: &'a MerklePath,
    pub voting_root: zkv_core::field::Digest,
    pub choices: u32,
    pub answer: SurveyAnswer,
}

/// What a survey proof states: this N_e's owner, under this voting root, gives this answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurveyPublic {
    pub voting_root: zkv_core::field::Digest,
    pub election_id: ElectionId,
    pub nullifier: zkv_core::derive::Nullifier,
    pub answer: SurveyAnswer,
}

impl SurveyPublic {
    /// The ballot circuit's statement, with vote 0.
    fn ballot(&self) -> BallotPublic {
        BallotPublic {
            voting_root: self.voting_root,
            election_id: self.election_id,
            nullifier: self.nullifier,
            vote: Vote(0),
        }
    }
}

/// A survey proof: the ballot circuit, proven again with the answer bound into the transcript.
pub fn prove_survey(input: &SurveyInput<'_>) -> Result<(Proof, SurveyPublic), CircuitError> {
    let air = BallotAir::new(input.path.depth(), input.choices)?;
    let public = SurveyPublic {
        voting_root: input.voting_root,
        election_id: *input.election_id,
        nullifier: input.secret.nullifier(input.election_id),
        answer: input.answer,
    };
    let trace = air.generate_trace(
        &BallotWitness {
            secret: &input.secret.field(),
            path: input.path,
        },
        input.election_id,
    )?;
    let config = build_config(
        os_rng()?,
        os_rng()?,
        os_rng()?,
        survey_challenger(input.answer),
    );
    let proof = prove(&config, &air, trace, &public.ballot().to_fields())
        .map_err(|e| CircuitError::Prove(format!("{e:?}")))?;
    Ok((proof, public))
}

/// Verify a survey proof for a voting tree of `depth` levels and `choices` valid votes (from the manifest).
pub fn verify_survey(
    proof: &Proof,
    public: &SurveyPublic,
    depth: usize,
    choices: u32,
) -> Result<(), CircuitError> {
    check_height(proof.degree_bits)?;
    let air = BallotAir::new(depth, choices)?;
    let config = fixed_config(survey_challenger(public.answer));
    verify(&config, &air, proof, &public.ballot().to_fields())
        .map_err(|e| CircuitError::Verify(format!("{e:?}")))
}

/// Proof bytes (postcard).
pub fn serialize(proof: &Proof) -> Vec<u8> {
    postcard::to_allocvec(proof).expect("proof serialization does not fail")
}

/// `None` if the bytes are not a proof. A decoded proof can still be invalid: verify it.
pub fn deserialize(bytes: &[u8]) -> Option<Proof> {
    postcard::from_bytes(bytes).ok()
}

/// Largest proof the services accept (bytes); honest proofs are ~120 KiB.
pub const MAX_PROOF_BYTES: usize = 512 * 1024;

/// The proof these bytes encode, if they are exactly its canonical encoding: at most
/// [`MAX_PROOF_BYTES`], decodable, and re-encoding gives the same bytes (no trailing bytes, no second
/// spelling of the same proof). Every service and verifier checks proof bytes through this one
/// function before [`verify_permit`] or [`verify_ballot`]. A decoded proof can still be invalid.
pub fn decode_canonical(bytes: &[u8]) -> Option<Proof> {
    if bytes.len() > MAX_PROOF_BYTES {
        return None;
    }
    deserialize(bytes).filter(|p| serialize(p) == bytes)
}
