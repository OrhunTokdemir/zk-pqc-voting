// SPDX-License-Identifier: MIT OR Apache-2.0

//! The services a voter's device talks to, in memory: e-Devlet, the voting server, the OHTTP gateway.
//!
//! Used by the native tests of the device ([`../device.rs`]) and, behind real HTTP, by the browser tests
//! (`apps/devtool/examples/voter_fixture.rs`). Every key and secret here is a **public test value** from a
//! fixed seed.
//!
//! - Answers are built from the real API types and signed with real keys; a permit or a ballot is accepted
//!   only if its proof verifies. So a device that passes here sends what the real services accept.
//! - [`Services::seen`] keeps every request as the service read it, after the OHTTP decryption: the tests
//!   look there for anything that must never leave the device.
//! - [`Fault`] makes one answer dishonest or broken.
//! - **Both proof profiles** (docs/decisions.md, "Faz 11b"): [`Services<P>`] runs one election of profile
//!   `P`; [`World`] is the BabyBear⁴ one, [`WideWorld`] the BabyBear⁸ one (wide values, BabyBear⁸ proofs,
//!   two-bucket requests). The server-side bodies of each profile come from [`Serve`].

#![allow(dead_code)] // the two users need different parts

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde::de::DeserializeOwned;
use zkv_api::edevlet::{RegisterRequest, RegisterResponse, StatusRequest, StatusResponse};
use zkv_api::images::{CandidateImage, CandidateImages};
use zkv_api::ohttp::OhttpKeysResponse;
use zkv_api::profile::{Narrow, VoterProfile, Wide};
use zkv_api::voting::{
    BallotState, CommitmentState, ElectionList, ElectionPhase, ListedElection, Publication,
    PublishedCount, SurveyAnswer, SurveyResponse,
};
use zkv_api::{API_VERSION, ApiError, ErrorCode, ImageBytes};
use zkv_circuits::voter::VoterProofs;
use zkv_core::manifest::{
    ArweaveSettings, Candidate, EthAddress, EthereumSettings, FORMAT_VERSION, ImageDigest,
    Manifest, ManifestKeys, NamedAddress, ProofProfile, Schedule, SignedManifest, SolanaAddress,
    VoterCriteria,
};
use zkv_core::merkle::MerkleTree;
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::statement::{KeyConfigBytes, OhttpKeys, PreparationEnd, RegistrationAck, Signed};
use zkv_core::{ElectionId, RegistrationKey, Secret, Vote};
use zkv_ohttp::{GatewayKey, Kem, encode_list, padding};
use zkv_pq_crypto::mldsa::{Seed, SigningKey};

/// The registration keys a device sent: both profiles' K of one s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys {
    pub narrow: RegistrationKey,
    pub wide: zkv_core::derive::wide::RegistrationKey,
}

impl Keys {
    pub fn of(secret: &Secret) -> Self {
        Self {
            narrow: secret.registration_key(),
            wide: secret.registration_key_wide(),
        }
    }
}

/// What the in-memory services do differently in the two proof profiles: the bodies and statements they
/// read and sign. [`serve!`] implements it for both, from the same text with each profile's modules.
pub trait Serve: VoterProfile + VoterProofs {
    /// The profile the test election's manifest signs.
    fn proof_profile() -> ProofProfile;
    /// The eligibility leaf of a registered voter's K, in this profile.
    fn leaf_of(keys: &Keys, election: &ElectionId) -> Self::Digest;
    fn eligibility_tree(
        election: ElectionId,
        leaves: &[Self::Digest],
        root: Self::Digest,
        signer: &SigningKey,
    ) -> Self::EligibilityTree;
    fn sign_permit(
        election: ElectionId,
        commitment: Self::Commitment,
        signer: &SigningKey,
    ) -> Signed<Self::Permit>;
    fn permit_response(permit: Signed<Self::Permit>) -> Self::PermitResponse;
    /// (election, C_e, proof) of a permit request.
    fn read_permit_request(r: &Self::PermitRequest) -> (ElectionId, Self::Commitment, &[u8]);
    /// The permit of a commitment request, and the C_e it signs.
    fn read_commitment_request(r: &Self::CommitmentRequest) -> &Signed<Self::Permit>;
    fn permitted(permit: &Self::Permit) -> Self::Commitment;
    fn commitment_response(
        commitment: Self::Commitment,
        state: CommitmentState,
    ) -> Self::CommitmentResponse;
    fn read_commitment_status(r: &Self::CommitmentStatusRequest) -> Self::Commitment;
    fn voting_tree(
        election: ElectionId,
        leaves: Vec<(Self::Commitment, Signed<Self::Permit>)>,
        root: Self::Digest,
        signer: &SigningKey,
    ) -> Self::VotingTree;
    /// (election, N_e, vote, proof) of a ballot.
    fn read_ballot_request(r: &Self::BallotRequest) -> (ElectionId, Self::Nullifier, Vote, &[u8]);
    fn read_ballot_status(r: &Self::BallotStatusRequest) -> Self::Nullifier;
    /// (election, N_e, answer, proof) of a survey answer.
    fn read_survey_request(
        r: &Self::SurveyRequest,
    ) -> (ElectionId, Self::Nullifier, SurveyAnswer, &[u8]);
    fn ballot_response(
        state: BallotState,
        receipt: Option<Signed<Self::Receipt>>,
    ) -> Self::BallotResponse;
    fn receipt(election: ElectionId, nullifier: Self::Nullifier, vote: Vote) -> Self::Receipt;
    #[allow(clippy::too_many_arguments)]
    fn result_response(
        election: ElectionId,
        tally: Vec<u32>,
        eligible: u32,
        commitments: u32,
        receipt_commitment: Self::Digest,
        signer: &SigningKey,
    ) -> Self::ResultResponse;
    fn nullifier_digest(nullifier: &Self::Nullifier) -> Self::Digest;
}

