// SPDX-License-Identifier: MIT OR Apache-2.0

//! One fake voter's device: the same requests, proofs and checks as the voter application.
//!
//! 1. **Registration** (before the cutoff): K to e-Devlet; the signed acknowledgement must name exactly
//!    this K ([`verify_registration_ack`]).
//! 2. **Commitment** (preparation): proof 1 against the downloaded and checked eligibility tree, the
//!    permit from e-Devlet (checked: [`verify_permit`]), then C_e with the permit and the proof to the
//!    voting server; the device asks for the decision until it is made.
//! 3. **Ballot** (voting): proof 2 against the checked voting tree, (N_e, vote, proof) to the voting
//!    server; the receipt must be signed by the server for exactly this election, N_e and vote
//!    ([`verify_receipt`]).
//!
//! Injections send what a faulty or dishonest device would, and record how the system answered.
//! Nothing here prints s, K, N_e or C_e.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use sha2::{Digest as _, Sha256};
use tokio::sync::Semaphore;
use zkv_api::edevlet::{
    Password, PermitRequest, PermitResponse, RegisterRequest, RegisterResponse, verify_permit,
    verify_registration_ack,
};
use zkv_api::publication::BallotProofItem;
use zkv_api::voting::{
    BallotRequest, BallotResponse, BallotState, BallotStatusRequest, CommitmentRequest,
    CommitmentResponse, CommitmentState, CommitmentStatusRequest, SurveyAnswer, SurveyRequest,
    SurveyResponse, verify_receipt,
};
use zkv_api::{API_VERSION, ProofBytes};
use zkv_circuits::stark::{
    self, BallotInput, PermitInput, SurveyInput, prove_ballot, prove_permit, prove_survey,
    serialize,
};
use zkv_core::merkle::MerkleTree;
use zkv_core::statement::{Permit, Receipt, Signed};
use zkv_core::{ElectionId, Nullifier, Secret, Vote};
use zkv_pq_crypto::mldsa::{PublicKey, Seed, SigningKey};

use crate::net::{Net, Target};
use crate::stats::Stage;

/// How long a device waits for a decision before giving up.
const DECISION_TIMEOUT: Duration = Duration::from_secs(300);
const POLL: Duration = Duration::from_millis(250);

/// Durations of a run by stage (milliseconds), and proof sizes. Only (stage, duration) and (kind, bytes)
/// are kept: nothing says whose.
#[derive(Clone, Default)]
pub struct Timings {
    durations: Arc<Mutex<Vec<(Stage, f64)>>>,
    sizes: Arc<Mutex<Vec<(Size, usize)>>>,
}

/// Sizes measured on the devices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    PermitProof,
    BallotProof,
}

impl Timings {
    pub fn add(&self, stage: Stage, d: Duration) {
        self.durations
            .lock()
            .expect("timings")
            .push((stage, d.as_secs_f64() * 1000.0));
    }

    pub fn size(&self, kind: Size, bytes: usize) {
        self.sizes.lock().expect("sizes").push((kind, bytes));
    }

    pub fn all(&self) -> Vec<(Stage, f64)> {
        self.durations.lock().expect("timings").clone()
    }

    /// (smallest, largest) size of `kind`, if any was measured.
    pub fn size_range(&self, kind: Size) -> Option<(usize, usize)> {
        let sizes = self.sizes.lock().expect("sizes");
        let mut it = sizes.iter().filter(|(k, _)| *k == kind).map(|(_, b)| *b);
        let first = it.next()?;
        Some(it.fold((first, first), |(lo, hi), b| (lo.min(b), hi.max(b))))
    }
}

/// What every device of a run shares (cheap to clone: one per voter task).
#[derive(Clone)]
pub struct Ctx {
    pub net: Arc<Net>,
    pub election: ElectionId,
    pub edevlet_key: Arc<PublicKey>,
    pub server_key: Arc<PublicKey>,
    pub choices: u32,
    pub timings: Timings,
    /// Proofs at once (CPU and memory).
    pub provers: Arc<Semaphore>,
    /// Requests in flight at once.
    pub requests: Arc<Semaphore>,
    /// Random wait of up to this many seconds before each voter request (0 in development).
    pub jitter_secs: f64,
    /// The first receipt that checked out, kept for the independent verifier's run.
    pub receipt: Arc<OnceLock<Signed<Receipt>>>,
}

