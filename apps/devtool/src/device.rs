// SPDX-License-Identifier: MIT OR Apache-2.0

//! One fake voter's device: the same requests, proofs and checks as the voter application.
//!
//! 1. **Registration** (before the cutoff): K to e-Devlet; the signed acknowledgement must name exactly
//!    this K ([`verify_registration_ack`]).
//! 2. **Commitment** (preparation): proof 1 against the downloaded and checked eligibility tree, the
//!    permit from e-Devlet (checked: `VoterProfile::verify_permit`), then C_e with the permit and the proof to the
//!    voting server; the device asks for the decision until it is made.
//! 3. **Ballot** (voting): proof 2 against the checked voting tree, (N_e, vote, proof) to the voting
//!    server; the receipt must be signed by the server for exactly this election, N_e and vote
//!    (`VoterProfile::verify_receipt`).
//!
//! Injections send what a faulty or dishonest device would, and record how the system answered.
//! Nothing here prints s, K, N_e or C_e.
//!
//! A decision is timed from the moment the submission leaves the device ([`DecisionClock`]): devtool's limit of
//! requests in flight is this one machine's, not a voter's, so the wait for it is timed apart
//! (`Stage::RequestWait`).
//!
//! Every step is generic over the election's proof profile ([`Run`]): BabyBear⁴ or BabyBear⁸ values, bodies,
//! proofs and checks, and every anonymous request padded to the profile's OHTTP buckets ([`Ctx::buckets`]).
//! Registration sends both profiles' K, as the voter application does.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use sha2::{Digest as _, Sha256};
use tokio::sync::{Semaphore, SemaphorePermit};
use zkv_api::edevlet::{Password, RegisterRequest, RegisterResponse, verify_registration_ack};
use zkv_api::voting::{BallotState, CommitmentState, SurveyAnswer, SurveyResponse};
use zkv_api::{API_VERSION, ProofBytes};
use zkv_circuits::stark;
use zkv_core::merkle::MerkleTree;
use zkv_core::statement::Signed;
use zkv_core::{ElectionId, Secret, Vote};
use zkv_pq_crypto::mldsa::{PublicKey, Seed, SigningKey};

use crate::net::{Net, Target};
use crate::profile::Run;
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
    /// A sent ballot's Arweave item (`BallotProofItem`: the proof with its election, N_e and vote).
    BallotItem,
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

    /// How many sizes of `kind` were measured and their sum, bytes.
    pub fn size_total(&self, kind: Size) -> (usize, u64) {
        let sizes = self.sizes.lock().expect("sizes");
        sizes
            .iter()
            .filter(|(k, _)| *k == kind)
            .fold((0, 0), |(n, sum), (_, b)| (n + 1, sum + *b as u64))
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
    /// OHTTP buckets every anonymous request is padded to: the election's profile's
    /// (`VoterProfile::REQUEST_BUCKETS`), as the voter application pads them.
    pub buckets: usize,
    /// The first receipt that checked out, as the voter application saves it (the signed receipt's JSON),
    /// kept for the independent verifier's run.
    pub receipt: Arc<OnceLock<String>>,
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
        /// The item's length, bytes.
        item_bytes: usize,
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

/// How long a decision took, as a voter's own device would see it: from sending the submission to the answer
/// that carries the decision, the waits between two status queries included. What devtool itself adds before a
/// request leaves is taken off: the random wait (`--jitter`) and the wait for one of the
/// [`crate::limits::MAX_IN_FLIGHT`] places, which every fake voter of this machine shares and no real voter has.
struct DecisionClock {
    started: Instant,
    /// devtool's own waits since then.
    held_back: Duration,
}

impl DecisionClock {
    fn start() -> Self {
        Self {
            started: Instant::now(),
            held_back: Duration::ZERO,
        }
    }

    /// The decision's time so far.
    fn decision(&self) -> Duration {
        self.started.elapsed().saturating_sub(self.held_back)
    }

    /// Real time since the start, whatever it was spent on (for giving up).
    fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }
}

