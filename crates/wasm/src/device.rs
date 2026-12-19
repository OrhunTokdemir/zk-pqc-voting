// SPDX-License-Identifier: MIT OR Apache-2.0

//! The voter's device, without any browser: what it keeps, what it sends, and what it checks before it
//! believes an answer (docs/decisions.md, "Faz 9", "Seçmen çekirdeği").
//!
//! [`Device`] does no I/O. A step gives out a request body; the caller sends it and hands back the status
//! and body of the answer; the device checks that and moves on. So s never leaves this crate, and every
//! rule here is tested natively as well as through the browser build.
//!
//! **Trust anchors.** Two ML-DSA keys are built into the application: the administration's and e-Devlet's.
//! The administration's signature makes a manifest and the OHTTP gateway's keys believable; a manifest that
//! names another e-Devlet key than the built-in one is refused; the voting server's receipt key comes only
//! from a manifest that passed both checks.
//!
//! **What leaves the device.** K goes to e-Devlet in the registration request only. Everything else that
//! names the voter's values (C_e, N_e, a vote, a proof) goes out as an [`Outgoing`], which
//! [`crate::exchange`] encrypts for the relay; there is no other way to send one.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};
use zkv_api::edevlet::{
    EligibilityTree, Password, PermitRequest, PermitResponse, RegisterRequest, RegisterResponse,
    StatusRequest, StatusResponse, verify_eligibility_tree, verify_permit, verify_registration_ack,
};
use zkv_api::images::{CandidateImages, check_image};
use zkv_api::ohttp::{OhttpKeysResponse, verify_ohttp_keys};
use zkv_api::voting::{
    BallotRejection, BallotRequest, BallotResponse, BallotState, BallotStatusRequest,
    CommitmentRejection, CommitmentRequest, CommitmentResponse, CommitmentState,
    CommitmentStatusRequest, ElectionList, ElectionPhase, Publication, ResultResponse,
    SurveyAnswer, SurveyRequest, SurveyResponse, VotingTree, verify_preparation_end,
    verify_receipt, verify_result, verify_voting_tree,
};
use zkv_api::{API_VERSION, ApiError, ClientCheckError, ProofBytes};
use zkv_circuits::stark::{
    self, BallotInput, PermitInput, SurveyInput, prove_ballot, prove_permit, prove_survey,
    serialize,
};
use zkv_core::codec::{from_canonical_bytes, to_canonical_bytes};
use zkv_core::manifest::{Manifest, Schedule, SignedManifest};
use zkv_core::merkle::MerkleTree;
use zkv_core::statement::{ElectionResult, Permit, Receipt, RegistrationAck, Signed};
use zkv_core::{Commitment, ElectionId, Nullifier, Secret, Vote};
use zkv_ohttp::KeyConfig;
use zkv_pq_crypto::mldsa::PublicKey;

use crate::error::{Error, Result};
use crate::phrase;

/// Which service an anonymous request is for (the name inside the encryption; the gateway maps it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Voting,
    Edevlet,
}

impl Target {
    pub const fn authority(self) -> &'static str {
        match self {
            Self::Voting => "voting",
            Self::Edevlet => "edevlet",
        }
    }
}

/// An anonymous request before encryption. Only [`crate::exchange`] reads it.
pub struct Outgoing {
    pub(crate) target: Target,
    pub(crate) path: &'static str,
    pub(crate) json: Vec<u8>,
}

impl Outgoing {
    fn new(target: Target, path: &'static str, body: &impl Serialize) -> Result<Self> {
        Ok(Self {
            target,
            path,
            json: serde_json::to_vec(body).map_err(|_| Error::Crypto)?,
        })
    }
}

/// The keys built into the application.
pub struct Anchors {
    pub admin: PublicKey,
    pub edevlet: PublicKey,
}

impl Anchors {
    /// From their standard base64 text, as the application's configuration holds them.
    pub fn from_base64(admin: &str, edevlet: &str) -> Result<Self> {
        let key = |s: &str| PublicKey::from_base64(s).map_err(|_| Error::BadAnchor);
        let anchors = Self {
            admin: key(admin)?,
            edevlet: key(edevlet)?,
        };
        // One key for two roles would be a configuration mistake (the manifest forbids it too).
        if anchors.admin == anchors.edevlet {
            return Err(Error::BadAnchor);
        }
        Ok(anchors)
    }
}

/// How far the commitment of one election is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum CommitmentStep {
    None,
    /// Proof 1 is made; the permit may have been asked for.
    Proved(ProofBytes),
    /// e-Devlet signed C_e; the commitment may have been sent.
    Permitted {
        proof: ProofBytes,
        permit: Signed<Permit>,
    },
    Accepted,
    Rejected(CommitmentRejection),
}