/// One fake voter.
pub struct Voter {
    pub identity: String,
    pub password: String,
    pub secret: Secret,
}

impl std::fmt::Debug for Voter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Voter(..)")
    }
}

/// How a voter's commitment ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommitOutcome {
    Accepted,
    /// Rejected by the worker (reason) or refused at once (error code).
    Refused(String),
}

/// How a voter's ballot ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BallotOutcome {
    /// Counted, with a receipt that checked out. Carries the SHA-256 of the `ballot-proof` item the
    /// system must publish for it (`BallotProofItem` of exactly what was sent).
    Counted {
        item_sha256: [u8; 32],
    },
    Refused(String),
}

/// What a voter sends during voting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BallotPlan {
    Honest(Vote),
    /// A proof for `proved`, sent as `sent`; then a correct ballot for `proved`.
    InvalidProof {
        proved: Vote,
        sent: Vote,
    },
    /// A proof against a voting root that is not the election's; then a correct ballot.
    WrongRoot(Vote),
    /// `first` counts; then a second, valid ballot for `second` with the same N_e.
    Double {
        first: Vote,
        second: Vote,
    },
    /// Two valid ballots with the same N_e and different votes, sent at the same time, each after its
    /// own random wait (up to [`RACE_SPREAD`]): the server counts the one that reached it first and
    /// refuses the other (`duplicate`, or `conflict` if the first was already counted). Which one wins
    /// depends on the arrival order, so the expected tally takes the vote from the receipt.
    Race {
        a: Vote,
        b: Vote,
    },
}

/// Longest extra random wait before each ballot of a [`BallotPlan::Race`], also when `--jitter` is 0,
/// so that either ballot can arrive first. It is shorter than a decision (tens of milliseconds) on
/// purpose: often both ballots are pending together and the worker's sequential rule decides
/// (`duplicate`); otherwise the first is already counted when the second arrives (409). A run sees both.
pub const RACE_SPREAD: f64 = 0.05;

async fn jitter(secs: f64) {
    if secs > 0.0 {
        let mut b = [0u8; 4];
        let _ = getrandom_fill(&mut b);
        let frac = f64::from(u32::from_le_bytes(b)) / f64::from(u32::MAX);
        tokio::time::sleep(Duration::from_secs_f64(secs * frac)).await;
    }
}

/// Random bytes through the voter secret's generator (OS randomness).
fn getrandom_fill(out: &mut [u8]) -> Result<(), String> {
    let s = Secret::random().map_err(|e| e.to_string())?;
    let n = out.len().min(32);
    out[..n].copy_from_slice(&s.expose_bytes()[..n]);
    Ok(())
}

impl Ctx {
    async fn send(
        &self,
        target: Target,
        path: &str,
        body: &impl serde::Serialize,
    ) -> Result<crate::net::Answer, String> {
        jitter(self.jitter_secs).await;
        let _permit = self.requests.acquire().await.map_err(|e| e.to_string())?;
        let (answer, took) = self.net.voter_post(target, path, body).await?;
        self.timings.add(Stage::Request, took);
        Ok(answer)
    }

    /// Runs a proof on a blocking thread, within the proof limit, and times it.
    async fn prove<T: Send + 'static>(
        &self,
        stage: Stage,
        f: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let _permit = self.provers.acquire().await.map_err(|e| e.to_string())?;
        let started = Instant::now();
        let out = tokio::task::spawn_blocking(f)
            .await
            .map_err(|_| "proof task failed".to_owned())??;
        self.timings.add(stage, started.elapsed());
        Ok(out)
    }
}

/// Registers the voter's K with e-Devlet and checks the signed acknowledgement.
pub async fn register(
    net: &Net,
    v: &Voter,
    edevlet_key: &PublicKey,
    t: &Timings,
) -> Result<(), String> {
    let k = v.secret.registration_key();
    let kw = v.secret.registration_key_wide();
    let request = RegisterRequest {
        v: API_VERSION,
        identity: v.identity.clone(),
        password: Password::new(v.password.clone()),
        registration_key: k,
        registration_key_wide: kw,
    };
    let started = Instant::now();
    let answer = net
        .direct_post(&net.edevlet_identified, "/v1/registration", &request)
        .await?;
    t.add(Stage::Register, started.elapsed());
    if !answer.ok() {
        return Err(format!("registration refused: {}", answer.code()));
    }
    let response: RegisterResponse = answer.json()?;
    verify_registration_ack(&response, edevlet_key, &k, &kw)
        .map_err(|e| format!("registration acknowledgement: {e}"))
}

