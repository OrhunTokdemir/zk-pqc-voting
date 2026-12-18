// SPDX-License-Identifier: MIT OR Apache-2.0

//! The **BabyBear⁸ profile's** voter proofs (docs/decisions.md, "Faz 11b"; docs/proof-profiles.md): the same
//! circuits as the BabyBear⁴ profile ([`crate::ballot`], [`crate::permit`]) over the wide hash suite (width-32
//! Poseidon2, 15-element digests), proven with zero-knowledge (hiding) FRI over BabyBear⁸.
//!
//! Parameters, all decided by the project owner with their soundness computed by Plonky3's `p3-security`
//! ([`crate::security::BABYBEAR8`]):
//!
//! | | value |
//! |---|---|
//! | challenge field | BabyBear⁸ (~2^247.3) |
//! | FRI | blowup 8, 76 queries, 16-bit query grinding, no batch grinding, folding arity 8 |
//! | proven soundness | 129.8 bits (headline), conjectured 225.3 (secondary) |
//! | random codewords | 8 (at least the extension degree) |
//! | Merkle salt | 5 elements per leaf (~154.5 bits; Plonky3: salt × element size ≥ target) |
//!
//! There is no aggregation: every ballot proof is verified on its own, natively, by the count and by every
//! independent verifier. So the STARK's inner layer (the Merkle commitments, their leaf hash, and the
//! Fiat–Shamir challenger) need not be circuit-friendly. Three inner layers are built here from one macro to
//! be measured against each other ([`poseidon2`], [`sha256`], [`blake3`]); the one the owner chooses stays,
//! the others go. Everything is hash-based: no elliptic-curve or factoring assumption.

use p3_challenger::CanObserve;
use p3_field::PrimeCharacteristicRing;
use p3_fri::FriParameters;
use rand::SeedableRng;
use rand::rngs::StdRng;
use zkv_core::derive::Secret;
use zkv_core::derive::wide::{Commitment, Nullifier};
use zkv_core::election::{ElectionId, Vote};
use zkv_core::field::{F, WIDE_DIGEST_LEN, WideDigest};
use zkv_core::merkle::MerklePath;
use zkv_core::poseidon2::EXT_LEN;

use crate::CircuitError;
use crate::ballot::{BallotAirWide, BallotWitness, Pv as BallotPv};
use crate::permit::{PermitAirWide, PermitWitness, Pv as PermitPv};
use crate::stark::{SURVEY_DST, SurveyAnswer};

/// Extension degree of the challenge field.
pub const EXTENSION_DEGREE: usize = 8;
/// The challenge field, BabyBear⁸.
pub type Challenge = p3_field::extension::BinomialExtensionField<F, EXTENSION_DEGREE>;
/// Random codewords mixed into the committed traces (at least the extension degree).
pub const NUM_RANDOM_CODEWORDS: usize = 8;
/// Salt elements per leaf of the hiding Merkle commitments: 5 × ~30.9 = ~154.5 bits.
pub const SALT_ELEMS: usize = 5;
/// FRI queries: the fewest with at least two bits of proven soundness above 128 (`crate::security`).
pub const NUM_QUERIES: usize = 76;
/// Merkle cap height of every commitment (0 = a single root).
const CAP_HEIGHT: usize = 0;

const _: () = assert!(NUM_RANDOM_CODEWORDS >= EXTENSION_DEGREE);
// The hiding PCS needs a trace of at least 2 · (queries + 4 · opening points) rows.
const _: () = assert!(2 * (NUM_QUERIES + 4 * 2) <= crate::rows::TRACE_ROWS);

/// Largest BabyBear⁸ proof the services accept (bytes). Measured proofs are given in docs/METRICS.md.
pub const MAX_PROOF_BYTES: usize = 1024 * 1024;

/// FRI parameters of the profile (docs/decisions.md, "Faz 11b", "FRI parametreleri").
pub fn fri_params<M>(mmcs: M) -> FriParameters<M> {
    FriParameters {
        log_blowup: 3,
        log_final_poly_len: 0,
        max_log_arity: 3,
        num_queries: NUM_QUERIES,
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

// --- Statements ----------------------------------------------------------------------------------------

/// Public values of a permit proof: `[eligibility root 15, election id 7, C_e 15]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PermitPublic {
    pub eligibility_root: WideDigest,
    pub election_id: ElectionId,
    pub commitment: Commitment,
}

impl PermitPublic {
    pub fn to_fields(&self) -> Vec<F> {
        let mut v = Vec::with_capacity(PermitPv::new(WIDE_DIGEST_LEN).len);
        v.extend_from_slice(&self.eligibility_root.0);
        v.extend_from_slice(self.election_id.elements());
        v.extend_from_slice(&self.commitment.0.0);
        v
    }
}

/// Public values of a ballot proof: `[voting root 15, election id 7, N_e 15, vote 1]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BallotPublic {
    pub voting_root: WideDigest,
    pub election_id: ElectionId,
    pub nullifier: Nullifier,
    pub vote: Vote,
}