/// How far the ballot of one election is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum BallotStep {
    None,
    /// Proof 2 is made and the ballot may have been sent: from here on this vote is the voter's.
    Cast {
        vote: Vote,
        proof: ProofBytes,
    },
    /// This device's vote counted; the receipt is checked.
    Counted(Signed<Receipt>),
    /// A ballot with this N_e counted that does not carry the vote this device sent (or it sent none):
    /// someone else holds s, or the voter voted from another device. The receipt is genuine.
    Other {
        sent: Option<Vote>,
        receipt: Signed<Receipt>,
    },
    Rejected {
        vote: Vote,
        reason: BallotRejection,
    },
}

/// What the device keeps about one election it took part in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    /// The manifest this device saw first; another one for the same election is refused from then on.
    manifest: SignedManifest,
    commitment: CommitmentStep,
    ballot: BallotStep,
}

/// Everything the device keeps (inside the encrypted record, [`crate::vault`]).
struct State {
    secret: Secret,
    registration: Option<Signed<RegistrationAck>>,
    elections: BTreeMap<ElectionId, Record>,
}

/// The stored form of [`State`], borrowed for writing.
#[derive(Serialize)]
struct StoredRef<'a> {
    secret: &'a [u8; 32],
    registration: &'a Option<Signed<RegistrationAck>>,
    elections: &'a BTreeMap<ElectionId, Record>,
}

/// The stored form of [`State`], for reading.
#[derive(Serialize, Deserialize)]
struct Stored {
    secret: [u8; 32],
    registration: Option<Signed<RegistrationAck>>,
    elections: BTreeMap<ElectionId, Record>,
}

/// An election as the voting server lists it now, and the trees downloaded in this session.
struct Listed {
    manifest: SignedManifest,
    /// The server's word, not signed: the screens use it, no check depends on it.
    phase: ElectionPhase,
    /// When the preparation ends, if the administration signed an earlier time than the announced one.
    early_end: Option<u64>,
    eligibility: Option<MerkleTree>,
    voting: Option<MerkleTree>,
    /// A survey answer proven in this session, sent (and sent again after a failure) as it is. Never stored:
    /// the server keeps the first valid answer and says which stands, so a lost one is just given again.
    survey: Option<(SurveyAnswer, ProofBytes)>,
}

/// Who e-Devlet says is registered for an identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActiveKey {
    None,
    /// This device's K.
    Mine,
    /// Another K: the voter registered elsewhere, or someone replaced it.
    Another,
}

pub struct Device {
    anchors: Anchors,
    /// The gateway's checked keys, and until when they may be used (Unix seconds).
    gateway: Option<(KeyConfig, u64)>,
    state: Option<State>,
    listed: BTreeMap<ElectionId, Listed>,
}

/// Parses an answer's body: a 200 with exactly the fields of `T` in this API version, or the service's
/// error code.
fn answer<T: DeserializeOwned>(status: u16, body: &[u8], v: impl Fn(&T) -> u16) -> Result<T> {
    if status == 200 {
        return serde_json::from_slice::<T>(body)
            .ok()
            .filter(|t| v(t) == API_VERSION)
            .ok_or(Error::MalformedAnswer);
    }
    match serde_json::from_slice::<ApiError>(body) {
        Ok(e) => Err(e.code.into()),
        Err(_) if status == 429 => Err(Error::ServerRateLimited),
        Err(_) if status >= 500 => Err(Error::ServerUnavailable),
        Err(_) => Err(Error::MalformedAnswer),
    }
}

impl Device {
    /// A locked device with the application's built-in keys.
    pub fn new(anchors: Anchors) -> Self {
        Self {
            anchors,
            gateway: None,
            state: None,
            listed: BTreeMap::new(),
        }
    }

    fn state(&self) -> Result<&State> {
        self.state.as_ref().ok_or(Error::Locked)
    }

    fn state_mut(&mut self) -> Result<&mut State> {
        self.state.as_mut().ok_or(Error::Locked)
    }

    // --- The secret --------------------------------------------------------------------------------------

    pub fn has_secret(&self) -> bool {
        self.state.is_some()
    }

    fn start_with(&mut self, secret: Secret, replace: bool) -> Result<()> {
        if self.state.is_some() && !replace {
            return Err(Error::SecretExists);
        }
        self.state = Some(State {
            secret,
            registration: None,
            elections: BTreeMap::new(),
        });
        Ok(())
    }

    /// A new random s. Refused if there is one already, unless `replace`.
    pub fn generate(&mut self, replace: bool) -> Result<()> {
        let secret = Secret::random().map_err(|_| Error::Crypto)?;
        self.start_with(secret, replace)
    }

    /// The s of a recovery phrase. Refused if there is one already, unless `replace`.
    pub fn restore(&mut self, words: &str, replace: bool) -> Result<()> {
        self.start_with(phrase::from_words(words)?, replace)
    }

    /// The recovery phrase, to show to the voter.
    pub fn phrase(&self) -> Result<Zeroizing<String>> {
        phrase::to_words(&self.state()?.secret)
    }