/// Implements [`Serve`] for one profile: `$bodies` holds its API bodies, `$values` its derived values and
/// `$statements` its signed statements.
macro_rules! serve {
    ($suite:ty, $profile:expr, $key:ident, $bodies:path, $values:path, $statements:path) => {
        impl Serve for $suite {
            fn proof_profile() -> ProofProfile {
                $profile
            }

            fn leaf_of(keys: &Keys, election: &ElectionId) -> Self::Digest {
                *keys.$key.eligibility_leaf(election).digest()
            }

            fn eligibility_tree(
                election: ElectionId,
                leaves: &[Self::Digest],
                root: Self::Digest,
                signer: &SigningKey,
            ) -> Self::EligibilityTree {
                use $bodies as b;
                use $statements as st;
                use $values as val;
                b::EligibilityTree {
                    v: API_VERSION,
                    root: Signed::sign(
                        st::EligibilityRoot {
                            election_id: election,
                            root,
                            leaf_count: leaves.len() as u32,
                            tree_depth: DEPTH,
                        },
                        signer,
                    )
                    .unwrap(),
                    leaves: leaves.iter().map(|d| val::EligibilityLeaf(*d)).collect(),
                }
            }

            fn sign_permit(
                election: ElectionId,
                commitment: Self::Commitment,
                signer: &SigningKey,
            ) -> Signed<Self::Permit> {
                use $statements as st;
                Signed::sign(
                    st::Permit {
                        election_id: election,
                        commitment,
                    },
                    signer,
                )
                .unwrap()
            }

            fn permit_response(permit: Signed<Self::Permit>) -> Self::PermitResponse {
                use $bodies as b;
                b::PermitResponse {
                    v: API_VERSION,
                    permit,
                }
            }

            fn read_permit_request(
                r: &Self::PermitRequest,
            ) -> (ElectionId, Self::Commitment, &[u8]) {
                (r.election_id, r.commitment, &r.proof.0)
            }

            fn read_commitment_request(r: &Self::CommitmentRequest) -> &Signed<Self::Permit> {
                &r.permit
            }

            fn permitted(permit: &Self::Permit) -> Self::Commitment {
                permit.commitment
            }

            fn commitment_response(
                commitment: Self::Commitment,
                state: CommitmentState,
            ) -> Self::CommitmentResponse {
                use $bodies as b;
                b::CommitmentResponse {
                    v: API_VERSION,
                    commitment,
                    state,
                }
            }

            fn read_commitment_status(r: &Self::CommitmentStatusRequest) -> Self::Commitment {
                r.commitment
            }

            fn voting_tree(
                election: ElectionId,
                leaves: Vec<(Self::Commitment, Signed<Self::Permit>)>,
                root: Self::Digest,
                signer: &SigningKey,
            ) -> Self::VotingTree {
                use $bodies as b;
                use $statements as st;
                b::VotingTree {
                    v: API_VERSION,
                    root: Signed::sign(
                        st::VotingRoot {
                            election_id: election,
                            root,
                            leaf_count: leaves.len() as u32,
                            tree_depth: DEPTH,
                        },
                        signer,
                    )
                    .unwrap(),
                    leaves: leaves
                        .into_iter()
                        .map(|(commitment, permit)| b::VotingLeaf { commitment, permit })
                        .collect(),
                }
            }

            fn read_ballot_request(
                r: &Self::BallotRequest,
            ) -> (ElectionId, Self::Nullifier, Vote, &[u8]) {
                (r.election_id, r.nullifier, r.vote, &r.proof.0)
            }

            fn read_ballot_status(r: &Self::BallotStatusRequest) -> Self::Nullifier {
                r.nullifier
            }

            fn read_survey_request(
                r: &Self::SurveyRequest,
            ) -> (ElectionId, Self::Nullifier, SurveyAnswer, &[u8]) {
                (r.election_id, r.nullifier, r.answer, &r.proof.0)
            }

            fn ballot_response(
                state: BallotState,
                receipt: Option<Signed<Self::Receipt>>,
            ) -> Self::BallotResponse {
                use $bodies as b;
                b::BallotResponse {
                    v: API_VERSION,
                    state,
                    receipt,
                }
            }

            fn receipt(
                election: ElectionId,
                nullifier: Self::Nullifier,
                vote: Vote,
            ) -> Self::Receipt {
                use $statements as st;
                st::Receipt::new(election, nullifier, vote)
            }

            fn result_response(
                election: ElectionId,
                tally: Vec<u32>,
                eligible: u32,
                commitments: u32,
                receipt_commitment: Self::Digest,
                signer: &SigningKey,
            ) -> Self::ResultResponse {
                use $bodies as b;
                use $statements as st;
                b::ResultResponse {
                    v: API_VERSION,
                    result: Signed::sign(
                        st::ElectionResult {
                            election_id: election,
                            valid_ballots: tally.iter().sum(),
                            tally,
                            eligible,
                            commitments,
                            receipt_commitment,
                        },
                        signer,
                    )
                    .unwrap(),
                }
            }

            fn nullifier_digest(nullifier: &Self::Nullifier) -> Self::Digest {
                *nullifier.digest()
            }
        }
    };
}