impl BallotPublic {
    pub fn to_fields(&self) -> Vec<F> {
        let mut v = Vec::with_capacity(BallotPv::new(WIDE_DIGEST_LEN).len);
        v.extend_from_slice(&self.voting_root.0);
        v.extend_from_slice(self.election_id.elements());
        v.extend_from_slice(&self.nullifier.0.0);
        v.push(F::from_u32(self.vote.0));
        v
    }
}

/// A survey answer's statement: this N_e's owner, under this voting root, gives this answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurveyPublic {
    pub voting_root: WideDigest,
    pub election_id: ElectionId,
    pub nullifier: Nullifier,
    pub answer: SurveyAnswer,
}

impl SurveyPublic {
    /// The ballot circuit's statement, with vote 0 (the survey proves who answers, not how they voted).
    fn ballot(&self) -> BallotPublic {
        BallotPublic {
            voting_root: self.voting_root,
            election_id: self.election_id,
            nullifier: self.nullifier,
            vote: Vote(0),
        }
    }
}

/// What a voter device has for proof 1.
pub struct PermitInput<'a> {
    pub secret: &'a Secret,
    pub election_id: &'a ElectionId,
    /// Path of the wide eligibility leaf in the eligibility tree.
    pub path: &'a MerklePath<WideDigest>,
    pub eligibility_root: WideDigest,
}

/// What a voter device has for proof 2.
pub struct BallotInput<'a> {
    pub secret: &'a Secret,
    pub election_id: &'a ElectionId,
    /// Path of the wide C_e in the voting tree.
    pub path: &'a MerklePath<WideDigest>,
    pub voting_root: WideDigest,
    pub vote: Vote,
    /// Valid votes: candidates, plus one for the blank vote.
    pub choices: u32,
}

/// What a voter device has for a survey answer.
pub struct SurveyInput<'a> {
    pub secret: &'a Secret,
    pub election_id: &'a ElectionId,
    pub path: &'a MerklePath<WideDigest>,
    pub voting_root: WideDigest,
    pub choices: u32,
    pub answer: SurveyAnswer,
}

// --- Inner layers -----------------------------------------------------------------------------------------