/// Proof 1, the permit and the commitment; `unsigned` sends the commitment with a permit e-Devlet never
/// signed (an injection) instead.
pub async fn commit(
    c: &Ctx,
    v: &Voter,
    eligibility: &Arc<MerkleTree>,
    unsigned: bool,
) -> Result<CommitOutcome, String> {
    let id = c.election;
    let commitment = v.secret.commitment(&id);
    let proof = {
        let (secret, tree) = (v.secret.clone(), eligibility.clone());
        c.prove(Stage::PermitProof, move || {
            let leaf = *secret.registration_key().eligibility_leaf(&id).digest();
            let position = tree.position(&leaf).ok_or("not in the eligibility tree")?;
            let path = tree.path(position).map_err(|e| e.to_string())?;
            let (proof, _) = prove_permit(&PermitInput {
                secret: &secret,
                election_id: &id,
                path: &path,
                eligibility_root: tree.root(),
            })
            .map_err(|e| e.to_string())?;
            Ok(serialize(&proof))
        })
        .await?
    };
    c.timings.size(Size::PermitProof, proof.len());

    let permit = if unsigned {
        // A permit "signed" by a key e-Devlet does not have.
        let forger = SigningKey::from_seed(&Seed::from_bytes(
            *Secret::random().map_err(|e| e.to_string())?.expose_bytes(),
        ))
        .map_err(|e| e.to_string())?;
        Signed::sign(
            Permit {
                election_id: id,
                commitment,
            },
            &forger,
        )
        .map_err(|e| e.to_string())?
    } else {
        let answer = c
            .send(
                Target::Edevlet,
                "/v1/permits",
                &PermitRequest {
                    v: API_VERSION,
                    election_id: id,
                    commitment,
                    proof: ProofBytes(proof.clone()),
                },
            )
            .await?;
        if !answer.ok() {
            return Ok(CommitOutcome::Refused(format!("permit_{}", answer.code())));
        }
        let response: PermitResponse = answer.json()?;
        verify_permit(&response, &c.edevlet_key, &id, &commitment)
            .map_err(|e| format!("permit: {e}"))?;
        response.permit
    };

    let started = Instant::now();
    let answer = c
        .send(
            Target::Voting,
            "/v1/commitments",
            &CommitmentRequest {
                v: API_VERSION,
                permit,
                proof: ProofBytes(proof),
            },
        )
        .await?;
    if !answer.ok() {
        return Ok(CommitOutcome::Refused(answer.code()));
    }
    let mut state = answer.json::<CommitmentResponse>()?.state;
    while state == CommitmentState::Pending {
        if started.elapsed() > DECISION_TIMEOUT {
            return Err("commitment: no decision in time".into());
        }
        tokio::time::sleep(POLL).await;
        let answer = c
            .send(
                Target::Voting,
                "/v1/commitments/status",
                &CommitmentStatusRequest {
                    v: API_VERSION,
                    election_id: id,
                    commitment,
                },
            )
            .await?;
        if !answer.ok() {
            return Ok(CommitOutcome::Refused(answer.code()));
        }
        state = answer.json::<CommitmentResponse>()?.state;
    }
    match state {
        CommitmentState::Accepted => {
            c.timings.add(Stage::CommitmentDecision, started.elapsed());
            Ok(CommitOutcome::Accepted)
        }
        CommitmentState::Rejected(r) => Ok(CommitOutcome::Refused(r.as_str().to_owned())),
        CommitmentState::Pending => unreachable!("loop ends when decided"),
    }
}