/// The BabyBear⁴ profile's bodies (two modules of the API).
mod narrow_bodies {
    pub use zkv_api::edevlet::{EligibilityTree, PermitResponse};
    pub use zkv_api::voting::{
        BallotResponse, CommitmentResponse, ResultResponse, VotingLeaf, VotingTree,
    };
}

serve!(
    Narrow,
    ProofProfile::BabyBear4 { group_size: 2 },
    narrow,
    narrow_bodies,
    zkv_core::derive,
    zkv_core::statement
);
serve!(
    Wide,
    ProofProfile::BabyBear8,
    wide,
    zkv_api::wide,
    zkv_core::derive::wide,
    zkv_core::statement::wide
);

/// The BabyBear⁴ election (the default of every earlier test and fixture).
pub type World = Services<Narrow>;
/// The BabyBear⁸ election.
pub type WideWorld = Services<Wide>;

/// The voting tree's leaves of a profile: each C_e with the e-Devlet permit it was accepted with.
type VotingLeaves<P> = Vec<(
    <P as VoterProfile>::Commitment,
    Signed<<P as VoterProfile>::Permit>,
)>;

pub const DEPTH: u8 = 3;
/// Two candidates and the blank vote.
pub const CHOICES: u32 = 3;
/// The schedule of the test election (Unix seconds). The world's phase does not follow it.
pub const CUTOFF: u64 = 1_800_000_000;
pub const IDENTITY: &str = "TEST-00001";
pub const PASSWORD: &str = "test-password-1";

/// One dishonest or broken answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fault {
    /// The list holds a manifest signed by someone else than the administration.
    ForgedManifest,
    /// The administration signed a manifest that names another e-Devlet key than the built-in one.
    ForeignEdevletKey,
    /// The administration signed a second, different manifest for the same election.
    ChangedManifest,
    /// The gateway keys are signed by someone else (a relay that put in its own key).
    ForgedOhttpKeys,
    /// The gateway keys expired.
    ExpiredOhttpKeys,
    /// e-Devlet acknowledges another K than the one sent.
    WrongAcknowledgement,
    /// The eligibility tree is signed by someone else.
    ForgedEligibilityTree,
    /// The eligibility tree lacks this voter.
    NotEligible,
    /// The permit is for another C_e.
    WrongPermit,
    /// The signed voting tree lacks the last accepted C_e.
    DroppedCommitment,
    /// The receipt is signed by someone else than the voting server.
    ForgedReceipt,
    /// The receipt is the server's, for this N_e, but for another election.
    ReceiptOfAnotherElection,
    /// Another ballot with this N_e counted: a genuine receipt with another vote.
    RivalBallot,
    /// The result is signed by someone else than the administration.
    ForgedResult,
    /// The voting server serves another picture than the one the manifest signs.
    ForgedImage,
}

impl Fault {
    pub const ALL: [Self; 15] = [
        Self::ForgedManifest,
        Self::ForeignEdevletKey,
        Self::ChangedManifest,
        Self::ForgedOhttpKeys,
        Self::ExpiredOhttpKeys,
        Self::WrongAcknowledgement,
        Self::ForgedEligibilityTree,
        Self::NotEligible,
        Self::WrongPermit,
        Self::DroppedCommitment,
        Self::ForgedReceipt,
        Self::ReceiptOfAnotherElection,
        Self::RivalBallot,
        Self::ForgedResult,
        Self::ForgedImage,
    ];