/// One inner layer: its types, then the whole configuration and the prove/verify functions over them.
/// Every generated module has the same items, so a test or a measurement runs the same code on each.
macro_rules! inner_layer {
    (
        $(#[$doc:meta])*
        $module:ident,
        types { $($types:item)* },
        val_mmcs: |$rng:ident| $val_mmcs:expr,
        challenger: $challenger:expr $(,)?
    ) => {
        $(#[$doc])*
        pub mod $module {
            use p3_commit::ExtensionMmcs;
            use p3_dft::Radix2DitParallel;
            use p3_fri::HidingFriPcs;
            use p3_uni_stark::{StarkConfig, prove, verify};

            use super::*;

            $($types)*

            pub(crate) type ChallengeMmcs = ExtensionMmcs<F, Challenge, ValMmcs>;
            type Dft = Radix2DitParallel<F>;
            pub(crate) type Pcs = HidingFriPcs<F, Dft, ValMmcs, ChallengeMmcs, StdRng>;
            /// The STARK configuration.
            pub type Config = StarkConfig<Pcs, Challenge, Challenger>;
            /// A proof of this profile with this inner layer.
            pub type Proof = p3_uni_stark::Proof<Config>;

            fn val_mmcs($rng: StdRng) -> ValMmcs {
                $val_mmcs
            }

            /// The Fiat–Shamir transcript of the voter proofs starts empty.
            fn fresh_challenger() -> Challenger {
                $challenger
            }

            fn build_config(trace: StdRng, fri: StdRng, codewords: StdRng, start: Challenger) -> Config {
                let params = fri_params(ChallengeMmcs::new(val_mmcs(fri)));
                let pcs = Pcs::new(
                    Dft::default(),
                    val_mmcs(trace),
                    params,
                    NUM_RANDOM_CODEWORDS,
                    codewords,
                );
                Config::new(pcs, start)
            }

            /// Config for proving: salts and masks from fresh OS randomness, one generator each for the
            /// trace commitments, the FRI commitments and the random codewords.
            pub fn prover_config() -> Result<Config, CircuitError> {
                Ok(build_config(os_rng()?, os_rng()?, os_rng()?, fresh_challenger()))
            }

            /// Config for verifying. A verifier never commits, so its generators are never drawn from.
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

            /// The transcript's start for a survey answer: every byte of [`SURVEY_DST`], then the answer.
            fn survey_challenger(answer: SurveyAnswer) -> Challenger {
                let mut challenger = fresh_challenger();
                for &b in SURVEY_DST {
                    challenger.observe(F::from_u32(u32::from(b)));
                }
                challenger.observe(F::from_u32(answer.code()));
                challenger
            }

            /// Proof 1. The statement is computed from the witness.
            pub fn prove_permit(input: &PermitInput<'_>) -> Result<(Proof, PermitPublic), CircuitError> {
                let air = PermitAirWide::new(input.path.depth())?;
                let secret = input.secret.field();
                let public = PermitPublic {
                    eligibility_root: input.eligibility_root,
                    election_id: *input.election_id,
                    commitment: input.secret.commitment_wide(input.election_id),
                };
                let trace = air.generate_trace(
                    &PermitWitness { secret: &secret, path: input.path },
                    input.election_id,
                )?;
                let proof = prove(&prover_config()?, &air, trace, &public.to_fields())
                    .map_err(|e| CircuitError::Prove(format!("{e:?}")))?;
                Ok((proof, public))
            }

            /// Verify proof 1 for an eligibility tree of `depth` levels.
            pub fn verify_permit(proof: &Proof, public: &PermitPublic, depth: usize) -> Result<(), CircuitError> {
                let air = PermitAirWide::new(depth)?;
                verify(&verifier_config(), &air, proof, &public.to_fields())
                    .map_err(|e| CircuitError::Verify(format!("{e:?}")))
            }

            /// Proof 2. A vote outside `0..choices` is refused before proving.
            pub fn prove_ballot(input: &BallotInput<'_>) -> Result<(Proof, BallotPublic), CircuitError> {
                let air = BallotAirWide::new(input.path.depth(), input.choices)?;
                if input.vote.0 >= input.choices {
                    return Err(CircuitError::Vote(input.vote.0));
                }
                let secret = input.secret.field();
                let public = BallotPublic {
                    voting_root: input.voting_root,
                    election_id: *input.election_id,
                    nullifier: input.secret.nullifier_wide(input.election_id),
                    vote: input.vote,
                };
                let trace = air.generate_trace(
                    &BallotWitness { secret: &secret, path: input.path },
                    input.election_id,
                )?;
                let proof = prove(&prover_config()?, &air, trace, &public.to_fields())
                    .map_err(|e| CircuitError::Prove(format!("{e:?}")))?;
                Ok((proof, public))
            }

            /// Verify proof 2 for a voting tree of `depth` levels and `choices` valid votes.
            pub fn verify_ballot(
                proof: &Proof,
                public: &BallotPublic,
                depth: usize,
                choices: u32,
            ) -> Result<(), CircuitError> {
                let air = BallotAirWide::new(depth, choices)?;
                // Checked natively too: `to_fields` reduces a vote ≥ p modulo p.
                if public.vote.0 >= choices {
                    return Err(CircuitError::Vote(public.vote.0));
                }
                verify(&verifier_config(), &air, proof, &public.to_fields())
                    .map_err(|e| CircuitError::Verify(format!("{e:?}")))
            }

            /// A survey proof: the ballot circuit, proven again with the answer bound into the transcript.
            pub fn prove_survey(input: &SurveyInput<'_>) -> Result<(Proof, SurveyPublic), CircuitError> {
                let air = BallotAirWide::new(input.path.depth(), input.choices)?;
                let public = SurveyPublic {
                    voting_root: input.voting_root,
                    election_id: *input.election_id,
                    nullifier: input.secret.nullifier_wide(input.election_id),
                    answer: input.answer,
                };
                let trace = air.generate_trace(
                    &BallotWitness { secret: &input.secret.field(), path: input.path },
                    input.election_id,
                )?;
                let config = build_config(os_rng()?, os_rng()?, os_rng()?, survey_challenger(input.answer));
                let proof = prove(&config, &air, trace, &public.ballot().to_fields())
                    .map_err(|e| CircuitError::Prove(format!("{e:?}")))?;
                Ok((proof, public))
            }

            /// Verify a survey proof.
            pub fn verify_survey(
                proof: &Proof,
                public: &SurveyPublic,
                depth: usize,
                choices: u32,
            ) -> Result<(), CircuitError> {
                let air = BallotAirWide::new(depth, choices)?;
                let config = fixed_config(survey_challenger(public.answer));
                verify(&config, &air, proof, &public.ballot().to_fields())
                    .map_err(|e| CircuitError::Verify(format!("{e:?}")))
            }

            /// Proof bytes (postcard).
            pub fn serialize(proof: &Proof) -> Vec<u8> {
                postcard::to_allocvec(proof).expect("proof serialization does not fail")
            }

            /// The proof these bytes encode, if they are exactly its canonical encoding: at most
            /// [`MAX_PROOF_BYTES`], decodable, and re-encoding gives the same bytes. A decoded proof can
            /// still be invalid: verify it.
            pub fn decode_canonical(bytes: &[u8]) -> Option<Proof> {
                if bytes.len() > MAX_PROOF_BYTES {
                    return None;
                }
                postcard::from_bytes::<Proof>(bytes)
                    .ok()
                    .filter(|p| serialize(p) == bytes)
            }
        }
    };
}

inner_layer!(
    /// Inner layer of width-32 Poseidon2: sponge of rate 16 and capacity 16 (~247 bits), 16-element Merkle
    /// digests, a duplex challenger of the same permutation. No new dependency; the transcript and the
    /// application hashes share the permutation.
    poseidon2,
    types {
        use p3_baby_bear::Poseidon2BabyBear;
        use p3_challenger::DuplexChallenger;
        use p3_field::Field;
        use p3_merkle_tree::MerkleTreeHidingMmcs;
        use p3_symmetric::{PaddingFreeSponge, TruncatedPermutation};
        use zkv_core::poseidon2_wide::perm;

        type Perm = Poseidon2BabyBear<32>;
        pub(crate) type Hash = PaddingFreeSponge<Perm, 32, 16, 16>;
        pub(crate) type Compress = TruncatedPermutation<Perm, 2, 16, 32>;
        pub(crate) type ValMmcs = MerkleTreeHidingMmcs<
            <F as Field>::Packing,
            <F as Field>::Packing,
            Hash,
            Compress,
            StdRng,
            2,
            16,
            SALT_ELEMS,
        >;
        /// Fiat–Shamir challenger: a duplex sponge of the width-32 permutation (rate 16).
        pub type Challenger = DuplexChallenger<F, Perm, 32, 16>;
    },
    val_mmcs: |rng| ValMmcs::new(
        Hash::new(perm().clone()),
        Compress::new(perm().clone()),
        CAP_HEIGHT,
        rng,
    ),
    challenger: Challenger::new(perm().clone()),
);

inner_layer!(
    /// Inner layer of SHA-256 (FIPS 180-4; `p3-sha256`): field elements serialized as bytes, Merkle nodes
    /// SHA-256(left ‖ right), a hash challenger over the transcript's bytes. 256-bit output: 128-bit
    /// collision resistance, the profile's ceiling.
    sha256,
    types {
        use p3_challenger::{HashChallenger, SerializingChallenger32};
        use p3_merkle_tree::MerkleTreeHidingMmcs;
        use p3_sha256::Sha256;
        use p3_symmetric::{CompressionFunctionFromHasher, SerializingHasher};

        pub(crate) type Hash = SerializingHasher<Sha256>;
        pub(crate) type Compress = CompressionFunctionFromHasher<Sha256, 2, 32>;
        pub(crate) type ValMmcs =
            MerkleTreeHidingMmcs<F, u8, Hash, Compress, StdRng, 2, 32, SALT_ELEMS>;
        /// Fiat–Shamir challenger: SHA-256 over the transcript's bytes.
        pub type Challenger = SerializingChallenger32<F, HashChallenger<u8, Sha256, 32>>;
    },
    val_mmcs: |rng| ValMmcs::new(
        Hash::new(Sha256),
        Compress::new(Sha256),
        CAP_HEIGHT,
        rng,
    ),
    challenger: Challenger::from_hasher(Vec::new(), Sha256),
);

inner_layer!(
    /// Inner layer of BLAKE3 (`p3-blake3`): as [`sha256`], with BLAKE3's 256-bit output.
    blake3,
    types {
        use p3_blake3::Blake3;
        use p3_challenger::{HashChallenger, SerializingChallenger32};
        use p3_merkle_tree::MerkleTreeHidingMmcs;
        use p3_symmetric::{CompressionFunctionFromHasher, SerializingHasher};

        pub(crate) type Hash = SerializingHasher<Blake3>;
        pub(crate) type Compress = CompressionFunctionFromHasher<Blake3, 2, 32>;
        pub(crate) type ValMmcs =
            MerkleTreeHidingMmcs<F, u8, Hash, Compress, StdRng, 2, 32, SALT_ELEMS>;
        /// Fiat–Shamir challenger: BLAKE3 over the transcript's bytes.
        pub type Challenger = SerializingChallenger32<F, HashChallenger<u8, Blake3, 32>>;
    },
    val_mmcs: |rng| ValMmcs::new(
        Hash::new(Blake3),
        Compress::new(Blake3),
        CAP_HEIGHT,
        rng,
    ),
    challenger: Challenger::from_hasher(Vec::new(), Blake3),
);

/// Number of elements of the election id in the public values (shared layout check).
const _: () = assert!(EXT_LEN == 7);
