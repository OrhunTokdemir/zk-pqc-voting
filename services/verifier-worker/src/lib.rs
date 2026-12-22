// SPDX-License-Identifier: MIT OR Apache-2.0

//! Verifier worker (phase 5; docs/decisions.md, "Faz 5"): takes `verify_commitment` and `verify_ballot`
//! jobs from the queue (crates/db `queue`), verifies, and decides.
//!
//! **Commitment** `{"id": n}`: e-Devlet's permit (signature under the manifest's e-Devlet key, for this
//! election and this C_e), the proof bytes (canonical), proof 1 against the stored eligibility root at
//! the manifest's depth. Then, under a lock on (election, C_e): `rejected` with the reason, or
//! `duplicate` if another copy of the C_e was accepted first, or `accepted`.
//!
//! **Ballot** `{"seq": n}`: proof 2 against the signed voting root, the manifest's depth and choices.
//! The answer is stored as `proof_valid`; then, under a lock on (election, N_e), the **decision chain**
//! runs over that N_e's pending ballots in sequence order (task.md §3.5):
//!
//! - an invalid proof is `rejected` (`invalid_proof`) at once: it never uses N_e up;
//! - a valid proof is decided only when every smaller-numbered ballot of the N_e is verified: the first
//!   valid one becomes `verified` with a receipt signed by the server;
//! - from then on every other pending ballot of the N_e is a `duplicate`. Its proof is not verified any more
//!   (`proof_valid` stays empty): whatever the answer, it could not change which ballot counts. Only a
//!   verification that is already running finishes, and changes nothing.
//!
//! So whichever verification finishes first, the valid ballot with the smallest sequence number counts.
//! The proof is verified before the lock is taken (it is the slow part and touches no row), so two
//! ballots of one N_e never wait on each other's row locks.
//!
//! Both follow the election's proof profile (docs/decisions.md, "Faz 11b"): a BabyBear⁸ election's permits,
//! roots and values are the wide ones and its proofs are checked with the BabyBear⁸ verifier; its receipts are
//! signed as BabyBear⁸ statements. The decision chain is the same for both.
//!
//! A job's writes and its removal from the queue commit together; a crash rolls both back and the job
//! is taken again. A database error puts the job back (`db_error`). Log lines are fixed texts: no N_e,
//! C_e, vote, proof or row number. Metrics ([`metrics`]) count decisions only after their job committed.

pub mod metrics;

use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use sqlx::PgConnection;
use tokio::task::JoinSet;
use zkv_circuits::ballot::BallotPublic;
use zkv_circuits::permit::PermitPublic;
use zkv_circuits::stark::{decode_canonical, verify_ballot, verify_permit};
use zkv_circuits::stark_bb8;
use zkv_core::codec::{from_canonical_bytes, to_canonical_bytes};
use zkv_core::derive::wide;
use zkv_core::field::{Digest, WideDigest};
use zkv_core::manifest::{ProofProfile, SignedManifest};
use zkv_core::statement::wide as wide_statement;
use zkv_core::statement::{EligibilityRoot, Permit, Receipt, Signed, VotingRoot};
use zkv_core::{Commitment, ElectionId, Nullifier, Vote};
use zkv_db::{Job, JobKind, Waiter};
use zkv_pq_crypto::mldsa::SigningKey;

use crate::metrics::{BALLOT_VERIFY, COMMITMENT_VERIFY, Decision, Phase, Stopwatch, profile_label};

/// The jobs this worker takes.
pub const KINDS: [JobKind; 2] = [JobKind::VerifyCommitment, JobKind::VerifyBallot];

/// Where log lines go (injected so that tests can read them all).
pub type Log = Arc<dyn Fn(&str) + Send + Sync>;

/// Log lines on standard error.
pub fn stderr_log() -> Log {
    Arc::new(|line| eprintln!("verifier-worker: {line}"))
}

/// What every task shares.
pub struct Worker {
    pub pool: sqlx::PgPool,
    /// The voting server's receipt key. Its public half must be the manifest's `keys.server`.
    pub signer: SigningKey,
    pub log: Log,
}

/// Why a job could not be finished; it goes back to the queue under this error kind.
#[derive(Debug)]
enum Failure {
    /// The database failed (connection, statement).
    Db,
    /// A stored row does not decode, or the configuration does not fit it (a fixed lowercase word).
    Row(&'static str),
}

impl From<sqlx::Error> for Failure {
    fn from(_: sqlx::Error) -> Self {
        Self::Db
    }
}

impl Failure {
    fn kind(&self) -> &'static str {
        match self {
            Self::Db => "db_error",
            Self::Row(kind) => kind,
        }
    }
}