/// Proof 2 for `vote` against `tree` (its root may be the wrong one, for an injection).
pub(crate) async fn ballot_proof(
    c: &Ctx,
    v: &Voter,
    tree: &Arc<MerkleTree>,
    vote: Vote,
) -> Result<Vec<u8>, String> {
    let (secret, tree, id, choices) = (v.secret.clone(), tree.clone(), c.election, c.choices);
    c.prove(Stage::BallotProof, move || {
        let leaf = *secret.commitment(&id).digest();
        let position = tree.position(&leaf).ok_or("not in the voting tree")?;
        let path = tree.path(position).map_err(|e| e.to_string())?;
        let (proof, _) = prove_ballot(&BallotInput {
            secret: &secret,
            election_id: &id,
            path: &path,
            voting_root: tree.root(),
            vote,
            choices,
        })
        .map_err(|e| e.to_string())?;
        Ok(serialize(&proof))
    })
    .await
}

/// What a survey answer came back with: the answer that stands for the N_e and whether it is the one sent,
/// or the code it was refused with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SurveyOutcome {
    Stands { answer: SurveyAnswer, first: bool },
    Refused(String),
}

/// `v`'s survey proof for `answer`. Not timed: the survey is not one of the measured steps.
pub(crate) async fn survey_proof(
    c: &Ctx,
    v: &Voter,
    tree: &Arc<MerkleTree>,
    answer: SurveyAnswer,
) -> Result<Vec<u8>, String> {
    let (secret, tree, id, choices) = (v.secret.clone(), tree.clone(), c.election, c.choices);
    let _permit = c.provers.acquire().await.map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        let leaf = *secret.commitment(&id).digest();
        let position = tree.position(&leaf).ok_or("not in the voting tree")?;
        let path = tree.path(position).map_err(|e| e.to_string())?;
        let (proof, _) = prove_survey(&SurveyInput {
            secret: &secret,
            election_id: &id,
            path: &path,
            voting_root: tree.root(),
            choices,
            answer: match answer {
                SurveyAnswer::Confirm => stark::SurveyAnswer::Confirm,
                SurveyAnswer::Dispute => stark::SurveyAnswer::Dispute,
            },
        })
        .map_err(|e| e.to_string())?;
        Ok(serialize(&proof))
    })
    .await
    .map_err(|_| "proof task failed".to_owned())?
}

/// Sends a survey answer for `nullifier` with `proof`, which may be someone else's (an injection). A busy
/// server is asked again, as the voter application does.
pub(crate) async fn answer_survey(
    c: &Ctx,
    nullifier: Nullifier,
    answer: SurveyAnswer,
    proof: Vec<u8>,
) -> Result<SurveyOutcome, String> {
    let request = SurveyRequest {
        v: API_VERSION,
        election_id: c.election,
        nullifier,
        answer,
        proof: ProofBytes(proof),
    };
    let mut tries = 0;
    let a = loop {
        let a = c.send(Target::Voting, "/v1/survey", &request).await?;
        tries += 1;
        let busy = matches!(a.code().as_str(), "unavailable" | "rate_limited");
        if a.ok() || !busy || tries == 5 {
            break a;
        }
        tokio::time::sleep(POLL).await;
    };
    if !a.ok() {
        return Ok(SurveyOutcome::Refused(a.code()));
    }
    let r: SurveyResponse = a.json()?;
    Ok(SurveyOutcome::Stands {
        answer: r.answer,
        first: r.first,
    })
}