    /// The name the browser tests use (`ForgedManifest`).
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| format!("{f:?}") == name)
    }
}

/// A request as the service read it.
#[derive(Clone, Debug, Serialize)]
pub struct Seen {
    /// `edevlet` (identified), `edevlet-anon`, `voting` or `relay`.
    pub service: &'static str,
    /// It came out of an OHTTP request.
    pub through_relay: bool,
    pub method: String,
    pub path: String,
    pub body: String,
}

/// A service's answer: HTTP status and JSON body.
pub type Answer = (u16, Vec<u8>);

/// Public test keys: 1 = e-Devlet, 2 = administration, 3 = voting server, 9 = nobody in the system.
pub fn key(b: u8) -> SigningKey {
    SigningKey::from_seed(&Seed::from_bytes([b; 32])).unwrap()
}

pub fn election_id() -> ElectionId {
    ElectionId::from_bytes(&[7; 28]).unwrap()
}

/// The other voters: eligible, and with a commitment in the voting tree.
fn others() -> [Secret; 3] {
    [21u8, 22, 23].map(|b| Secret::from_bytes([b; 32]))
}

/// The first candidate's picture; the second one has none.
pub const PICTURE: &[u8] = include_bytes!("../../../api/fixtures/cat-orange.jpg");
/// A valid picture that no manifest here names.
const OTHER_PICTURE: &[u8] = include_bytes!("../../../api/fixtures/cat-yawning.png");

/// The test election's manifest (BabyBear⁴, as before the second profile).
pub fn manifest() -> Manifest {
    manifest_for(ProofProfile::BabyBear4 { group_size: 2 })
}

/// The test election's manifest with `proof_profile`.
pub fn manifest_for(proof_profile: ProofProfile) -> Manifest {
    Manifest {
        format_version: FORMAT_VERSION,
        election_id: election_id(),
        name: "Deneme oylaması".into(),
        candidates: ["Aday A", "Aday B"]
            .into_iter()
            .zip(1..)
            .map(|(name, number)| Candidate {
                number,
                name: name.into(),
                description: String::new(),
                image: (number == 1).then(|| ImageDigest::of(PICTURE)),
            })
            .collect(),
        blank_vote: true,
        voter_criteria: VoterCriteria {
            min_age: 18,
            max_age: None,
            provinces: vec![6],
        },
        schedule: Schedule {
            registration_cutoff: CUTOFF,
            preparation_start: CUTOFF,
            preparation_end: CUTOFF + 3_600,
            voting_start: CUTOFF + 7_200,
            voting_end: CUTOFF + 10_800,
        },
        tree_depth: DEPTH,
        proof_profile,
        ethereum: EthereumSettings {
            profile: EthProfile::Anvil,
            chain_id: 31_337,
            contracts: vec![NamedAddress {
                name: "proof-registry".into(),
                address: EthAddress([2; 20]),
            }],
            institution_address: EthAddress([4; 20]),
        },
        arweave: ArweaveSettings {
            profile: ArweaveProfile::Arlocal,
            publisher: SolanaAddress([7; 32]),
        },
        keys: ManifestKeys {
            e_devlet: key(1).public_key().clone(),
            admin: key(2).public_key().clone(),
            server: key(3).public_key().clone(),
        },
    }
}

fn ok(body: &impl Serialize) -> Answer {
    (200, serde_json::to_vec(body).unwrap())
}