/// A job payload: a row reference only.
#[derive(Deserialize)]
struct CommitmentJob {
    id: i64,
}

#[derive(Deserialize)]
struct BallotJob {
    seq: i64,
}

/// Runs `concurrency` tasks, each taking and finishing jobs, until the process ends. They share one
/// queue waiter (one listening connection): the pool needs `concurrency + 2` connections.
pub async fn run(worker: Arc<Worker>, concurrency: usize) -> Result<(), zkv_db::Error> {
    let waiter = Arc::new(Waiter::new(&worker.pool).await?);
    let mut tasks = JoinSet::new();
    for _ in 0..concurrency.max(1) {
        let (worker, waiter) = (worker.clone(), waiter.clone());
        tasks.spawn(async move {
            loop {
                match zkv_db::next_job(&worker.pool, &waiter, &KINDS).await {
                    Ok(job) => handle(&worker, job).await,
                    Err(_) => {
                        (worker.log)("taking a job failed (database); retrying");
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                }
            }
        });
    }
    while tasks.join_next().await.is_some() {}
    Ok(())
}

/// Takes one job if there is one and finishes it. `Ok(false)` if the queue had none. For tests and
/// tools; [`run`] is the service loop.
pub async fn process_one(worker: &Worker) -> Result<bool, zkv_db::Error> {
    match zkv_db::take(&worker.pool, &KINDS).await? {
        Some(job) => {
            handle(worker, job).await;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// What a job leaves for the metrics.
struct Trace {
    /// What it decided; counted only once its transaction committed.
    decisions: Vec<Decision>,
    /// Where its time went.
    watch: Stopwatch,
}

/// Finishes `job`: completes it, or puts it back with an error kind.
pub async fn handle(worker: &Worker, mut job: Job) {
    let mut trace = Trace {
        decisions: Vec::new(),
        watch: Stopwatch::start(job.take_time()),
    };
    let result = match job.kind() {
        JobKind::VerifyCommitment => match job.payload::<CommitmentJob>() {
            Ok(p) => commitment(job.conn(), p.id, &mut trace).await,
            Err(_) => Err(Failure::Row("bad_payload")),
        },
        JobKind::VerifyBallot => match job.payload::<BallotJob>() {
            Ok(p) => ballot(worker, job.conn(), p.seq, &mut trace).await,
            Err(_) => Err(Failure::Row("bad_payload")),
        },
        _ => Err(Failure::Row("wrong_kind")),
    };
    // What is left since the job's last lap: the end of its decision (nothing, for a row decided before).
    trace.watch.lap(Phase::Decide);
    let kind = job.kind();
    let finished = match result {
        Ok(()) => {
            let done = job.complete().await;
            if done.is_ok() {
                metrics::record(&trace.decisions);
            }
            done
        }
        Err(failure) => {
            (worker.log)(&format!("{kind}: {}; the job is retried", failure.kind()));
            metrics::JOB_RETRIES.inc(&[kind.as_str()]);
            job.retry(failure.kind()).await.map(drop)
        }
    };
    trace.watch.lap(Phase::Commit);
    trace.watch.observe(kind.as_str());
    if finished.is_err() {
        // The transaction is rolled back with the connection: the job is taken again later.
        (worker.log)(&format!("{kind}: finishing the job failed (database)"));
    }
}

/// Runs a CPU-bound verification on a blocking thread.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Failure> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| Failure::Row("verifier_panicked"))
}

fn digest(bytes: &[u8]) -> Result<Digest, Failure> {
    Digest::from_bytes(bytes).map_err(|_| Failure::Row("bad_row"))
}

fn wide_digest(bytes: &[u8]) -> Result<WideDigest, Failure> {
    WideDigest::from_bytes(bytes).map_err(|_| Failure::Row("bad_row"))
}

fn manifest(bytes: &[u8]) -> Result<SignedManifest, Failure> {
    SignedManifest::from_canonical_bytes(bytes).map_err(|_| Failure::Row("bad_row"))
}

/// A signed statement stored by the voting server after it checked it.
fn stored<T: zkv_core::statement::Statement>(bytes: Option<&[u8]>) -> Result<Signed<T>, Failure> {
    bytes
        .and_then(|b| from_canonical_bytes(b).ok())
        .ok_or(Failure::Row("bad_row"))
}

fn is_wide(m: &SignedManifest) -> bool {
    m.manifest.proof_profile == ProofProfile::BabyBear8
}

/// [`check_commitment`] for a BabyBear⁸ election: the wide permit and C_e, the BabyBear⁸ permit proof.
fn check_commitment_wide(
    permit: &[u8],
    proof: Option<&[u8]>,
    election: &SignedManifest,
    root: &Signed<wide_statement::EligibilityRoot>,
    commitment: wide::Commitment,
) -> Option<&'static str> {
    let m = &election.manifest;
    let Ok(permit) = from_canonical_bytes::<Signed<wide_statement::Permit>>(permit) else {
        return Some("bad_permit");
    };
    match permit.verify(&m.keys.e_devlet) {
        Ok(p) if p.election_id == m.election_id && p.commitment == commitment => {}
        _ => return Some("bad_permit"),
    }
    let Some(proof) = proof.and_then(stark_bb8::decode_canonical) else {
        return Some("malformed");
    };
    let public = stark_bb8::PermitPublic {
        eligibility_root: root.statement.root,
        election_id: m.election_id,
        commitment,
    };
    stark_bb8::verify_permit(&proof, &public, usize::from(m.tree_depth))
        .err()
        .map(|_| "invalid_proof")
}

/// [`check_ballot`] for a BabyBear⁸ election.
fn check_ballot_wide(
    proof: Option<&[u8]>,
    election: &SignedManifest,
    root: &Signed<wide_statement::VotingRoot>,
    nullifier: wide::Nullifier,
    vote: Vote,
) -> bool {
    let m = &election.manifest;
    let Some(proof) = proof.and_then(stark_bb8::decode_canonical) else {
        return false;
    };
    let public = stark_bb8::BallotPublic {
        voting_root: root.statement.root,
        election_id: m.election_id,
        nullifier,
        vote,
    };
    stark_bb8::verify_ballot(&proof, &public, usize::from(m.tree_depth), m.choice_count()).is_ok()
}

/// N_e of either profile, as the decision chain needs it: to sign the receipt of its counted ballot.
#[derive(Clone, Copy)]
enum ProfiledNullifier {
    Narrow(Nullifier),
    Wide(wide::Nullifier),
}

impl ProfiledNullifier {
    /// The canonical bytes of the signed receipt for this N_e and `vote`.
    fn receipt(self, election_id: ElectionId, vote: Vote, signer: &SigningKey) -> Option<Vec<u8>> {
        match self {
            Self::Narrow(n) => Signed::sign(Receipt::new(election_id, n, vote), signer)
                .and_then(|r| to_canonical_bytes(&r))
                .ok(),
            Self::Wide(n) => {
                Signed::sign(wide_statement::Receipt::new(election_id, n, vote), signer)
                    .and_then(|r| to_canonical_bytes(&r))
                    .ok()
            }
        }
    }
}

/// Why a commitment is refused (database names).
fn check_commitment(
    permit: &[u8],
    proof: Option<&[u8]>,
    election: &SignedManifest,
    root: &Signed<EligibilityRoot>,
    commitment: Commitment,
) -> Option<&'static str> {
    let m = &election.manifest;
    let Ok(permit) = from_canonical_bytes::<Signed<Permit>>(permit) else {
        return Some("bad_permit");
    };
    match permit.verify(&m.keys.e_devlet) {
        Ok(p) if p.election_id == m.election_id && p.commitment == commitment => {}
        _ => return Some("bad_permit"),
    }
    let Some(proof) = proof.and_then(decode_canonical) else {
        return Some("malformed");
    };
    let public = PermitPublic {
        eligibility_root: root.statement.root,
        election_id: m.election_id,
        commitment,
    };
    verify_permit(&proof, &public, usize::from(m.tree_depth))
        .err()
        .map(|_| "invalid_proof")
}

/// Decides commitment `id`.
async fn commitment(conn: &mut PgConnection, id: i64, trace: &mut Trace) -> Result<(), Failure> {
    type Row = (
        Vec<u8>,
        Vec<u8>,
        Vec<u8>,
        Option<Vec<u8>>,
        String,
        Vec<u8>,
        Option<Vec<u8>>,
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT c.election_id, c.commitment, c.permit, c.proof, c.state, e.manifest, \
                e.eligibility_root \
         FROM commitments c JOIN elections e USING (election_id) WHERE c.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    trace.watch.lap(Phase::Read);
    // Gone, or decided already (a job that ran twice): nothing to do.
    let Some((election, c, permit, proof, state, manifest_bytes, root)) = row else {
        return Ok(());
    };
    if state != "pending" {
        return Ok(());
    }
    let signed = manifest(&manifest_bytes)?;
    let refused = if is_wide(&signed) {
        let root: Signed<wide_statement::EligibilityRoot> = stored(root.as_deref())?;
        let commitment = wide::Commitment(wide_digest(&c)?);
        trace.watch.lap(Phase::Read);
        blocking(move || {
            COMMITMENT_VERIFY.time(&[profile_label(true)], || {
                check_commitment_wide(&permit, proof.as_deref(), &signed, &root, commitment)
            })
        })
        .await?
    } else {
        let root: Signed<EligibilityRoot> = stored(root.as_deref())?;
        let commitment = Commitment(digest(&c)?);
        trace.watch.lap(Phase::Read);
        blocking(move || {
            COMMITMENT_VERIFY.time(&[profile_label(false)], || {
                check_commitment(&permit, proof.as_deref(), &signed, &root, commitment)
            })
        })
        .await?
    };

    trace.watch.lap(Phase::Verify);

    // One decision at a time per (election, C_e): two copies verified at once cannot both be accepted.
    zkv_db::locks::commitment(conn, &election, &c).await?;
    let reason = match refused {
        Some(reason) => Some(reason),
        None => {
            let accepted: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM commitments \
                                WHERE election_id = $1 AND commitment = $2 AND state = 'accepted')",
            )
            .bind(&election)
            .bind(&c)
            .fetch_one(&mut *conn)
            .await?;
            accepted.then_some("duplicate")
        }
    };
    let updated = sqlx::query(
        "UPDATE commitments SET state = $2, reject_reason = $3 WHERE id = $1 AND state = 'pending'",
    )
    .bind(id)
    .bind(if reason.is_some() {
        "rejected"
    } else {
        "accepted"
    })
    .bind(reason)
    .execute(&mut *conn)
    .await?;
    if updated.rows_affected() == 1 {
        trace
            .decisions
            .push(Decision::Commitment(reason.unwrap_or("accepted")));
    }
    Ok(())
}

