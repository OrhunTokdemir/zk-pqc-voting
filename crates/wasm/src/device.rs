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
//!
//! **Two proof profiles** (docs/decisions.md, "Faz 11b"). Every election step is written once, as a method
//! generic over the profile (`*_as::<P>`), and the public method runs it with the profile the election's
//! signed manifest names: [`Narrow`] for BabyBear⁴ (32-byte C_e and N_e), [`Wide`] for BabyBear⁸ (60-byte
//! values, BabyBear⁸ proofs, every request padded to two OHTTP buckets). The values, bodies and checks of each
//! profile come from `zkv_api::profile::VoterProfile`, the proofs from `zkv_circuits::voter::VoterProofs`.
//! What the device keeps carries its profile too ([`AnyPermit`], [`AnyReceipt`]): a stored record whose
//! permit or receipt is not of its manifest's profile is refused as damaged.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};
use zkv_api::edevlet::{
    Password, RegisterRequest, RegisterResponse, StatusRequest, StatusResponse,
    verify_registration_ack,
};
use zkv_api::images::{CandidateImages, check_image};
use zkv_api::ohttp::{OhttpKeysResponse, verify_ohttp_keys};
use zkv_api::profile::{Body, Narrow, VoterProfile, Wide};
use zkv_api::voting::{
    BallotRejection, BallotState, CommitmentRejection, CommitmentState, ElectionList,
    ElectionPhase, Publication, SurveyAnswer, SurveyResponse, verify_preparation_end,
};
use zkv_api::{API_VERSION, ApiError, ClientCheckError, ProofBytes};
use zkv_circuits::stark;
use zkv_circuits::voter::VoterProofs;
use zkv_core::codec::{from_canonical_bytes, to_canonical_bytes};
use zkv_core::field::{Digest, WideDigest};
use zkv_core::manifest::{Manifest, ProofProfile, Schedule, SignedManifest};
use zkv_core::merkle::MerkleTree;
use zkv_core::statement::{self, RegistrationAck, Signed};
use zkv_core::{ElectionId, Secret, Vote};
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
    /// OHTTP buckets the request is padded to: the election's profile decides
    /// ([`VoterProfile::REQUEST_BUCKETS`]), so that every request of one profile has the same size.
    pub(crate) buckets: usize,
}

impl Outgoing {
    fn new<P: VoterProfile>(
        target: Target,
        path: &'static str,
        body: &impl Serialize,
    ) -> Result<Self> {
        Ok(Self {
            target,
            path,
            json: serde_json::to_vec(body).map_err(|_| Error::Crypto)?,
            buckets: P::REQUEST_BUCKETS,
        })
    }

    /// The buckets this request fills once padded (what a relay sees: 1 or 2 × 320 KiB).
    pub fn buckets(&self) -> usize {
        self.buckets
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

// --- What the device keeps, in either profile (the record's format, version 3) --------------------------------

/// e-Devlet's permit on this device's C_e, of the election's profile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum AnyPermit {
    Narrow(Signed<statement::Permit>),
    Wide(Signed<statement::wide::Permit>),
}

/// The voting server's receipt for a ballot with this device's N_e, of the election's profile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum AnyReceipt {
    Narrow(Signed<statement::Receipt>),
    Wide(Signed<statement::wide::Receipt>),
}

impl AnyReceipt {
    fn is_wide(&self) -> bool {
        matches!(self, Self::Wide(_))
    }

    /// The vote and the N_e (hex) the receipt names, for the screens.
    fn view(&self) -> ReceiptView {
        match self {
            Self::Narrow(r) => ReceiptView {
                vote: r.statement.vote,
                nullifier: r.statement.nullifier.to_hex(),
            },
            Self::Wide(r) => ReceiptView {
                vote: r.statement.vote,
                nullifier: r.statement.nullifier.to_hex(),
            },
        }
    }