    /// Everything the device keeps, for encryption.
    pub fn export(&self) -> Result<Zeroizing<Vec<u8>>> {
        let s = self.state()?;
        to_canonical_bytes(&StoredRef {
            secret: s.secret.expose_bytes(),
            registration: &s.registration,
            elections: &s.elections,
        })
        .map(Zeroizing::new)
        .map_err(|_| Error::BadRecord)
    }

    /// Replaces the device's state by a decrypted [`Device::export`].
    pub fn import(&mut self, bytes: &[u8]) -> Result<()> {
        let mut stored: Stored = from_canonical_bytes(bytes).map_err(|_| Error::BadRecord)?;
        let secret = Secret::from_bytes(stored.secret);
        stored.secret.zeroize();
        self.state = Some(State {
            secret,
            registration: stored.registration,
            elections: stored.elections,
        });
        Ok(())
    }

    // --- Registration (e-Devlet, identified) ---------------------------------------------------------------

    /// K's fingerprint, computed here: what the voter compares with e-Devlet's screen.
    pub fn fingerprint(&self) -> Result<String> {
        Ok(self.state()?.secret.registration_key().fingerprint())
    }

    /// Whether e-Devlet acknowledged this device's K.
    pub fn is_registered(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|s| s.registration.is_some())
    }

    /// `POST /v1/registration`: the only request that carries K, both proof profiles' keys from the same s
    /// (docs/decisions.md, "Faz 11b"). Goes to e-Devlet directly, with the voter's identity and password.
    pub fn registration_request(
        &self,
        identity: &str,
        password: &str,
    ) -> Result<Zeroizing<Vec<u8>>> {
        let request = RegisterRequest {
            v: API_VERSION,
            identity: identity.to_owned(),
            password: Password::new(password.to_owned()),
            registration_key: self.state()?.secret.registration_key(),
            registration_key_wide: self.state()?.secret.registration_key_wide(),
        };
        serde_json::to_vec(&request)
            .map(Zeroizing::new)
            .map_err(|_| Error::Crypto)
    }

    /// e-Devlet's answer: it must have signed exactly this device's two keys. The record keeps the
    /// BabyBear⁴ acknowledgement only, as before (its format does not change); the wide K is derived from s
    /// whenever needed.
    pub fn registration_answer(&mut self, status: u16, body: &[u8]) -> Result<()> {
        let response: RegisterResponse = answer(status, body, |r: &RegisterResponse| r.v)?;
        let key = self.state()?.secret.registration_key();
        let key_wide = self.state()?.secret.registration_key_wide();
        verify_registration_ack(&response, &self.anchors.edevlet, &key, &key_wide)?;
        self.state_mut()?.registration = Some(response.acknowledgement);
        Ok(())
    }

    /// `POST /v1/registration/status`: which K is registered for this identity.
    pub fn registration_status_request(
        identity: &str,
        password: &str,
    ) -> Result<Zeroizing<Vec<u8>>> {
        serde_json::to_vec(&StatusRequest {
            v: API_VERSION,
            identity: identity.to_owned(),
            password: Password::new(password.to_owned()),
        })
        .map(Zeroizing::new)
        .map_err(|_| Error::Crypto)
    }

    pub fn registration_status_answer(&self, status: u16, body: &[u8]) -> Result<ActiveKey> {
        let response: StatusResponse = answer(status, body, |r: &StatusResponse| r.v)?;
        let mine = self.state()?.secret.registration_key();
        Ok(match response.registration_key {
            None => ActiveKey::None,
            Some(k) if k == mine => ActiveKey::Mine,
            Some(_) => ActiveKey::Another,
        })
    }

    // --- The gateway's keys and the elections ----------------------------------------------------------------

    /// The gateway's key configuration from the relay: used only if the administration signed it and it
    /// has not expired at `now` (Unix seconds). A refused one also drops the one in use: after a 400 the
    /// device must not go on with keys the gateway no longer has.
    pub fn accept_ohttp_keys(&mut self, status: u16, body: &[u8], now: u64) -> Result<()> {
        self.gateway = None;
        let response: OhttpKeysResponse = answer(status, body, |r: &OhttpKeysResponse| r.v)?;
        let config =
            verify_ohttp_keys(&response, &self.anchors.admin, now).map_err(|e| match e {
                ClientCheckError::Expired => Error::ExpiredOhttpKeys,
                _ => Error::UntrustedOhttpKeys,
            })?;
        self.gateway = Some((config, response.signed.statement.not_after));
        Ok(())
    }

    /// The checked gateway keys, unless they expired since they were fetched (a page left open).
    pub fn gateway(&self, now: u64) -> Result<&KeyConfig> {
        let (config, not_after) = self.gateway.as_ref().ok_or(Error::NoOhttpKeys)?;
        if now > *not_after {
            return Err(Error::ExpiredOhttpKeys);
        }
        Ok(config)
    }

    /// Whether a manifest may be believed: signed by the built-in administration key, valid, and naming the
    /// built-in e-Devlet key.
    fn check_manifest<'a>(&self, signed: &'a SignedManifest) -> Result<&'a Manifest> {
        let manifest = signed
            .verify(&self.anchors.admin)
            .map_err(|_| Error::UntrustedManifest)?;
        if manifest.keys.e_devlet != self.anchors.edevlet {
            return Err(Error::UntrustedManifest);
        }
        Ok(manifest)
    }

    /// The voting server's list. Elections whose manifest fails a check are left out; returns how many.
    pub fn accept_elections(&mut self, status: u16, body: &[u8]) -> Result<usize> {
        let list: ElectionList = answer(status, body, |r: &ElectionList| r.v)?;
        let mut listed = BTreeMap::new();
        let mut refused = 0;
        for e in list.elections {
            let Ok(manifest) = self.check_manifest(&e.manifest) else {
                refused += 1;
                continue;
            };
            let id = manifest.election_id;
            // An order that does not verify is ignored: the announced time stands, and e-Devlet decides
            // whether it still gives a permit.
            let early_end = e.preparation_end.as_ref().and_then(|order| {
                verify_preparation_end(order, &self.anchors.admin, manifest).ok()
            });
            // The trees of this session stay: they were checked against the same manifest.
            let known = self
                .listed
                .remove(&id)
                .filter(|k| k.manifest.manifest == e.manifest.manifest);
            let (eligibility, voting, survey) =
                known.map_or((None, None, None), |k| (k.eligibility, k.voting, k.survey));
            let entry = Listed {
                manifest: e.manifest,
                phase: e.phase,
                early_end,
                eligibility,
                voting,
                survey,
            };
            // The same election twice in one list: the administration signed two manifests for it, or the
            // server repeats itself. Neither is shown twice.
            if listed.insert(id, entry).is_some() {
                refused += 1;
            }
        }
        self.listed = listed;
        Ok(refused)
    }

    /// The manifest of `id` every check uses: listed now, and the same as the one recorded first.
    fn manifest(&self, id: &ElectionId) -> Result<&Manifest> {
        let listed = self.listed.get(id).ok_or(Error::UnknownElection)?;
        let manifest = &listed.manifest.manifest;
        let first = self.state.as_ref().and_then(|s| s.elections.get(id));
        if first.is_some_and(|r| &r.manifest.manifest != manifest) {
            return Err(Error::ChangedManifest);
        }
        Ok(manifest)
    }

    fn record(&self, id: &ElectionId) -> Result<Option<&Record>> {
        Ok(self.state()?.elections.get(id))
    }

    /// The record of `id`, started with its (checked) manifest if this is the first step.
    fn record_mut(&mut self, id: &ElectionId) -> Result<&mut Record> {
        self.manifest(id)?;
        let manifest = self
            .listed
            .get(id)
            .ok_or(Error::UnknownElection)?
            .manifest
            .clone();
        Ok(self.state_mut()?.elections.entry(*id).or_insert(Record {
            manifest,
            commitment: CommitmentStep::None,
            ballot: BallotStep::None,
        }))
    }

    fn commitment(&self, id: &ElectionId) -> Result<Commitment> {
        Ok(self.state()?.secret.commitment(id))
    }

    fn nullifier(&self, id: &ElectionId) -> Result<Nullifier> {
        Ok(self.state()?.secret.nullifier(id))
    }

    // --- Preparation: proof 1, permit, commitment --------------------------------------------------------------

    /// e-Devlet's eligibility tree: the whole leaf list, the same bytes for everyone. The device finds its
    /// own leaf here; asking for one path would tell the index, hence the identity.
    pub fn accept_eligibility_tree(
        &mut self,
        id: &ElectionId,
        status: u16,
        body: &[u8],
    ) -> Result<()> {
        let published: EligibilityTree = answer(status, body, |r: &EligibilityTree| r.v)?;
        let depth = self.manifest(id)?.tree_depth;
        verify_eligibility_tree(&published, &self.anchors.edevlet, id, depth)?;
        let leaves = published.leaves.iter().map(|l| *l.digest()).collect();
        let tree =
            MerkleTree::build_sorted(leaves, usize::from(depth)).map_err(|_| Error::WrongTree)?;
        let mine = self.state()?.secret.registration_key().eligibility_leaf(id);
        if tree.position(mine.digest()).is_none() {
            return Err(Error::NotEligible);
        }
        self.listed
            .get_mut(id)
            .ok_or(Error::UnknownElection)?
            .eligibility = Some(tree);
        Ok(())
    }

    /// Proof 1 (about half a second): this device's K is in the checked eligibility tree, C_e is its
    /// commitment. Does nothing if a proof is there already.
    pub fn prove_permit(&mut self, id: &ElectionId) -> Result<()> {
        self.manifest(id)?;
        match self.record(id)?.map(|r| &r.commitment) {
            None | Some(CommitmentStep::None | CommitmentStep::Rejected(_)) => {}
            Some(CommitmentStep::Accepted) => return Err(Error::WrongStep),
            Some(CommitmentStep::Proved(_) | CommitmentStep::Permitted { .. }) => return Ok(()),
        }
        let tree = self
            .listed
            .get(id)
            .and_then(|l| l.eligibility.as_ref())
            .ok_or(Error::WrongStep)?;
        let secret = &self.state()?.secret;
        let leaf = secret.registration_key().eligibility_leaf(id);
        let position = tree.position(leaf.digest()).ok_or(Error::NotEligible)?;
        let path = tree.path(position).map_err(|_| Error::WrongTree)?;
        let (proof, _) = prove_permit(&PermitInput {
            secret,
            election_id: id,
            path: &path,
            eligibility_root: tree.root(),
        })
        .map_err(|_| Error::ProofFailed)?;
        let proof = ProofBytes(serialize(&proof));
        self.record_mut(id)?.commitment = CommitmentStep::Proved(proof);
        Ok(())
    }

    /// C_e and proof 1 to e-Devlet (it learns that some eligible voter asks, not who).
    pub fn permit_request(&self, id: &ElectionId) -> Result<Outgoing> {
        self.manifest(id)?;
        let Some(CommitmentStep::Proved(proof)) = self.record(id)?.map(|r| &r.commitment) else {
            return Err(Error::WrongStep);
        };
        Outgoing::new(
            Target::Edevlet,
            "/v1/permits",
            &PermitRequest {
                v: API_VERSION,
                election_id: *id,
                commitment: self.commitment(id)?,
                proof: proof.clone(),
            },
        )
    }

    /// e-Devlet's permit: its signature must be on this device's C_e for this election.
    pub fn permit_answer(&mut self, id: &ElectionId, status: u16, body: &[u8]) -> Result<()> {
        let response: PermitResponse = answer(status, body, |r: &PermitResponse| r.v)?;
        verify_permit(&response, &self.anchors.edevlet, id, &self.commitment(id)?)?;
        let step = &mut self.record_mut(id)?.commitment;
        let CommitmentStep::Proved(proof) = step else {
            return Err(Error::WrongStep);
        };
        *step = CommitmentStep::Permitted {
            proof: core::mem::replace(proof, ProofBytes(Vec::new())),
            permit: response.permit,
        };
        Ok(())
    }

    /// C_e with its permit and proof 1 to the voting server.
    pub fn commitment_request(&self, id: &ElectionId) -> Result<Outgoing> {
        self.manifest(id)?;
        let Some(CommitmentStep::Permitted { proof, permit }) =
            self.record(id)?.map(|r| &r.commitment)
        else {
            return Err(Error::WrongStep);
        };
        Outgoing::new(
            Target::Voting,
            "/v1/commitments",
            &CommitmentRequest {
                v: API_VERSION,
                permit: permit.clone(),
                proof: proof.clone(),
            },
        )
    }

    pub fn commitment_status_request(&self, id: &ElectionId) -> Result<Outgoing> {
        self.manifest(id)?;
        Outgoing::new(
            Target::Voting,
            "/v1/commitments/status",
            &CommitmentStatusRequest {
                v: API_VERSION,
                election_id: *id,
                commitment: self.commitment(id)?,
            },
        )
    }

    /// The voting server's word on C_e, after sending it or asking for it. Returns whether it is decided.
    pub fn commitment_answer(&mut self, id: &ElectionId, status: u16, body: &[u8]) -> Result<bool> {
        let response: CommitmentResponse = answer(status, body, |r: &CommitmentResponse| r.v)?;
        if response.commitment != self.commitment(id)? {
            return Err(Error::WrongValue);
        }
        let step = match response.state {
            CommitmentState::Pending => return Ok(false),
            // Another copy of the same C_e is being accepted: ask again.
            CommitmentState::Rejected(CommitmentRejection::Duplicate) => return Ok(false),
            CommitmentState::Accepted => CommitmentStep::Accepted,
            CommitmentState::Rejected(reason) => CommitmentStep::Rejected(reason),
        };
        self.record_mut(id)?.commitment = step;
        Ok(true)
    }

    // --- Voting: proof 2, ballot, receipt ----------------------------------------------------------------------

    /// The frozen voting tree: signed by the administration, every leaf with e-Devlet's permit. This
    /// device's C_e must be in it (a server that dropped it is noticed here, before voting).
    pub fn accept_voting_tree(&mut self, id: &ElectionId, status: u16, body: &[u8]) -> Result<()> {
        let published: VotingTree = answer(status, body, |r: &VotingTree| r.v)?;
        let depth = self.manifest(id)?.tree_depth;
        verify_voting_tree(
            &published,
            &self.anchors.admin,
            id,
            depth,
            &self.anchors.edevlet,
        )?;
        let leaves = published
            .leaves
            .iter()
            .map(|l| *l.commitment.digest())
            .collect();
        let tree =
            MerkleTree::build_sorted(leaves, usize::from(depth)).map_err(|_| Error::WrongTree)?;
        if tree.position(self.commitment(id)?.digest()).is_none() {
            return Err(Error::NotInVotingTree);
        }
        self.listed
            .get_mut(id)
            .ok_or(Error::UnknownElection)?
            .voting = Some(tree);
        Ok(())
    }

    /// Proof 2 (about half a second) for `vote`. From here on this is the voter's ballot: while it waits for
    /// a decision no other vote can be proved, so one device never sends two different votes.
    pub fn prove_ballot(&mut self, id: &ElectionId, vote: Vote) -> Result<()> {
        let manifest = self.manifest(id)?;
        if !manifest.is_valid_vote(vote) {
            return Err(Error::InvalidVote);
        }
        let choices = manifest.choice_count();
        match self.record(id)?.map(|r| &r.ballot) {
            None | Some(BallotStep::None | BallotStep::Rejected { .. }) => {}
            Some(_) => return Err(Error::WrongStep),
        }
        let tree = self
            .listed
            .get(id)
            .and_then(|l| l.voting.as_ref())
            .ok_or(Error::WrongStep)?;
        let position = tree
            .position(self.commitment(id)?.digest())
            .ok_or(Error::NotInVotingTree)?;
        let path = tree.path(position).map_err(|_| Error::WrongTree)?;
        let (proof, _) = prove_ballot(&BallotInput {
            secret: &self.state()?.secret,
            election_id: id,
            path: &path,
            voting_root: tree.root(),
            vote,
            choices,
        })
        .map_err(|_| Error::ProofFailed)?;
        let proof = ProofBytes(serialize(&proof));
        self.record_mut(id)?.ballot = BallotStep::Cast { vote, proof };
        Ok(())
    }

    /// N_e, the vote and proof 2 to the voting server.
    pub fn ballot_request(&self, id: &ElectionId) -> Result<Outgoing> {
        self.manifest(id)?;
        let Some(BallotStep::Cast { vote, proof }) = self.record(id)?.map(|r| &r.ballot) else {
            return Err(Error::WrongStep);
        };
        Outgoing::new(
            Target::Voting,
            "/v1/ballots",
            &BallotRequest {
                v: API_VERSION,
                election_id: *id,
                nullifier: self.nullifier(id)?,
                vote: *vote,
                proof: proof.clone(),
            },
        )
    }

    pub fn ballot_status_request(&self, id: &ElectionId) -> Result<Outgoing> {
        self.manifest(id)?;
        Outgoing::new(
            Target::Voting,
            "/v1/ballots/status",
            &BallotStatusRequest {
                v: API_VERSION,
                election_id: *id,
                nullifier: self.nullifier(id)?,
            },
        )
    }

    /// The voting server's word on this N_e, after sending a ballot or asking. A counted ballot must come
    /// with a receipt the server signed for this election and N_e; if its vote is not the one this device
    /// sent, another ballot counted. Returns whether it is decided.
    pub fn ballot_answer(&mut self, id: &ElectionId, status: u16, body: &[u8]) -> Result<bool> {
        let response: BallotResponse = answer(status, body, |r: &BallotResponse| r.v)?;
        let manifest = self.manifest(id)?;
        let nullifier = self.nullifier(id)?;
        let sent = match self.record(id)?.map(|r| &r.ballot) {
            Some(BallotStep::Cast { vote, .. }) => Some(*vote),
            None | Some(BallotStep::None | BallotStep::Rejected { .. }) => None,
            // Decided already: a later answer never changes a receipt the device holds.
            Some(BallotStep::Counted(_) | BallotStep::Other { .. }) => return Ok(true),
        };
        let step = match response.state {
            BallotState::Pending => return Ok(false),
            // Another ballot with this N_e came first: ask again to get its receipt.
            BallotState::Rejected(BallotRejection::Duplicate) => return Ok(false),
            BallotState::Rejected(reason) => match sent {
                Some(vote) => BallotStep::Rejected { vote, reason },
                // Not this device's ballot (an earlier one, or another device's): nothing changes.
                None => return Ok(true),
            },
            _ => {
                let counted = response
                    .receipt
                    .as_ref()
                    .ok_or(Error::MalformedAnswer)?
                    .statement
                    .vote;
                if !manifest.is_valid_vote(counted) {
                    return Err(Error::WrongValue);
                }
                verify_receipt(&response, &manifest.keys.server, id, &nullifier, counted)?;
                let receipt = response.receipt.ok_or(Error::MalformedAnswer)?;
                if sent == Some(counted) {
                    BallotStep::Counted(receipt)
                } else {
                    BallotStep::Other { sent, receipt }
                }
            }
        };
        self.record_mut(id)?.ballot = step;
        Ok(true)
    }

    /// The receipt as the signed statement's JSON, for a file the voter keeps elsewhere.
    pub fn receipt_file(&self, id: &ElectionId) -> Result<String> {
        match self.record(id)?.map(|r| &r.ballot) {
            Some(BallotStep::Counted(receipt) | BallotStep::Other { receipt, .. }) => {
                serde_json::to_string_pretty(receipt).map_err(|_| Error::BadRecord)
            }
            _ => Err(Error::WrongStep),
        }
    }

    // --- Survey ------------------------------------------------------------------------------------------------

    /// A survey answer (about half a second: the ballot circuit again, docs/decisions.md, "Ankette başkasının
    /// adına yanıt"), once the result is final, for a ballot with this device's N_e that counted: its own, or
    /// another one ("my ballot is not counted as I cast it" is then the natural answer). Needs the voting
    /// tree of this session.
    pub fn prove_survey(&mut self, id: &ElectionId, answer: SurveyAnswer) -> Result<()> {
        let manifest = self.manifest(id)?;
        let choices = manifest.choice_count();
        match self.record(id)?.map(|r| &r.ballot) {
            Some(BallotStep::Counted(_) | BallotStep::Other { .. }) => {}
            _ => return Err(Error::WrongStep),
        }
        let listed = self.listed.get(id).ok_or(Error::UnknownElection)?;
        if listed.phase != ElectionPhase::Final {
            return Err(Error::WrongStep);
        }
        let tree = listed.voting.as_ref().ok_or(Error::WrongStep)?;
        let position = tree
            .position(self.commitment(id)?.digest())
            .ok_or(Error::NotInVotingTree)?;
        let path = tree.path(position).map_err(|_| Error::WrongTree)?;
        let (proof, _) = prove_survey(&SurveyInput {
            secret: &self.state()?.secret,
            election_id: id,
            path: &path,
            voting_root: tree.root(),
            choices,
            answer: match answer {
                SurveyAnswer::Confirm => stark::SurveyAnswer::Confirm,
                SurveyAnswer::Dispute => stark::SurveyAnswer::Dispute,
            },
        })
        .map_err(|_| Error::ProofFailed)?;
        let proof = ProofBytes(serialize(&proof));
        self.listed
            .get_mut(id)
            .ok_or(Error::UnknownElection)?
            .survey = Some((answer, proof));
        Ok(())
    }

    /// The proven answer to the voting server, through the relay.
    pub fn survey_request(&self, id: &ElectionId) -> Result<Outgoing> {
        let (answer, proof) = self
            .listed
            .get(id)
            .and_then(|l| l.survey.as_ref())
            .ok_or(Error::WrongStep)?;
        Outgoing::new(
            Target::Voting,
            "/v1/survey",
            &SurveyRequest {
                v: API_VERSION,
                election_id: *id,
                nullifier: self.nullifier(id)?,
                answer: *answer,
                proof: proof.clone(),
            },
        )
    }

    /// Which answer stands for this N_e, and whether it is the one just sent.
    pub fn survey_answer(&self, status: u16, body: &[u8]) -> Result<SurveyResponse> {
        answer(status, body, |r: &SurveyResponse| r.v)
    }

    // --- Result ------------------------------------------------------------------------------------------------

    /// The result, if the administration signed it and it fits the manifest.
    pub fn accept_result(
        &self,
        id: &ElectionId,
        status: u16,
        body: &[u8],
    ) -> Result<ElectionResult> {
        let response: ResultResponse = answer(status, body, |r: &ResultResponse| r.v)?;
        verify_result(&response, &self.anchors.admin, self.manifest(id)?)
            .cloned()
            .map_err(Error::from)
    }

    /// The candidates' pictures that are the ones the manifest signs. Any other is left out: the screen
    /// shows a placeholder and says so. A picture never decides whether the voter can vote.
    pub fn accept_images(
        &self,
        id: &ElectionId,
        status: u16,
        body: &[u8],
    ) -> Result<Vec<VerifiedImage>> {
        let answer: CandidateImages = answer(status, body, |r: &CandidateImages| r.v)?;
        let manifest = self.manifest(id)?;
        let mut verified: Vec<VerifiedImage> = Vec::new();
        for image in answer.images {
            let found = (0u32..)
                .zip(&manifest.candidates)
                .find(|(_, c)| c.number == image.number);
            let Some((vote, candidate)) = found else {
                continue;
            };
            if let Ok(kind) = check_image(candidate, &image.data.0)
                && verified.iter().all(|v| v.vote != Vote(vote))
            {
                verified.push(VerifiedImage {
                    vote: Vote(vote),
                    media_type: kind.media_type(),
                    data: image.data.0,
                });
            }
        }
        Ok(verified)
    }

    /// Where the election is published: the server's word (the items themselves are checked by the
    /// verifier).
    pub fn accept_publication(status: u16, body: &[u8]) -> Result<Publication> {
        answer(status, body, |r: &Publication| r.v)
    }

    // --- What the screens show ------------------------------------------------------------------------------------

    /// Every listed election, the ones whose voting ends last first.
    pub fn elections(&self) -> Vec<ElectionView> {
        let mut views: Vec<ElectionView> =
            self.listed.keys().filter_map(|id| self.view(id)).collect();
        views.sort_by(|a, b| (b.schedule.voting_end, &a.id).cmp(&(a.schedule.voting_end, &b.id)));
        views
    }

    pub fn election(&self, id: &ElectionId) -> Result<ElectionView> {
        self.view(id).ok_or(Error::UnknownElection)
    }

    fn view(&self, id: &ElectionId) -> Option<ElectionView> {
        let listed = self.listed.get(id)?;
        let m = &listed.manifest.manifest;
        let record = self.state.as_ref().and_then(|s| s.elections.get(id));
        let commitment = match record.map(|r| &r.commitment) {
            None | Some(CommitmentStep::None) => CommitmentView::None,
            Some(CommitmentStep::Proved(_)) => CommitmentView::Proved,
            Some(CommitmentStep::Permitted { .. }) => CommitmentView::Permitted,
            Some(CommitmentStep::Accepted) => CommitmentView::Accepted,
            Some(CommitmentStep::Rejected(reason)) => CommitmentView::Rejected { reason: *reason },
        };
        let receipt = |r: &Signed<Receipt>| ReceiptView {
            vote: r.statement.vote,
            nullifier: r.statement.nullifier.to_hex(),
        };
        let ballot = match record.map(|r| &r.ballot) {
            None | Some(BallotStep::None) => BallotView::None,
            Some(BallotStep::Cast { vote, .. }) => BallotView::Cast { vote: *vote },
            Some(BallotStep::Counted(r)) => BallotView::Counted {
                receipt: receipt(r),
            },
            Some(BallotStep::Other { sent, receipt: r }) => BallotView::Other {
                sent: *sent,
                receipt: receipt(r),
            },
            Some(BallotStep::Rejected { vote, reason }) => BallotView::Rejected {
                vote: *vote,
                reason: *reason,
            },
        };
        Some(ElectionView {
            id: id.to_hex(),
            changed_manifest: matches!(self.manifest(id), Err(Error::ChangedManifest)),
            name: m.name.clone(),
            candidates: m
                .candidates
                .iter()
                .map(|c| CandidateView {
                    number: c.number,
                    name: c.name.clone(),
                    description: c.description.clone(),
                    image: c.image.is_some(),
                })
                .collect(),
            blank_vote: m.blank_vote,
            phase: listed.phase,
            schedule: Schedule {
                preparation_end: listed.early_end.unwrap_or(m.schedule.preparation_end),
                ..m.schedule
            },
            announced_preparation_end: listed.early_end.map(|_| m.schedule.preparation_end),
            ethereum: EthereumView {
                profile: m.ethereum.profile.as_str(),
                chain_id: m.ethereum.chain_id,
                institution: m.ethereum.institution_address.to_checksummed(),
                contracts: m
                    .ethereum
                    .contracts
                    .iter()
                    .map(|c| (c.name.clone(), c.address.to_checksummed()))
                    .collect(),
            },
            arweave: ArweaveView {
                profile: m.arweave.profile.as_str(),
                publisher: m.arweave.publisher.to_base58(),
            },
            commitment,
            ballot,
        })
    }
}