/// Whether ballot proof bytes prove (voting root, election, N_e, vote) for the manifest.
fn check_ballot(
    proof: Option<&[u8]>,
    election: &SignedManifest,
    root: &Signed<VotingRoot>,
    nullifier: Nullifier,
    vote: Vote,
) -> bool {
    let m = &election.manifest;
    let Some(proof) = proof.and_then(decode_canonical) else {
        return false;
    };
    let public = BallotPublic {
        voting_root: root.statement.root,
        election_id: m.election_id,
        nullifier,
        vote,
    };
    verify_ballot(&proof, &public, usize::from(m.tree_depth), m.choice_count()).is_ok()
}

/// Verifies ballot `seq` and runs the decision chain of its N_e.
async fn ballot(
    worker: &Worker,
    conn: &mut PgConnection,
    seq: i64,
    trace: &mut Trace,
) -> Result<(), Failure> {
    type Row = (
        Vec<u8>,
        Vec<u8>,
        i32,
        Option<Vec<u8>>,
        String,
        Option<bool>,
        Vec<u8>,
        Option<Vec<u8>>,
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT b.election_id, b.nullifier, b.vote, b.proof, b.state, b.proof_valid, e.manifest, \
                e.voting_root \
         FROM ballots b JOIN elections e USING (election_id) WHERE b.seq = $1",
    )
    .bind(seq)
    .fetch_optional(&mut *conn)
    .await?;
    trace.watch.lap(Phase::Read);
    let Some((election, n, vote, proof, state, known, manifest_bytes, root)) = row else {
        return Ok(());
    };
    if state != "pending" {
        return Ok(());
    }
    let signed = manifest(&manifest_bytes)?;
    // A receipt the devices could not verify is worse than none: refuse to sign with another key.
    if &signed.manifest.keys.server != worker.signer.public_key() {
        return Err(Failure::Row("wrong_server_key"));
    }
    let election_id = signed.manifest.election_id;
    let vote = Vote(u32::try_from(vote).map_err(|_| Failure::Row("bad_row"))?);
    let nullifier = if is_wide(&signed) {
        ProfiledNullifier::Wide(wide::Nullifier(wide_digest(&n)?))
    } else {
        ProfiledNullifier::Narrow(Nullifier(digest(&n)?))
    };
    // A counted ballot never stops counting, so this answer stays true without the lock: the chain below
    // then refuses this ballot, and verifying its proof would be wasted work.
    let valid = match known {
        Some(valid) => Some(valid),
        None if is_counted(conn, &election, &n).await? => None,
        None => {
            trace.watch.lap(Phase::Read);
            let valid = match nullifier {
                ProfiledNullifier::Narrow(nullifier) => {
                    let root: Signed<VotingRoot> = stored(root.as_deref())?;
                    blocking(move || {
                        BALLOT_VERIFY.time(&[profile_label(false)], || {
                            check_ballot(proof.as_deref(), &signed, &root, nullifier, vote)
                        })
                    })
                    .await?
                }
                ProfiledNullifier::Wide(nullifier) => {
                    let root: Signed<wide_statement::VotingRoot> = stored(root.as_deref())?;
                    blocking(move || {
                        BALLOT_VERIFY.time(&[profile_label(true)], || {
                            check_ballot_wide(proof.as_deref(), &signed, &root, nullifier, vote)
                        })
                    })
                    .await?
                }
            };
            trace.watch.lap(Phase::Verify);
            Some(valid)
        }
    };

    // Everything below happens one N_e at a time. The voting server records ballots under the same lock, so
    // no smaller-numbered ballot of this N_e is still on its way to the table.
    zkv_db::locks::nullifier(conn, &election, &n).await?;
    sqlx::query("UPDATE ballots SET proof_valid = $2 WHERE seq = $1 AND proof_valid IS NULL")
        .bind(seq)
        .bind(valid)
        .execute(&mut *conn)
        .await?;
    decide_chain(worker, conn, &election, &n, election_id, nullifier, trace).await
}