/// Sends one ballot and waits for its decision; a counted ballot's receipt is checked.
///
/// `rival` is the vote of another ballot with the same N_e sent at the same time ([`BallotPlan::Race`]).
/// The status endpoint answers per N_e, not per ballot: when the rival counted, the status shows the
/// rival's receipt, and this ballot is reported as the refused duplicate it is. Without a rival, a
/// receipt for another vote is an error.
async fn cast(
    c: &Ctx,
    nullifier: Nullifier,
    vote: Vote,
    proof: Vec<u8>,
    rival: Option<Vote>,
) -> Result<BallotOutcome, String> {
    let id = c.election;
    c.timings.size(Size::BallotProof, proof.len());
    let item = BallotProofItem {
        v: API_VERSION,
        election_id: id,
        nullifier,
        vote,
        proof: ProofBytes(proof.clone()),
    };
    let item_sha256: [u8; 32] = Sha256::digest(item.to_bytes()).into();
    let started = Instant::now();
    let answer = c
        .send(
            Target::Voting,
            "/v1/ballots",
            &BallotRequest {
                v: API_VERSION,
                election_id: id,
                nullifier,
                vote,
                proof: ProofBytes(proof),
            },
        )
        .await?;
    if !answer.ok() {
        return Ok(BallotOutcome::Refused(answer.code()));
    }
    let mut response: BallotResponse = answer.json()?;
    while response.state == BallotState::Pending {
        if started.elapsed() > DECISION_TIMEOUT {
            return Err("ballot: no decision in time".into());
        }
        tokio::time::sleep(POLL).await;
        let answer = c
            .send(
                Target::Voting,
                "/v1/ballots/status",
                &BallotStatusRequest {
                    v: API_VERSION,
                    election_id: id,
                    nullifier,
                },
            )
            .await?;
        if !answer.ok() {
            return Ok(BallotOutcome::Refused(answer.code()));
        }
        response = answer.json()?;
    }
    match response.state {
        BallotState::Rejected(r) => Ok(BallotOutcome::Refused(r.as_str().to_owned())),
        s if s.is_counted() => {
            match verify_receipt(&response, &c.server_key, &id, &nullifier, vote) {
                Ok(()) => {
                    c.timings.add(Stage::BallotDecision, started.elapsed());
                    if let Some(receipt) = &response.receipt {
                        let _ = c.receipt.set(receipt.clone()); // only the first one is kept
                    }
                    Ok(BallotOutcome::Counted { item_sha256 })
                }
                // The rival ballot of the same N_e counted (its receipt, signed by the server):
                // this one lost the race.
                Err(_)
                    if rival.is_some_and(|r| {
                        verify_receipt(&response, &c.server_key, &id, &nullifier, r).is_ok()
                    }) =>
                {
                    Ok(BallotOutcome::Refused("duplicate".into()))
                }
                Err(e) => Err(format!("receipt: {e}")),
            }
        }
        s => Err(format!("ballot: unexpected state {s:?}")),
    }
}

/// The voter's ballot(s) by `plan`; returns the outcome of each ballot sent, in order. `other_root`
/// is a tree whose root is not the election's (for [`BallotPlan::WrongRoot`]).
pub async fn vote(
    c: &Ctx,
    v: &Voter,
    tree: &Arc<MerkleTree>,
    other_root: &Arc<MerkleTree>,
    plan: BallotPlan,
) -> Result<Vec<BallotOutcome>, String> {
    let nullifier = v.secret.nullifier(&c.election);
    match plan {
        BallotPlan::Honest(vote) => {
            let proof = ballot_proof(c, v, tree, vote).await?;
            Ok(vec![cast(c, nullifier, vote, proof, None).await?])
        }
        // A refused ballot does not use N_e up: the device then sends a correct one, which counts.
        BallotPlan::InvalidProof { proved, sent } => {
            let proof = ballot_proof(c, v, tree, proved).await?;
            let bad = cast(c, nullifier, sent, proof, None).await?;
            let proof = ballot_proof(c, v, tree, proved).await?;
            Ok(vec![bad, cast(c, nullifier, proved, proof, None).await?])
        }
        BallotPlan::WrongRoot(vote) => {
            let proof = ballot_proof(c, v, other_root, vote).await?;
            let bad = cast(c, nullifier, vote, proof, None).await?;
            let proof = ballot_proof(c, v, tree, vote).await?;
            Ok(vec![bad, cast(c, nullifier, vote, proof, None).await?])
        }
        // Sequential: the second ballot is sent after the first was decided, so it meets the 409.
        BallotPlan::Double { first, second } => {
            let proof = ballot_proof(c, v, tree, first).await?;
            let a = cast(c, nullifier, first, proof, None).await?;
            let proof = ballot_proof(c, v, tree, second).await?;
            let b = cast(c, nullifier, second, proof, None).await?;
            Ok(vec![a, b])
        }
        // Concurrent: both proofs first, then both ballots at once, each after its own random wait, so
        // both can be pending together and either can reach the server first.
        BallotPlan::Race { a, b } => {
            let proof_a = ballot_proof(c, v, tree, a).await?;
            let proof_b = ballot_proof(c, v, tree, b).await?;
            let send = |vote: Vote, proof: Vec<u8>, rival: Vote| async move {
                jitter(RACE_SPREAD).await;
                cast(c, nullifier, vote, proof, Some(rival)).await
            };
            let (oa, ob) = tokio::join!(send(a, proof_a, b), send(b, proof_b, a));
            Ok(vec![oa?, ob?])
        }
    }
}