/// One election for the screens: its manifest (checked) and where this device stands. Digests are opaque
/// hex text.
#[derive(Clone, Debug, Serialize)]
pub struct ElectionView {
    pub id: String,
    /// The listed manifest is not the one this device saw first: no step works, the screen warns.
    pub changed_manifest: bool,
    pub name: String,
    pub candidates: Vec<CandidateView>,
    pub blank_vote: bool,
    pub phase: ElectionPhase,
    /// The schedule in force: the manifest's, with the preparation's end moved forward if the
    /// administration ended it early.
    pub schedule: Schedule,
    /// The preparation's end the manifest announced, if the administration ended it earlier.
    pub announced_preparation_end: Option<u64>,
    pub ethereum: EthereumView,
    pub arweave: ArweaveView,
    pub commitment: CommitmentView,
    pub ballot: BallotView,
}

#[derive(Clone, Debug, Serialize)]
pub struct CandidateView {
    pub number: u32,
    pub name: String,
    pub description: String,
    /// The manifest names a picture. Its bytes come from [`Device::accept_images`].
    pub image: bool,
}

/// A candidate's picture whose digest is the signed one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedImage {
    /// The candidate's place on the ballot.
    pub vote: Vote,
    pub media_type: &'static str,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, Serialize)]
pub struct EthereumView {
    pub profile: &'static str,
    pub chain_id: u64,
    pub institution: String,
    pub contracts: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ArweaveView {
    pub profile: &'static str,
    pub publisher: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "step")]
pub enum CommitmentView {
    None,
    Proved,
    Permitted,
    Accepted,
    Rejected { reason: CommitmentRejection },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReceiptView {
    pub vote: Vote,
    pub nullifier: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "step")]
pub enum BallotView {
    None,
    /// Sent or about to be sent; waiting for the decision.
    Cast {
        vote: Vote,
    },
    Counted {
        receipt: ReceiptView,
    },
    /// "Another ballot was counted with this N_e."
    Other {
        sent: Option<Vote>,
        receipt: ReceiptView,
    },
    Rejected {
        vote: Vote,
        reason: BallotRejection,
    },
}