/// Whether a ballot of this N_e already counts.
async fn is_counted(conn: &mut PgConnection, election: &[u8], n: &[u8]) -> Result<bool, Failure> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ballots WHERE election_id = $1 AND nullifier = $2 \
                        AND state NOT IN ('pending', 'rejected'))",
    )
    .bind(election)
    .bind(n)
    .fetch_one(&mut *conn)
    .await?)
}

/// The decision chain of one N_e (see the module documentation). Runs under the N_e's lock.
async fn decide_chain(
    worker: &Worker,
    conn: &mut PgConnection,
    election: &[u8],
    n: &[u8],
    election_id: ElectionId,
    nullifier: ProfiledNullifier,
    trace: &mut Trace,
) -> Result<(), Failure> {
    let pending: Vec<(i64, i32, Option<bool>)> = sqlx::query_as(
        "SELECT seq, vote, proof_valid FROM ballots \
         WHERE election_id = $1 AND nullifier = $2 AND state = 'pending' ORDER BY seq",
    )
    .bind(election)
    .bind(n)
    .fetch_all(&mut *conn)
    .await?;
    let mut counted = is_counted(conn, election, n).await?;
    // Set once a smaller-numbered ballot is still unverified: valid ballots after it must wait.
    let mut blocked = false;
    for (seq, vote, valid) in pending {
        match valid {
            Some(false) => reject(conn, seq, "invalid_proof", trace).await?,
            // Verified or not: the N_e is used up.
            _ if counted => reject(conn, seq, "duplicate", trace).await?,
            None => blocked = true,
            Some(true) if blocked => {}
            Some(true) => {
                let vote = Vote(u32::try_from(vote).map_err(|_| Failure::Row("bad_row"))?);
                trace.watch.lap(Phase::Decide);
                let receipt = nullifier
                    .receipt(election_id, vote, &worker.signer)
                    .ok_or(Failure::Row("signing_failed"))?;
                trace.watch.lap(Phase::Sign);
                let updated = sqlx::query(
                    "UPDATE ballots SET state = 'verified', receipt = $2 \
                     WHERE seq = $1 AND state = 'pending'",
                )
                .bind(seq)
                .bind(&receipt)
                .execute(&mut *conn)
                .await?;
                if updated.rows_affected() == 1 {
                    trace.decisions.push(Decision::Ballot("verified"));
                }
                counted = true;
            }
        }
    }
    Ok(())
}

/// Refuses pending ballot `seq` for `reason`, and notes the decision if this call made it.
async fn reject(
    conn: &mut PgConnection,
    seq: i64,
    reason: &'static str,
    trace: &mut Trace,
) -> Result<(), Failure> {
    let updated = sqlx::query(
        "UPDATE ballots SET state = 'rejected', reject_reason = $2 WHERE seq = $1 AND state = 'pending'",
    )
    .bind(seq)
    .bind(reason)
    .execute(&mut *conn)
    .await?;
    if updated.rows_affected() == 1 {
        trace.decisions.push(Decision::Ballot(reason));
    }
    Ok(())
}