    /// The signed receipt's JSON, exactly as the server sent it: the file the voter keeps (the verifier
    /// reads it, in either profile).
    fn file(&self) -> Result<String> {
        match self {
            Self::Narrow(r) => serde_json::to_string_pretty(r),
            Self::Wide(r) => serde_json::to_string_pretty(r),
        }
        .map_err(|_| Error::BadRecord)
    }
}

/// A checked tree of this session (not stored), over the election's profile's digests.
enum AnyTree {
    Narrow(MerkleTree<Digest>),
    Wide(MerkleTree<WideDigest>),
}

/// A signed result after its checks, of the election's profile. Its JSON is the statement's own (the two
/// profiles' results have the same fields; the receipt commitment is 64 or 120 hex characters).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum AnyResult {
    Narrow(statement::ElectionResult),
    Wide(statement::wide::ElectionResult),
}

impl AnyResult {
    /// Votes per choice, in manifest order (the blank vote last, if allowed).
    pub fn tally(&self) -> &[u32] {
        match self {
            Self::Narrow(r) => &r.tally,
            Self::Wide(r) => &r.tally,
        }
    }

    /// Ballots counted.
    pub fn valid_ballots(&self) -> u32 {
        match self {
            Self::Narrow(r) => r.valid_ballots,
            Self::Wide(r) => r.valid_ballots,
        }
    }
}

/// A proof profile as the device runs it: its values, bodies and checks ([`VoterProfile`]), its proofs
/// ([`VoterProofs`]), and how its permits, receipts and trees are kept among the other profile's.
trait Profile: VoterProfile + VoterProofs {
    fn wrap_permit(permit: Signed<Self::Permit>) -> AnyPermit;
    /// The permit, if it is of this profile.
    fn permit(permit: &AnyPermit) -> Option<&Signed<Self::Permit>>;
    fn wrap_receipt(receipt: Signed<Self::Receipt>) -> AnyReceipt;
    fn wrap_tree(tree: MerkleTree<Self::Digest>) -> AnyTree;
    /// The tree, if it is of this profile.
    fn tree(tree: &AnyTree) -> Option<&MerkleTree<Self::Digest>>;
    fn wrap_result(result: Self::ElectionResult) -> AnyResult;
}

impl Profile for Narrow {
    fn wrap_permit(permit: Signed<Self::Permit>) -> AnyPermit {
        AnyPermit::Narrow(permit)
    }

    fn permit(permit: &AnyPermit) -> Option<&Signed<Self::Permit>> {
        match permit {
            AnyPermit::Narrow(p) => Some(p),
            AnyPermit::Wide(_) => None,
        }
    }

    fn wrap_receipt(receipt: Signed<Self::Receipt>) -> AnyReceipt {
        AnyReceipt::Narrow(receipt)
    }

    fn wrap_tree(tree: MerkleTree<Self::Digest>) -> AnyTree {
        AnyTree::Narrow(tree)
    }

    fn tree(tree: &AnyTree) -> Option<&MerkleTree<Self::Digest>> {
        match tree {
            AnyTree::Narrow(t) => Some(t),
            AnyTree::Wide(_) => None,
        }
    }

    fn wrap_result(result: Self::ElectionResult) -> AnyResult {
        AnyResult::Narrow(result)
    }
}

impl Profile for Wide {
    fn wrap_permit(permit: Signed<Self::Permit>) -> AnyPermit {
        AnyPermit::Wide(permit)
    }

    fn permit(permit: &AnyPermit) -> Option<&Signed<Self::Permit>> {
        match permit {
            AnyPermit::Wide(p) => Some(p),
            AnyPermit::Narrow(_) => None,
        }
    }

    fn wrap_receipt(receipt: Signed<Self::Receipt>) -> AnyReceipt {
        AnyReceipt::Wide(receipt)
    }

    fn wrap_tree(tree: MerkleTree<Self::Digest>) -> AnyTree {
        AnyTree::Wide(tree)
    }