/// The two waits devtool adds before a request leaves: the random one, then the one for a place among the
/// requests in flight. The second is a stage of its own; both are taken off `clock`.
async fn take_place<'a>(
    clock: &mut DecisionClock,
    jitter_secs: f64,
    requests: &'a Semaphore,
    timings: &Timings,
) -> Result<SemaphorePermit<'a>, String> {
    let ready = Instant::now();
    jitter(jitter_secs).await;
    let queued = Instant::now();
    let place = requests.acquire().await.map_err(|e| e.to_string())?;
    timings.add(Stage::RequestWait, queued.elapsed());
    clock.held_back += ready.elapsed();
    Ok(place)
}

impl Ctx {
    async fn send(
        &self,
        target: Target,
        path: &str,
        body: &impl serde::Serialize,
    ) -> Result<crate::net::Answer, String> {
        // Not part of a decision: nothing is taken off a clock.
        let mut unused = DecisionClock::start();
        self.send_timed(&mut unused, target, path, body).await
    }

    /// Sends one request of a submission whose decision `clock` times.
    async fn send_timed(
        &self,
        clock: &mut DecisionClock,
        target: Target,
        path: &str,
        body: &impl serde::Serialize,
    ) -> Result<crate::net::Answer, String> {
        let _place = take_place(clock, self.jitter_secs, &self.requests, &self.timings).await?;
        let (answer, took) = self
            .net
            .voter_post(target, path, body, self.buckets)
            .await?;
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
pub async fn commit<P: Run>(
    c: &Ctx,
    v: &Voter,
    eligibility: &Arc<MerkleTree<P::Digest>>,
    unsigned: bool,
) -> Result<CommitOutcome, String> {
    let id = c.election;
    let commitment = P::commitment(&v.secret, &id);
    let proof = {
        let (secret, tree) = (v.secret.clone(), eligibility.clone());
        c.prove(Stage::PermitProof, move || {
            let leaf = P::eligibility_leaf(&secret, &id);
            let position = tree.position(&leaf).ok_or("not in the eligibility tree")?;
            let path = tree.path(position).map_err(|e| e.to_string())?;
            P::prove_permit(&secret, &id, &path, tree.root()).map_err(|e| e.to_string())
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
        Signed::sign(P::permit(id, commitment), &forger).map_err(|e| e.to_string())?
    } else {
        let request = P::permit_request(id, commitment, ProofBytes(proof.clone()));
        let answer = c.send(Target::Edevlet, "/v1/permits", &request).await?;
        if !answer.ok() {
            return Ok(CommitOutcome::Refused(format!("permit_{}", answer.code())));
        }
        let response: P::PermitResponse = answer.json()?;
        P::verify_permit(&response, &c.edevlet_key, &id, &commitment)
            .map_err(|e| format!("permit: {e}"))?;
        P::permit_of(response)
    };

    let request = P::commitment_request(permit, ProofBytes(proof));
    let mut clock = DecisionClock::start();
    let answer = c
        .send_timed(&mut clock, Target::Voting, "/v1/commitments", &request)
        .await?;
    if !answer.ok() {
        return Ok(CommitOutcome::Refused(answer.code()));
    }
    let mut state = P::commitment_state(&answer.json::<P::CommitmentResponse>()?).1;
    while state == CommitmentState::Pending {
        if clock.elapsed() > DECISION_TIMEOUT {
            return Err("commitment: no decision in time".into());
        }
        tokio::time::sleep(POLL).await;
        let request = P::commitment_status_request(id, commitment);
        let answer = c
            .send_timed(
                &mut clock,
                Target::Voting,
                "/v1/commitments/status",
                &request,
            )
            .await?;
        if !answer.ok() {
            return Ok(CommitOutcome::Refused(answer.code()));
        }
        state = P::commitment_state(&answer.json::<P::CommitmentResponse>()?).1;
    }
    match state {
        CommitmentState::Accepted => {
            c.timings.add(Stage::CommitmentDecision, clock.decision());
            Ok(CommitOutcome::Accepted)
        }
        CommitmentState::Rejected(r) => Ok(CommitOutcome::Refused(r.as_str().to_owned())),
        CommitmentState::Pending => unreachable!("loop ends when decided"),
    }
}

/// Proof 2 for `vote` against `tree` (its root may be the wrong one, for an injection).
pub(crate) async fn ballot_proof<P: Run>(
    c: &Ctx,
    v: &Voter,
    tree: &Arc<MerkleTree<P::Digest>>,
    vote: Vote,
) -> Result<Vec<u8>, String> {
    let (secret, tree, id, choices) = (v.secret.clone(), tree.clone(), c.election, c.choices);
    c.prove(Stage::BallotProof, move || {
        let leaf = P::commitment_digest(&P::commitment(&secret, &id));
        let position = tree.position(&leaf).ok_or("not in the voting tree")?;
        let path = tree.path(position).map_err(|e| e.to_string())?;
        P::prove_ballot(&secret, &id, &path, tree.root(), vote, choices).map_err(|e| e.to_string())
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
pub(crate) async fn survey_proof<P: Run>(
    c: &Ctx,
    v: &Voter,
    tree: &Arc<MerkleTree<P::Digest>>,
    answer: SurveyAnswer,
) -> Result<Vec<u8>, String> {
    let (secret, tree, id, choices) = (v.secret.clone(), tree.clone(), c.election, c.choices);
    let _permit = c.provers.acquire().await.map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        let leaf = P::commitment_digest(&P::commitment(&secret, &id));
        let position = tree.position(&leaf).ok_or("not in the voting tree")?;
        let path = tree.path(position).map_err(|e| e.to_string())?;
        let answer = match answer {
            SurveyAnswer::Confirm => stark::SurveyAnswer::Confirm,
            SurveyAnswer::Dispute => stark::SurveyAnswer::Dispute,
        };
        P::prove_survey(&secret, &id, &path, tree.root(), choices, answer)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|_| "proof task failed".to_owned())?
}

/// Sends a survey answer for `nullifier` with `proof`, which may be someone else's (an injection). A busy
/// server is asked again, as the voter application does.
pub(crate) async fn answer_survey<P: Run>(
    c: &Ctx,
    nullifier: P::Nullifier,
    answer: SurveyAnswer,
    proof: Vec<u8>,
) -> Result<SurveyOutcome, String> {
    let request = P::survey_request(c.election, nullifier, answer, ProofBytes(proof));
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
async fn cast<P: Run>(
    c: &Ctx,
    nullifier: P::Nullifier,
    vote: Vote,
    proof: Vec<u8>,
    rival: Option<Vote>,
) -> Result<BallotOutcome, String> {
    let id = c.election;
    c.timings.size(Size::BallotProof, proof.len());
    let item = P::ballot_item(id, nullifier, vote, proof.clone());
    let item_bytes = item.len();
    c.timings.size(Size::BallotItem, item_bytes);
    let item_sha256: [u8; 32] = Sha256::digest(&item).into();
    drop(item);
    let request = P::ballot_request(id, nullifier, vote, ProofBytes(proof));
    let mut clock = DecisionClock::start();
    let answer = c
        .send_timed(&mut clock, Target::Voting, "/v1/ballots", &request)
        .await?;
    if !answer.ok() {
        return Ok(BallotOutcome::Refused(answer.code()));
    }
    let mut response: P::BallotResponse = answer.json()?;
    while P::ballot_state(&response).0 == BallotState::Pending {
        if clock.elapsed() > DECISION_TIMEOUT {
            return Err("ballot: no decision in time".into());
        }
        tokio::time::sleep(POLL).await;
        let request = P::ballot_status_request(id, nullifier);
        let answer = c
            .send_timed(&mut clock, Target::Voting, "/v1/ballots/status", &request)
            .await?;
        if !answer.ok() {
            return Ok(BallotOutcome::Refused(answer.code()));
        }
        response = answer.json()?;
    }
    let (state, receipt) = P::ballot_state(&response);
    match state {
        BallotState::Rejected(r) => Ok(BallotOutcome::Refused(r.as_str().to_owned())),
        s if s.is_counted() => {
            match P::verify_receipt(&response, &c.server_key, &id, &nullifier, vote) {
                Ok(()) => {
                    c.timings.add(Stage::BallotDecision, clock.decision());
                    if let Some(receipt) = receipt
                        && let Ok(json) = serde_json::to_string_pretty(receipt)
                    {
                        let _ = c.receipt.set(json); // only the first one is kept
                    }
                    Ok(BallotOutcome::Counted {
                        item_sha256,
                        item_bytes,
                    })
                }
                // The rival ballot of the same N_e counted (its receipt, signed by the server):
                // this one lost the race.
                Err(_)
                    if rival.is_some_and(|r| {
                        P::verify_receipt(&response, &c.server_key, &id, &nullifier, r).is_ok()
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
pub async fn vote<P: Run>(
    c: &Ctx,
    v: &Voter,
    tree: &Arc<MerkleTree<P::Digest>>,
    other_root: &Arc<MerkleTree<P::Digest>>,
    plan: BallotPlan,
) -> Result<Vec<BallotOutcome>, String> {
    let nullifier = P::nullifier(&v.secret, &c.election);
    match plan {
        BallotPlan::Honest(vote) => {
            let proof = ballot_proof::<P>(c, v, tree, vote).await?;
            Ok(vec![cast::<P>(c, nullifier, vote, proof, None).await?])
        }
        // A refused ballot does not use N_e up: the device then sends a correct one, which counts.
        BallotPlan::InvalidProof { proved, sent } => {
            let proof = ballot_proof::<P>(c, v, tree, proved).await?;
            let bad = cast::<P>(c, nullifier, sent, proof, None).await?;
            let proof = ballot_proof::<P>(c, v, tree, proved).await?;
            Ok(vec![
                bad,
                cast::<P>(c, nullifier, proved, proof, None).await?,
            ])
        }
        BallotPlan::WrongRoot(vote) => {
            let proof = ballot_proof::<P>(c, v, other_root, vote).await?;
            let bad = cast::<P>(c, nullifier, vote, proof, None).await?;
            let proof = ballot_proof::<P>(c, v, tree, vote).await?;
            Ok(vec![bad, cast::<P>(c, nullifier, vote, proof, None).await?])
        }
        // Sequential: the second ballot is sent after the first was decided, so it meets the 409.
        BallotPlan::Double { first, second } => {
            let proof = ballot_proof::<P>(c, v, tree, first).await?;
            let a = cast::<P>(c, nullifier, first, proof, None).await?;
            let proof = ballot_proof::<P>(c, v, tree, second).await?;
            let b = cast::<P>(c, nullifier, second, proof, None).await?;
            Ok(vec![a, b])
        }
        // Concurrent: both proofs first, then both ballots at once, each after its own random wait, so
        // both can be pending together and either can reach the server first.
        BallotPlan::Race { a, b } => {
            let proof_a = ballot_proof::<P>(c, v, tree, a).await?;
            let proof_b = ballot_proof::<P>(c, v, tree, b).await?;
            let send = |vote: Vote, proof: Vec<u8>, rival: Vote| async move {
                jitter(RACE_SPREAD).await;
                cast::<P>(c, nullifier, vote, proof, Some(rival)).await
            };
            let (oa, ob) = tokio::join!(send(a, proof_a, b), send(b, proof_b, a));
            Ok(vec![oa?, ob?])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wait for a place among devtool's requests is in its own stage and not in the decision's time.
    #[tokio::test]
    async fn a_decision_is_timed_without_devtools_own_queue() {
        const HELD: Duration = Duration::from_millis(60);
        let (requests, timings) = (Arc::new(Semaphore::new(1)), Timings::default());
        // Another device holds the only place for a while.
        let place = requests.clone().acquire_owned().await.unwrap();
        tokio::spawn(async move {
            tokio::time::sleep(HELD).await;
            drop(place);
        });
        let mut clock = DecisionClock::start();
        let place = take_place(&mut clock, 0.0, &requests, &timings)
            .await
            .unwrap();
        // The timer has millisecond steps: it may fire a little early.
        let least = HELD - Duration::from_millis(5);
        assert!(clock.held_back >= least);
        assert!(clock.elapsed() >= clock.held_back);
        // A second request of the same decision (a status query) adds its own wait.
        drop(place);
        let before = clock.held_back;
        let _place = take_place(&mut clock, 0.0, &requests, &timings)
            .await
            .unwrap();
        assert!(clock.held_back >= before);
        assert!(clock.decision() <= clock.elapsed() - least);
        let waits = timings.all();
        assert_eq!(waits.len(), 2);
        assert!(waits.iter().all(|w| w.0 == Stage::RequestWait));
        assert!(waits.iter().any(|w| w.1 >= least.as_secs_f64() * 1000.0));
    }
}