fn refuse(code: ErrorCode) -> Answer {
    (
        code.http_status(),
        serde_json::to_vec(&ApiError::new(code, "refused")).unwrap(),
    )
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, Answer> {
    serde_json::from_slice(body).map_err(|_| refuse(ErrorCode::BadRequest))
}

/// One election of profile `P` and the services around it.
pub struct Services<P: Serve> {
    pub phase: ElectionPhase,
    pub faults: BTreeSet<Fault>,
    pub seen: Vec<Seen>,
    /// Ballots stay pending for this many answers before they are decided.
    pub slow_decisions: u32,
    /// The order to end the preparation early that the list carries, whatever it says.
    pub preparation_end: Option<Signed<PreparationEnd>>,
    edevlet: SigningKey,
    admin: SigningKey,
    server: SigningKey,
    /// Signs what a [`Fault`] forges.
    rogue: SigningKey,
    gateway: GatewayKey,
    registered: Option<Keys>,
    /// Accepted C_e of this run with their permits (the other voters' are added when the tree is built).
    commitments: BTreeMap<P::Commitment, Signed<P::Permit>>,
    /// The first valid ballot of each N_e.
    ballots: BTreeMap<P::Nullifier, Vote>,
    /// The first valid survey answer of each counted N_e.
    pub survey: BTreeMap<P::Nullifier, SurveyAnswer>,
    /// Every request that went through the relay, with the buckets its padding filled.
    pub relayed_buckets: Vec<usize>,
}

impl<P: Serve> Default for Services<P> {
    fn default() -> Self {
        Self::new()
    }
}

impl<P: Serve> Services<P> {
    pub fn new() -> Self {
        Self {
            phase: ElectionPhase::Registration,
            faults: BTreeSet::new(),
            seen: Vec::new(),
            slow_decisions: 0,
            preparation_end: None,
            edevlet: key(1),
            admin: key(2),
            server: key(3),
            rogue: key(9),
            gateway: GatewayKey::derive(Kem::XWing, &[5; 32]).unwrap(),
            registered: None,
            commitments: BTreeMap::new(),
            ballots: BTreeMap::new(),
            survey: BTreeMap::new(),
            relayed_buckets: Vec::new(),
        }
    }

    /// The manifest of this election (its profile is `P`'s).
    pub fn manifest(&self) -> Manifest {
        manifest_for(P::proof_profile())
    }

    /// The keys built into the voter application: (administration, e-Devlet), base64.
    pub fn anchors(&self) -> (String, String) {
        (
            self.admin.public_key().to_base64(),
            self.edevlet.public_key().to_base64(),
        )
    }

    fn faulty(&self, fault: Fault) -> bool {
        self.faults.contains(&fault)
    }

    /// The gateway gets a new key; requests for the old one can no longer be decrypted.
    pub fn rotate_gateway_key(&mut self, seed: u8) {
        self.gateway = GatewayKey::derive(Kem::XWing, &[seed; 32]).unwrap();
    }

    /// A ballot that another device with the same s sent first.
    pub fn rival_ballot(&mut self, nullifier: P::Nullifier, vote: Vote) {
        self.ballots.entry(nullifier).or_insert(vote);
    }

    /// K and C_e of a voter who is already registered and prepared (the fixture of the Node tests).
    pub fn add_prepared_voter(&mut self, secret: &Secret) {
        self.registered = Some(Keys::of(secret));
        let commitment = P::commitment(secret, &election_id());
        let permit = self.sign_permit(commitment);
        self.commitments.insert(commitment, permit);
    }

    fn note(
        &mut self,
        service: &'static str,
        through_relay: bool,
        method: &str,
        path: &str,
        body: &[u8],
    ) {
        self.seen.push(Seen {
            service,
            through_relay,
            method: method.to_owned(),
            path: path.to_owned(),
            body: String::from_utf8_lossy(body).into_owned(),
        });
    }

    // --- The relay and the gateway -------------------------------------------------------------------------

    /// `GET /v1/ohttp-keys`.
    pub fn ohttp_keys(&mut self) -> Answer {
        self.note("relay", false, "GET", "/v1/ohttp-keys", &[]);
        let signer = if self.faulty(Fault::ForgedOhttpKeys) {
            &self.rogue
        } else {
            &self.admin
        };
        let not_after = if self.faulty(Fault::ExpiredOhttpKeys) {
            1
        } else {
            // Far after any clock these tests run under.
            4_000_000_000
        };
        ok(&OhttpKeysResponse {
            v: API_VERSION,
            signed: Signed::sign(
                OhttpKeys {
                    key_configs: KeyConfigBytes(encode_list(&[self.gateway.config().clone()])),
                    not_after,
                },
                signer,
            )
            .unwrap(),
        })
    }

    /// `POST /v1/ohttp`: decrypts, calls the service, encrypts. `None`: the relay's 400.
    pub fn relay(&mut self, encrypted: &[u8]) -> Option<Vec<u8>> {
        if !padding::is_valid_request_len(encrypted.len()) {
            return None;
        }
        let (plain, response) = self.gateway.decapsulate(encrypted).ok()?;
        self.relayed_buckets
            .push(plain.len() / padding::REQUEST_BUCKET);
        let request = padding::decode_request(&plain).ok()?;
        let json = [("content-type".to_owned(), "application/json".to_owned())];
        let (status, body) = if request.method != "POST" || request.headers != json {
            refuse(ErrorCode::BadRequest)
        } else {
            match request.authority.as_str() {
                "voting" => self.voting(true, "POST", &request.path, &request.body),
                "edevlet" => self.edevlet_anonymous(true, "POST", &request.path, &request.body),
                _ => refuse(ErrorCode::NotFound),
            }
        };
        let padded = padding::encode_response(status, Some("application/json"), &body).unwrap();
        Some(response.encapsulate(&padded).unwrap())
    }

    // --- e-Devlet ----------------------------------------------------------------------------------------------

    /// The listener where the voter signs in.
    pub fn edevlet_identified(&mut self, method: &str, path: &str, body: &[u8]) -> Answer {
        self.note("edevlet", false, method, path, body);
        self.edevlet_answer(method, path, body)
            .unwrap_or_else(|refused| refused)
    }

    fn edevlet_answer(&mut self, method: &str, path: &str, body: &[u8]) -> Result<Answer, Answer> {
        match (method, path) {
            ("POST", "/v1/registration") => {
                let r: RegisterRequest = parse(body)?;
                if (r.identity.as_str(), r.password.expose()) != (IDENTITY, PASSWORD) {
                    return Err(refuse(ErrorCode::Unauthorized));
                }
                self.registered = Some(Keys {
                    narrow: r.registration_key,
                    wide: r.registration_key_wide,
                });
                let key = if self.faulty(Fault::WrongAcknowledgement) {
                    others()[0].registration_key()
                } else {
                    r.registration_key
                };
                Ok(ok(&RegisterResponse {
                    v: API_VERSION,
                    fingerprint: key.fingerprint(),
                    acknowledgement: Signed::sign(
                        RegistrationAck {
                            registration_key: key,
                        },
                        &self.edevlet,
                    )
                    .unwrap(),
                    acknowledgement_wide: Signed::sign(
                        zkv_core::statement::wide::RegistrationAck {
                            registration_key: r.registration_key_wide,
                        },
                        &self.edevlet,
                    )
                    .unwrap(),
                }))
            }
            ("POST", "/v1/registration/status") => {
                let r: StatusRequest = parse(body)?;
                if (r.identity.as_str(), r.password.expose()) != (IDENTITY, PASSWORD) {
                    return Err(refuse(ErrorCode::Unauthorized));
                }
                Ok(ok(&StatusResponse {
                    v: API_VERSION,
                    registration_key: self.registered.map(|k| k.narrow),
                    registration_key_wide: self.registered.map(|k| k.wide),
                    fingerprint: self.registered.map(|k| k.narrow.fingerprint()),
                }))
            }
            _ => Err(refuse(ErrorCode::NotFound)),
        }
    }

    /// The listener for requests without an identity.
    pub fn edevlet_anonymous(
        &mut self,
        through_relay: bool,
        method: &str,
        path: &str,
        body: &[u8],
    ) -> Answer {
        self.note("edevlet-anon", through_relay, method, path, body);
        let eligibility = format!("/v1/elections/{}/eligibility", election_id().to_hex());
        match (method, path) {
            ("GET", p) if p == eligibility => self.eligibility_tree(),
            ("POST", "/v1/permits") => self.permit(body).unwrap_or_else(|refused| refused),
            _ => refuse(ErrorCode::NotFound),
        }
    }

    /// The eligibility tree's leaves in this profile, sorted.
    fn eligibility_leaves(&self) -> Vec<P::Digest> {
        let mut leaves: Vec<P::Digest> = others()
            .iter()
            .map(|s| P::eligibility_leaf(s, &election_id()))
            .collect();
        if !self.faulty(Fault::NotEligible)
            && let Some(keys) = &self.registered
        {
            leaves.push(P::leaf_of(keys, &election_id()));
        }
        leaves.sort();
        leaves
    }

    fn eligibility_root(&self) -> (Vec<P::Digest>, P::Digest) {
        let leaves = self.eligibility_leaves();
        let tree = MerkleTree::build_sorted(leaves.clone(), usize::from(DEPTH)).unwrap();
        (leaves, tree.root())
    }

    fn eligibility_tree(&self) -> Answer {
        if self.phase == ElectionPhase::Registration {
            return refuse(ErrorCode::WrongPhase);
        }
        let (leaves, root) = self.eligibility_root();
        let signer = if self.faulty(Fault::ForgedEligibilityTree) {
            &self.rogue
        } else {
            &self.edevlet
        };
        ok(&P::eligibility_tree(election_id(), &leaves, root, signer))
    }

    fn sign_permit(&self, commitment: P::Commitment) -> Signed<P::Permit> {
        P::sign_permit(election_id(), commitment, &self.edevlet)
    }

    fn permit(&self, body: &[u8]) -> Result<Answer, Answer> {
        let r: P::PermitRequest = parse(body)?;
        let (election, commitment, proof) = P::read_permit_request(&r);
        if election != election_id()
            || !P::verify_permit_proof(
                proof,
                self.eligibility_root().1,
                &election,
                P::commitment_digest(&commitment),
                usize::from(DEPTH),
            )
        {
            return Err(refuse(ErrorCode::Forbidden));
        }
        let commitment = if self.faulty(Fault::WrongPermit) {
            P::commitment(&others()[0], &election_id())
        } else {
            commitment
        };
        Ok(ok(&P::permit_response(self.sign_permit(commitment))))
    }

    // --- The voting server -----------------------------------------------------------------------------------------

    pub fn voting(&mut self, through_relay: bool, method: &str, path: &str, body: &[u8]) -> Answer {
        self.note("voting", through_relay, method, path, body);
        let of = |what: &str| format!("/v1/elections/{}/{what}", election_id().to_hex());
        match (method, path) {
            ("GET", "/v1/elections") => self.elections(),
            ("GET", p) if p == of("images") => ok(&CandidateImages {
                v: API_VERSION,
                images: vec![CandidateImage {
                    number: 1,
                    data: ImageBytes(if self.faulty(Fault::ForgedImage) {
                        OTHER_PICTURE.to_vec()
                    } else {
                        PICTURE.to_vec()
                    }),
                }],
            }),
            ("GET", p) if p == of("voting-tree") => self.voting_tree(),
            ("GET", p) if p == of("result") => self.result(),
            ("GET", p) if p == of("publication") => ok(&Publication {
                v: API_VERSION,
                on_ethereum: self.phase == ElectionPhase::Final,
                items: Vec::new(),
                ballot_proofs: PublishedCount::default(),
                layer_proofs: PublishedCount::default(),
            }),
            // The voter's own requests exist only behind the relay.
            ("POST", p) if through_relay => match p {
                "/v1/commitments" => self.commitment(body),
                "/v1/commitments/status" => self.commitment_status(body),
                "/v1/ballots" => self.ballot(body),
                "/v1/ballots/status" => self.ballot_status(body),
                "/v1/survey" => self.answer_survey(body),
                _ => Err(refuse(ErrorCode::NotFound)),
            }
            .unwrap_or_else(|refused| refused),
            _ => refuse(ErrorCode::NotFound),
        }
    }

    fn elections(&self) -> Answer {
        let mut elections = Vec::new();
        let mut list = |manifest: SignedManifest| {
            elections.push(ListedElection {
                manifest,
                phase: self.phase,
                preparation_end: self.preparation_end.clone(),
            });
        };
        if self.faulty(Fault::ForgedManifest) {
            // The forger can name itself as the administration, but not sign as the real one.
            let mut m = self.manifest();
            m.keys.admin = self.rogue.public_key().clone();
            list(m.sign(&self.rogue).unwrap());
        } else if self.faulty(Fault::ForeignEdevletKey) {
            let mut m = self.manifest();
            m.keys.e_devlet = self.rogue.public_key().clone();
            list(m.sign(&self.admin).unwrap());
        } else if self.faulty(Fault::ChangedManifest) {
            let mut m = self.manifest();
            m.candidates[0].name = "Başka bir aday".into();
            list(m.sign(&self.admin).unwrap());
        } else {
            list(self.manifest().sign(&self.admin).unwrap());
        }
        ok(&ElectionList {
            v: API_VERSION,
            elections,
        })
    }

    fn commitment(&mut self, body: &[u8]) -> Result<Answer, Answer> {
        let r: P::CommitmentRequest = parse(body)?;
        if self.phase != ElectionPhase::Preparation {
            return Err(refuse(ErrorCode::WrongPhase));
        }
        let signed = P::read_commitment_request(&r);
        let permit = signed
            .verify(self.edevlet.public_key())
            .map_err(|_| refuse(ErrorCode::Forbidden))?;
        let commitment = P::permitted(permit);
        self.commitments.insert(commitment, signed.clone());
        Ok(Self::commitment_answer(commitment))
    }

    fn commitment_answer(commitment: P::Commitment) -> Answer {
        ok(&P::commitment_response(
            commitment,
            CommitmentState::Accepted,
        ))
    }

    fn commitment_status(&self, body: &[u8]) -> Result<Answer, Answer> {
        let r: P::CommitmentStatusRequest = parse(body)?;
        let commitment = P::read_commitment_status(&r);
        if self.commitments.contains_key(&commitment) {
            Ok(Self::commitment_answer(commitment))
        } else {
            Err(refuse(ErrorCode::NotFound))
        }
    }

    /// The voting tree's leaves with their permits, sorted by C_e.
    fn voting_leaves(&self) -> VotingLeaves<P> {
        let mut leaves: BTreeMap<P::Commitment, Signed<P::Permit>> = others()
            .iter()
            .map(|s| P::commitment(s, &election_id()))
            .map(|c| (c, self.sign_permit(c)))
            .collect();
        if !self.faulty(Fault::DroppedCommitment) {
            leaves.extend(self.commitments.clone());
        }
        // A tree's leaves are sorted by their digests (the order of C_e's own `Ord` is the same).
        let mut leaves: Vec<_> = leaves.into_iter().collect();
        leaves.sort_by_key(|(c, _)| P::commitment_digest(c));
        leaves
    }

    fn voting_root(&self) -> (VotingLeaves<P>, P::Digest) {
        let leaves = self.voting_leaves();
        let digests = leaves
            .iter()
            .map(|(c, _)| P::commitment_digest(c))
            .collect();
        let tree = MerkleTree::build_sorted(digests, usize::from(DEPTH)).unwrap();
        (leaves, tree.root())
    }

    fn voting_tree(&self) -> Answer {
        if matches!(
            self.phase,
            ElectionPhase::Registration | ElectionPhase::Preparation
        ) {
            return refuse(ErrorCode::WrongPhase);
        }
        let (leaves, root) = self.voting_root();
        ok(&P::voting_tree(election_id(), leaves, root, &self.admin))
    }

    fn ballot(&mut self, body: &[u8]) -> Result<Answer, Answer> {
        let r: P::BallotRequest = parse(body)?;
        let (election, nullifier, vote, proof) = P::read_ballot_request(&r);
        if self.phase != ElectionPhase::Voting {
            return Err(refuse(ErrorCode::WrongPhase));
        }
        if self.faulty(Fault::RivalBallot) {
            self.rival_ballot(nullifier, Vote((vote.0 + 1) % CHOICES));
        }
        if !self.ballots.contains_key(&nullifier) {
            if !P::verify_ballot_proof(
                proof,
                self.voting_root().1,
                &election,
                P::nullifier_digest(&nullifier),
                vote,
                usize::from(DEPTH),
                CHOICES,
            ) {
                return Err(refuse(ErrorCode::BadRequest));
            }
            self.ballots.insert(nullifier, vote);
        }
        Ok(self.ballot_answer(nullifier))
    }

    /// As the voting server: once final, for counted N_e, with a valid survey proof; the first answer stands.
    fn answer_survey(&mut self, body: &[u8]) -> Result<Answer, Answer> {
        let r: P::SurveyRequest = parse(body)?;
        let (election, nullifier, answer, proof) = P::read_survey_request(&r);
        if self.phase != ElectionPhase::Final {
            return Err(refuse(ErrorCode::WrongPhase));
        }
        if !self.ballots.contains_key(&nullifier) {
            return Err(refuse(ErrorCode::Forbidden));
        }
        let transcript_answer = match answer {
            SurveyAnswer::Confirm => zkv_circuits::stark::SurveyAnswer::Confirm,
            SurveyAnswer::Dispute => zkv_circuits::stark::SurveyAnswer::Dispute,
        };
        if !P::verify_survey_proof(
            proof,
            self.voting_root().1,
            &election,
            P::nullifier_digest(&nullifier),
            transcript_answer,
            usize::from(DEPTH),
            CHOICES,
        ) {
            return Err(refuse(ErrorCode::BadRequest));
        }
        let first = !self.survey.contains_key(&nullifier);
        let answer = *self.survey.entry(nullifier).or_insert(answer);
        Ok(ok(&SurveyResponse {
            v: API_VERSION,
            answer,
            first,
        }))
    }

    fn ballot_status(&mut self, body: &[u8]) -> Result<Answer, Answer> {
        let r: P::BallotStatusRequest = parse(body)?;
        let nullifier = P::read_ballot_status(&r);
        if self.ballots.contains_key(&nullifier) {
            Ok(self.ballot_answer(nullifier))
        } else {
            Err(refuse(ErrorCode::NotFound))
        }
    }

    /// The counted ballot of `nullifier` with its receipt, or "pending" while decisions are slow.
    fn ballot_answer(&mut self, nullifier: P::Nullifier) -> Answer {
        if self.slow_decisions > 0 {
            self.slow_decisions -= 1;
            return ok(&P::ballot_response(BallotState::Pending, None));
        }
        let election = if self.faulty(Fault::ReceiptOfAnotherElection) {
            ElectionId::from_bytes(&[8; 28]).unwrap()
        } else {
            election_id()
        };
        let signer = if self.faulty(Fault::ForgedReceipt) {
            &self.rogue
        } else {
            &self.server
        };
        let vote = self.ballots[&nullifier];
        let receipt = Signed::sign(P::receipt(election, nullifier, vote), signer).unwrap();
        ok(&P::ballot_response(BallotState::Verified, Some(receipt)))
    }

    fn result(&self) -> Answer {
        if self.phase != ElectionPhase::Final {
            return refuse(ErrorCode::WrongPhase);
        }
        let mut tally = vec![0u32; CHOICES as usize];
        for vote in self.ballots.values() {
            tally[vote.0 as usize] += 1;
        }
        let (leaves, root) = self.voting_root();
        let signer = if self.faulty(Fault::ForgedResult) {
            &self.rogue
        } else {
            &self.admin
        };
        // Any digest as the receipt commitment: the device shows it, the verifier checks it.
        ok(&P::result_response(
            election_id(),
            tally,
            self.eligibility_leaves().len() as u32,
            leaves.len() as u32,
            root,
            signer,
        ))
    }
}