    fn tree(tree: &AnyTree) -> Option<&MerkleTree<Self::Digest>> {
        match tree {
            AnyTree::Wide(t) => Some(t),
            AnyTree::Narrow(_) => None,
        }
    }

    fn wrap_result(result: Self::ElectionResult) -> AnyResult {
        AnyResult::Wide(result)
    }
}

/// Runs `$self.$method::<P>($id, …)` with `P` the proof profile election `$id`'s manifest signed. The manifest
/// is the checked one every step uses ([`Device::manifest`]), so a step never runs in another profile.
macro_rules! by_profile {
    ($self:ident . $method:ident ($id:expr $(, $arg:expr)*)) => {{
        let id = $id;
        match $self.manifest(id)?.proof_profile {
            ProofProfile::BabyBear4 { .. } => $self.$method::<Narrow>(id $(, $arg)*),
            ProofProfile::BabyBear8 => $self.$method::<Wide>(id $(, $arg)*),
        }
    }};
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
        permit: AnyPermit,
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
    Counted(AnyReceipt),
    /// A ballot with this N_e counted that does not carry the vote this device sent (or it sent none):
    /// someone else holds s, or the voter voted from another device. The receipt is genuine.
    Other {
        sent: Option<Vote>,
        receipt: AnyReceipt,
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

impl Record {
    /// Whether the permit and the receipt kept here are of the profile the manifest signed. A record that
    /// mixes them was not written by this device: it is refused as damaged.
    fn fits_its_profile(&self) -> bool {
        let wide = self.manifest.manifest.proof_profile == ProofProfile::BabyBear8;
        let permit = match &self.commitment {
            CommitmentStep::Permitted { permit, .. } => {
                matches!(permit, AnyPermit::Wide(_)) == wide
            }
            _ => true,
        };
        let receipt = match &self.ballot {
            BallotStep::Counted(r) | BallotStep::Other { receipt: r, .. } => r.is_wide() == wide,
            _ => true,
        };
        permit && receipt
    }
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
    eligibility: Option<AnyTree>,
    voting: Option<AnyTree>,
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

/// [`answer`] for a body of the API with its version field.
fn body<T: Body>(status: u16, bytes: &[u8]) -> Result<T> {
    answer(status, bytes, T::version)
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

    /// Replaces the device's state by a decrypted [`Device::export`]. A record whose permits or receipts are
    /// not of their elections' profiles is refused, and the device stays as it was.
    pub fn import(&mut self, bytes: &[u8]) -> Result<()> {
        let mut stored: Stored = from_canonical_bytes(bytes).map_err(|_| Error::BadRecord)?;
        let secret = Secret::from_bytes(stored.secret);
        stored.secret.zeroize();
        if !stored.elections.values().all(Record::fits_its_profile) {
            return Err(Error::BadRecord);
        }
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

    /// This device's C_e for `id` in profile `P`.
    fn commitment<P: VoterProfile>(&self, id: &ElectionId) -> Result<P::Commitment> {
        Ok(P::commitment(&self.state()?.secret, id))
    }

    /// This device's N_e for `id` in profile `P`.
    fn nullifier<P: VoterProfile>(&self, id: &ElectionId) -> Result<P::Nullifier> {
        Ok(P::nullifier(&self.state()?.secret, id))
    }

    /// The checked tree of this session (`voting` or eligibility), in profile `P`.
    fn tree<P: Profile>(&self, id: &ElectionId, voting: bool) -> Result<&MerkleTree<P::Digest>> {
        let listed = self.listed.get(id).ok_or(Error::UnknownElection)?;
        let tree = if voting {
            &listed.voting
        } else {
            &listed.eligibility
        };
        tree.as_ref().and_then(P::tree).ok_or(Error::WrongStep)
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
        by_profile!(self.accept_eligibility_tree_as(id, status, body))
    }

    fn accept_eligibility_tree_as<P: Profile>(
        &mut self,
        id: &ElectionId,
        status: u16,
        bytes: &[u8],
    ) -> Result<()> {
        let published: P::EligibilityTree = body(status, bytes)?;
        let depth = self.manifest(id)?.tree_depth;
        let leaves = P::verify_eligibility_tree(&published, &self.anchors.edevlet, id, depth)?;
        let tree =
            MerkleTree::build_sorted(leaves, usize::from(depth)).map_err(|_| Error::WrongTree)?;
        let mine = P::eligibility_leaf(&self.state()?.secret, id);
        if tree.position(&mine).is_none() {
            return Err(Error::NotEligible);
        }
        self.listed
            .get_mut(id)
            .ok_or(Error::UnknownElection)?
            .eligibility = Some(P::wrap_tree(tree));
        Ok(())
    }

    /// Proof 1 (about half a second in BabyBear⁴, more in BabyBear⁸): this device's K is in the checked
    /// eligibility tree, C_e is its commitment. Does nothing if a proof is there already.
    pub fn prove_permit(&mut self, id: &ElectionId) -> Result<()> {
        by_profile!(self.prove_permit_as(id))
    }

    fn prove_permit_as<P: Profile>(&mut self, id: &ElectionId) -> Result<()> {
        match self.record(id)?.map(|r| &r.commitment) {
            None | Some(CommitmentStep::None | CommitmentStep::Rejected(_)) => {}
            Some(CommitmentStep::Accepted) => return Err(Error::WrongStep),
            Some(CommitmentStep::Proved(_) | CommitmentStep::Permitted { .. }) => return Ok(()),
        }
        let tree = self.tree::<P>(id, false)?;
        let secret = &self.state()?.secret;
        let leaf = P::eligibility_leaf(secret, id);
        let position = tree.position(&leaf).ok_or(Error::NotEligible)?;
        let path = tree.path(position).map_err(|_| Error::WrongTree)?;
        let proof =
            P::prove_permit(secret, id, &path, tree.root()).map_err(|_| Error::ProofFailed)?;
        self.record_mut(id)?.commitment = CommitmentStep::Proved(ProofBytes(proof));
        Ok(())
    }

    /// C_e and proof 1 to e-Devlet (it learns that some eligible voter asks, not who).
    pub fn permit_request(&self, id: &ElectionId) -> Result<Outgoing> {
        by_profile!(self.permit_request_as(id))
    }

    fn permit_request_as<P: Profile>(&self, id: &ElectionId) -> Result<Outgoing> {
        let Some(CommitmentStep::Proved(proof)) = self.record(id)?.map(|r| &r.commitment) else {
            return Err(Error::WrongStep);
        };
        let request = P::permit_request(*id, self.commitment::<P>(id)?, proof.clone());
        Outgoing::new::<P>(Target::Edevlet, "/v1/permits", &request)
    }

    /// e-Devlet's permit: its signature must be on this device's C_e for this election.
    pub fn permit_answer(&mut self, id: &ElectionId, status: u16, body: &[u8]) -> Result<()> {
        by_profile!(self.permit_answer_as(id, status, body))
    }

    fn permit_answer_as<P: Profile>(
        &mut self,
        id: &ElectionId,
        status: u16,
        bytes: &[u8],
    ) -> Result<()> {
        let response: P::PermitResponse = body(status, bytes)?;
        P::verify_permit(
            &response,
            &self.anchors.edevlet,
            id,
            &self.commitment::<P>(id)?,
        )?;
        let step = &mut self.record_mut(id)?.commitment;
        let CommitmentStep::Proved(proof) = step else {
            return Err(Error::WrongStep);
        };
        *step = CommitmentStep::Permitted {
            proof: core::mem::replace(proof, ProofBytes(Vec::new())),
            permit: P::wrap_permit(P::permit_of(response)),
        };
        Ok(())
    }

    /// C_e with its permit and proof 1 to the voting server.
    pub fn commitment_request(&self, id: &ElectionId) -> Result<Outgoing> {
        by_profile!(self.commitment_request_as(id))
    }

    fn commitment_request_as<P: Profile>(&self, id: &ElectionId) -> Result<Outgoing> {
        let Some(CommitmentStep::Permitted { proof, permit }) =
            self.record(id)?.map(|r| &r.commitment)
        else {
            return Err(Error::WrongStep);
        };
        // The record was checked against its manifest's profile when it was opened.
        let permit = P::permit(permit).ok_or(Error::BadRecord)?;
        let request = P::commitment_request(permit.clone(), proof.clone());
        Outgoing::new::<P>(Target::Voting, "/v1/commitments", &request)
    }

    pub fn commitment_status_request(&self, id: &ElectionId) -> Result<Outgoing> {
        by_profile!(self.commitment_status_request_as(id))
    }

    fn commitment_status_request_as<P: Profile>(&self, id: &ElectionId) -> Result<Outgoing> {
        let request = P::commitment_status_request(*id, self.commitment::<P>(id)?);
        Outgoing::new::<P>(Target::Voting, "/v1/commitments/status", &request)
    }

    /// The voting server's word on C_e, after sending it or asking for it. Returns whether it is decided.
    pub fn commitment_answer(&mut self, id: &ElectionId, status: u16, body: &[u8]) -> Result<bool> {
        by_profile!(self.commitment_answer_as(id, status, body))
    }

    fn commitment_answer_as<P: Profile>(
        &mut self,
        id: &ElectionId,
        status: u16,
        bytes: &[u8],
    ) -> Result<bool> {
        let response: P::CommitmentResponse = body(status, bytes)?;
        let (commitment, state) = P::commitment_state(&response);
        if commitment != self.commitment::<P>(id)? {
            return Err(Error::WrongValue);
        }
        let step = match state {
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
        by_profile!(self.accept_voting_tree_as(id, status, body))
    }

    fn accept_voting_tree_as<P: Profile>(
        &mut self,
        id: &ElectionId,
        status: u16,
        bytes: &[u8],
    ) -> Result<()> {
        let published: P::VotingTree = body(status, bytes)?;
        let depth = self.manifest(id)?.tree_depth;
        let leaves = P::verify_voting_tree(
            &published,
            &self.anchors.admin,
            id,
            depth,
            &self.anchors.edevlet,
        )?;
        let tree =
            MerkleTree::build_sorted(leaves, usize::from(depth)).map_err(|_| Error::WrongTree)?;
        let mine = P::commitment_digest(&self.commitment::<P>(id)?);
        if tree.position(&mine).is_none() {
            return Err(Error::NotInVotingTree);
        }
        self.listed
            .get_mut(id)
            .ok_or(Error::UnknownElection)?
            .voting = Some(P::wrap_tree(tree));
        Ok(())
    }

    /// Proof 2 (about half a second in BabyBear⁴, more in BabyBear⁸) for `vote`. From here on this is the
    /// voter's ballot: while it waits for a decision no other vote can be proved, so one device never sends
    /// two different votes.
    pub fn prove_ballot(&mut self, id: &ElectionId, vote: Vote) -> Result<()> {
        by_profile!(self.prove_ballot_as(id, vote))
    }

    fn prove_ballot_as<P: Profile>(&mut self, id: &ElectionId, vote: Vote) -> Result<()> {
        let manifest = self.manifest(id)?;
        if !manifest.is_valid_vote(vote) {
            return Err(Error::InvalidVote);
        }
        let choices = manifest.choice_count();
        match self.record(id)?.map(|r| &r.ballot) {
            None | Some(BallotStep::None | BallotStep::Rejected { .. }) => {}
            Some(_) => return Err(Error::WrongStep),
        }
        let tree = self.tree::<P>(id, true)?;
        let mine = P::commitment_digest(&self.commitment::<P>(id)?);
        let position = tree.position(&mine).ok_or(Error::NotInVotingTree)?;
        let path = tree.path(position).map_err(|_| Error::WrongTree)?;
        let proof = P::prove_ballot(&self.state()?.secret, id, &path, tree.root(), vote, choices)
            .map_err(|_| Error::ProofFailed)?;
        self.record_mut(id)?.ballot = BallotStep::Cast {
            vote,
            proof: ProofBytes(proof),
        };
        Ok(())
    }

    /// N_e, the vote and proof 2 to the voting server.
    pub fn ballot_request(&self, id: &ElectionId) -> Result<Outgoing> {
        by_profile!(self.ballot_request_as(id))
    }

    fn ballot_request_as<P: Profile>(&self, id: &ElectionId) -> Result<Outgoing> {
        let Some(BallotStep::Cast { vote, proof }) = self.record(id)?.map(|r| &r.ballot) else {
            return Err(Error::WrongStep);
        };
        let request = P::ballot_request(*id, self.nullifier::<P>(id)?, *vote, proof.clone());
        Outgoing::new::<P>(Target::Voting, "/v1/ballots", &request)
    }

    pub fn ballot_status_request(&self, id: &ElectionId) -> Result<Outgoing> {
        by_profile!(self.ballot_status_request_as(id))
    }

    fn ballot_status_request_as<P: Profile>(&self, id: &ElectionId) -> Result<Outgoing> {
        let request = P::ballot_status_request(*id, self.nullifier::<P>(id)?);
        Outgoing::new::<P>(Target::Voting, "/v1/ballots/status", &request)
    }

    /// The voting server's word on this N_e, after sending a ballot or asking. A counted ballot must come
    /// with a receipt the server signed for this election and N_e; if its vote is not the one this device
    /// sent, another ballot counted. Returns whether it is decided.
    pub fn ballot_answer(&mut self, id: &ElectionId, status: u16, body: &[u8]) -> Result<bool> {
        by_profile!(self.ballot_answer_as(id, status, body))
    }

    fn ballot_answer_as<P: Profile>(
        &mut self,
        id: &ElectionId,
        status: u16,
        bytes: &[u8],
    ) -> Result<bool> {
        let response: P::BallotResponse = body(status, bytes)?;
        let manifest = self.manifest(id)?;
        let nullifier = self.nullifier::<P>(id)?;
        let sent = match self.record(id)?.map(|r| &r.ballot) {
            Some(BallotStep::Cast { vote, .. }) => Some(*vote),
            None | Some(BallotStep::None | BallotStep::Rejected { .. }) => None,
            // Decided already: a later answer never changes a receipt the device holds.
            Some(BallotStep::Counted(_) | BallotStep::Other { .. }) => return Ok(true),
        };
        let (state, receipt) = P::ballot_state(&response);
        let step = match state {
            BallotState::Pending => return Ok(false),
            // Another ballot with this N_e came first: ask again to get its receipt.
            BallotState::Rejected(BallotRejection::Duplicate) => return Ok(false),
            BallotState::Rejected(reason) => match sent {
                Some(vote) => BallotStep::Rejected { vote, reason },
                // Not this device's ballot (an earlier one, or another device's): nothing changes.
                None => return Ok(true),
            },
            _ => {
                let receipt = receipt.ok_or(Error::MalformedAnswer)?;
                let counted = P::receipt_vote(&receipt.statement);
                if !manifest.is_valid_vote(counted) {
                    return Err(Error::WrongValue);
                }
                P::verify_receipt(&response, &manifest.keys.server, id, &nullifier, counted)?;
                let receipt = P::wrap_receipt(receipt.clone());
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
                receipt.file()
            }
            _ => Err(Error::WrongStep),
        }
    }

    // --- Survey ------------------------------------------------------------------------------------------------

    /// A survey answer (the ballot circuit again, docs/decisions.md, "Ankette başkasının adına yanıt"), once
    /// the result is final, for a ballot with this device's N_e that counted: its own, or another one ("my
    /// ballot is not counted as I cast it" is then the natural answer). Needs the voting tree of this session.
    pub fn prove_survey(&mut self, id: &ElectionId, answer: SurveyAnswer) -> Result<()> {
        by_profile!(self.prove_survey_as(id, answer))
    }

    fn prove_survey_as<P: Profile>(&mut self, id: &ElectionId, answer: SurveyAnswer) -> Result<()> {
        let choices = self.manifest(id)?.choice_count();
        match self.record(id)?.map(|r| &r.ballot) {
            Some(BallotStep::Counted(_) | BallotStep::Other { .. }) => {}
            _ => return Err(Error::WrongStep),
        }
        let listed = self.listed.get(id).ok_or(Error::UnknownElection)?;
        if listed.phase != ElectionPhase::Final {
            return Err(Error::WrongStep);
        }
        let tree = self.tree::<P>(id, true)?;
        let mine = P::commitment_digest(&self.commitment::<P>(id)?);
        let position = tree.position(&mine).ok_or(Error::NotInVotingTree)?;
        let path = tree.path(position).map_err(|_| Error::WrongTree)?;
        let transcript_answer = match answer {
            SurveyAnswer::Confirm => stark::SurveyAnswer::Confirm,
            SurveyAnswer::Dispute => stark::SurveyAnswer::Dispute,
        };
        let proof = P::prove_survey(
            &self.state()?.secret,
            id,
            &path,
            tree.root(),
            choices,
            transcript_answer,
        )
        .map_err(|_| Error::ProofFailed)?;
        self.listed
            .get_mut(id)
            .ok_or(Error::UnknownElection)?
            .survey = Some((answer, ProofBytes(proof)));
        Ok(())
    }

    /// The proven answer to the voting server, through the relay.
    pub fn survey_request(&self, id: &ElectionId) -> Result<Outgoing> {
        by_profile!(self.survey_request_as(id))
    }

    fn survey_request_as<P: Profile>(&self, id: &ElectionId) -> Result<Outgoing> {
        let (answer, proof) = self
            .listed
            .get(id)
            .and_then(|l| l.survey.as_ref())
            .ok_or(Error::WrongStep)?;
        let request = P::survey_request(*id, self.nullifier::<P>(id)?, *answer, proof.clone());
        Outgoing::new::<P>(Target::Voting, "/v1/survey", &request)
    }

    /// Which answer stands for this N_e, and whether it is the one just sent.
    pub fn survey_answer(&self, status: u16, body: &[u8]) -> Result<SurveyResponse> {
        answer(status, body, |r: &SurveyResponse| r.v)
    }

    // --- Result ------------------------------------------------------------------------------------------------

    /// The result, if the administration signed it and it fits the manifest.
    pub fn accept_result(&self, id: &ElectionId, status: u16, body: &[u8]) -> Result<AnyResult> {
        by_profile!(self.accept_result_as(id, status, body))
    }

    fn accept_result_as<P: Profile>(
        &self,
        id: &ElectionId,
        status: u16,
        bytes: &[u8],
    ) -> Result<AnyResult> {
        let response: P::ResultResponse = body(status, bytes)?;
        let result = P::verify_result(&response, &self.anchors.admin, self.manifest(id)?)?;
        Ok(P::wrap_result(result.clone()))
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
        let ballot = match record.map(|r| &r.ballot) {
            None | Some(BallotStep::None) => BallotView::None,
            Some(BallotStep::Cast { vote, .. }) => BallotView::Cast { vote: *vote },
            Some(BallotStep::Counted(r)) => BallotView::Counted { receipt: r.view() },
            Some(BallotStep::Other { sent, receipt: r }) => BallotView::Other {
                sent: *sent,
                receipt: r.view(),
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
            proof_profile: match m.proof_profile {
                ProofProfile::BabyBear4 { .. } => "babybear4",
                ProofProfile::BabyBear8 => "babybear8",
            },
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
    /// The signed proof profile: `babybear4` or `babybear8` (the screens name it and describe it).
    pub proof_profile: &'static str,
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
    /// N_e as hex: 64 characters in BabyBear⁴, 120 in BabyBear⁸ (the verification link carries it).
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

/// The in-memory services of the integration tests, for the unit test below.
#[cfg(test)]
#[path = "../tests/world/mod.rs"]
mod world;

#[cfg(test)]
mod tests {
    //! The record's profile check, which needs the private stored form. The election runs of both profiles
    //! are in `tests/device.rs`.

    use super::world::{World, election_id, key, manifest_for};
    use super::*;

    /// A stored record of one election with `profile`, the given permit and receipt.
    fn stored(profile: ProofProfile, permit: AnyPermit, receipt: AnyReceipt) -> Vec<u8> {
        let w = World::new();
        let manifest = manifest_for(profile).sign(&key(2)).unwrap();
        assert!(w.anchors().0 == key(2).public_key().to_base64());
        let record = Record {
            manifest,
            commitment: CommitmentStep::Permitted {
                proof: ProofBytes(vec![1]),
                permit,
            },
            ballot: BallotStep::Counted(receipt),
        };
        to_canonical_bytes(&Stored {
            secret: [5; 32],
            registration: None,
            elections: [(election_id(), record)].into(),
        })
        .unwrap()
    }

    #[test]
    fn a_record_whose_permit_or_receipt_is_of_another_profile_is_refused() {
        let id = election_id();
        let secret = Secret::from_bytes([5; 32]);
        let signer = key(9);
        let narrow_permit = AnyPermit::Narrow(
            Signed::sign(
                statement::Permit {
                    election_id: id,
                    commitment: secret.commitment(&id),
                },
                &signer,
            )
            .unwrap(),
        );
        let wide_permit = AnyPermit::Wide(
            Signed::sign(
                statement::wide::Permit {
                    election_id: id,
                    commitment: secret.commitment_wide(&id),
                },
                &signer,
            )
            .unwrap(),
        );
        let narrow_receipt = AnyReceipt::Narrow(
            Signed::sign(
                statement::Receipt::new(id, secret.nullifier(&id), Vote(0)),
                &signer,
            )
            .unwrap(),
        );
        let wide_receipt = AnyReceipt::Wide(
            Signed::sign(
                statement::wide::Receipt::new(id, secret.nullifier_wide(&id), Vote(0)),
                &signer,
            )
            .unwrap(),
        );
        let (admin, edevlet) = World::new().anchors();
        let mut d = Device::new(Anchors::from_base64(&admin, &edevlet).unwrap());
        let narrow = ProofProfile::BabyBear4 { group_size: 2 };
        let wide = ProofProfile::BabyBear8;

        // Each profile with its own permit and receipt opens.
        d.import(&stored(
            narrow,
            narrow_permit.clone(),
            narrow_receipt.clone(),
        ))
        .unwrap();
        d.import(&stored(wide, wide_permit.clone(), wide_receipt.clone()))
            .unwrap();
        let before = d.export().unwrap();

        // A permit or a receipt of the other profile: damaged, and the device stays as it was.
        for bytes in [
            stored(wide, narrow_permit.clone(), wide_receipt.clone()),
            stored(wide, wide_permit.clone(), narrow_receipt.clone()),
            stored(narrow, wide_permit, narrow_receipt),
            stored(narrow, narrow_permit, wide_receipt),
        ] {
            assert_eq!(d.import(&bytes), Err(Error::BadRecord));
        }
        assert_eq!(*d.export().unwrap(), *before);
    }
}
