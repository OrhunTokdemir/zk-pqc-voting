// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the panel shows of the published elections: phase, gates, counts and publication. Every answer is
//! made of totals, never of one voter's row. One request changes something: the approval of more spending on
//! Sepolia.

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use sqlx::PgPool;
use zkv_api::admin::{
    AllowSpendingRequest, ElectionDetail, ElectionProgress, ElectionReport, ElectionSummaries,
    ElectionSummary, Gates, ProgressEntry, ReportTotals, ReportTransaction, ReportUploads,
    SignatureGate, SignedResult, SpendingLimit, SubmissionCounts, SurveyCounts, TallyResponse,
};
use zkv_api::voting::ElectionPhase;
use zkv_api::{API_VERSION, Ack, ErrorCode};
use zkv_core::ElectionId;
use zkv_core::codec::from_canonical_bytes;
use zkv_core::manifest::{Manifest, ProofProfile, SignedManifest};
use zkv_core::statement::{EligibilityRoot, PreparationEnd, Signed};
use zkv_db::audit::{self, Action};
use zkv_db::progress;
use zkv_db::spending;
use zkv_db::voting::{self, Counts};
use zkv_net::http::error::{AppError, AppResult};
use zkv_net::http::parse_body;

use crate::AppState;
use crate::drafts::parse_election_id;

/// Elections listed at most (newest first).
const MAX_LISTED: i64 = 200;
/// Notes of one election's progress in one answer (newest first).
const MAX_NOTES: i64 = 200;

/// One election's row with what its gates wait for.
#[derive(sqlx::FromRow)]
struct Row {
    manifest: Vec<u8>,
    phase: String,
    eligibility_root: Option<Vec<u8>>,
    preparation_end_signed: Option<Vec<u8>>,
    root_signed: bool,
    tree_frozen: bool,
    /// NULL: not aggregated yet.
    result_signed: Option<bool>,
}

macro_rules! select_election {
    ($rest:literal) => {
        concat!(
            "SELECT e.manifest, e.phase, e.eligibility_root, e.preparation_end_signed, \
                    e.voting_root IS NOT NULL AS root_signed, \
                    EXISTS (SELECT 1 FROM voting_trees t WHERE t.election_id = e.election_id) \
                      AS tree_frozen, \
                    (SELECT r.signed_result IS NOT NULL FROM results r \
                     WHERE r.election_id = e.election_id) AS result_signed \
             FROM elections e ",
            $rest
        )
    };
}

/// A [`Row`], decoded.
pub struct Election {
    pub manifest: Manifest,
    pub phase: ElectionPhase,
    pub eligible: Option<u32>,
    pub preparation_end: Option<u64>,
    pub gates: Gates,
}

impl Row {
    fn decode(self) -> AppResult<Election> {
        let bad = |_| AppError::internal();
        let gate = |ready: bool, signed: bool| match (ready, signed) {
            (_, true) => SignatureGate::Signed,
            (true, false) => SignatureGate::Waiting,
            (false, false) => SignatureGate::NotReady,
        };
        let manifest = SignedManifest::from_canonical_bytes(&self.manifest)
            .map_err(bad)?
            .manifest;
        // e-Devlet's root is of the election's profile: its leaf count is all the panel needs.
        let leaf_count = |b: &[u8]| match manifest.proof_profile {
            ProofProfile::BabyBear4 { .. } => {
                from_canonical_bytes::<Signed<EligibilityRoot>>(b).map(|r| r.statement.leaf_count)
            }
            ProofProfile::BabyBear8 => {
                from_canonical_bytes::<Signed<zkv_core::statement::wide::EligibilityRoot>>(b)
                    .map(|r| r.statement.leaf_count)
            }
        };
        Ok(Election {
            phase: ElectionPhase::from_name(&self.phase).ok_or_else(AppError::internal)?,
            eligible: self
                .eligibility_root
                .map(|b| leaf_count(&b))
                .transpose()
                .map_err(bad)?,
            manifest,
            preparation_end: self
                .preparation_end_signed
                .map(|b| from_canonical_bytes::<Signed<PreparationEnd>>(&b))
                .transpose()
                .map_err(bad)?
                .map(|e| e.statement.ends_at),
            gates: Gates {
                voting_root: gate(self.tree_frozen, self.root_signed),
                result: gate(
                    self.result_signed.is_some(),
                    self.result_signed == Some(true),
                ),
            },
        })
    }
}

/// The election, or 404.
pub async fn load(pool: &PgPool, id: &ElectionId) -> AppResult<Election> {
    let row: Option<Row> = sqlx::query_as(select_election!("WHERE e.election_id = $1"))
        .bind(id.to_bytes().as_slice())
        .fetch_optional(pool)
        .await?;
    row.ok_or_else(AppError::not_found)?.decode()
}

impl Election {
    /// Closed: nobody votes any more, so numbers per candidate may be shown.
    pub fn closed(&self) -> bool {
        matches!(self.phase, ElectionPhase::Counting | ElectionPhase::Final)
    }
}

/// The one refusal of everything that tells numbers per candidate before the election is closed.
pub fn not_closed() -> AppError {
    AppError::new(
        ErrorCode::Forbidden,
        "the count is shown only after the election is closed",
    )
}

/// `GET /v1/admin/elections`.
pub async fn list(State(state): State<Arc<AppState>>) -> AppResult<Json<ElectionSummaries>> {
    let rows: Vec<Row> = sqlx::query_as(select_election!(
        "ORDER BY e.voting_end DESC, e.election_id LIMIT $1"
    ))
    .bind(MAX_LISTED)
    .fetch_all(&state.pool)
    .await?;
    let elections = rows
        .into_iter()
        .map(|row| {
            let e = row.decode()?;
            Ok(ElectionSummary {
                election_id: e.manifest.election_id,
                name: e.manifest.name,
                phase: e.phase,
                schedule: e.manifest.schedule,
                preparation_end: e.preparation_end,
                gates: e.gates,
            })
        })
        .collect::<AppResult<_>>()?;
    Ok(Json(ElectionSummaries {
        v: API_VERSION,
        elections,
    }))
}

fn submissions(c: Counts) -> SubmissionCounts {
    let n = |n: i64| u64::try_from(n).unwrap_or(0);
    SubmissionCounts {
        pending: n(c.pending),
        accepted: n(c.accepted),
        rejected: c.rejected.into_iter().map(|(k, v)| (k, n(v))).collect(),
    }
}

/// `GET /v1/admin/elections/{election_id}`.
pub async fn detail(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Json<ElectionDetail>> {
    let id = parse_election_id(&election_id)?;
    let e = load(&state.pool, &id).await?;
    let bad = |_| AppError::internal();
    let turnout = voting::turnout(&state.pool, &id.to_bytes())
        .await
        .map_err(bad)?;
    let publication = voting::publication(&state.pool, &id).await.map_err(bad)?;
    let limit = spending::limit(&state.pool, &id.to_bytes())
        .await
        .map_err(bad)?;
    Ok(Json(ElectionDetail {
        v: API_VERSION,
        manifest: e.manifest,
        phase: e.phase,
        preparation_end: e.preparation_end,
        gates: e.gates,
        eligible: e.eligible,
        commitments: submissions(turnout.commitments),
        ballots: submissions(turnout.ballots),
        publication,
        spending: limit.map(|l| SpendingLimit {
            limit_wei: l.limit_wei.to_string(),
            spent_wei: l.spent_wei.to_string(),
            needed_wei: l.needed_wei.map(|n| n.to_string()),
            step_wei: state.sepolia_step_wei.to_string(),
        }),
    }))
}

/// `GET /v1/admin/elections/{election_id}/progress`: the newest notes of the aggregator and of arweave-writer.
pub async fn progress(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Json<ElectionProgress>> {
    let id = parse_election_id(&election_id)?;
    // An unknown election is a 404, not an empty list.
    load(&state.pool, &id).await?;
    let (now, notes) = progress::page(&state.pool, &id, MAX_NOTES)
        .await
        .map_err(|_| AppError::internal())?;
    let seconds = |at: i64| u64::try_from(at).unwrap_or(0);
    let count = |n: Option<i32>| n.and_then(|n| u32::try_from(n).ok());
    Ok(Json(ElectionProgress {
        v: API_VERSION,
        now: seconds(now),
        entries: notes
            .into_iter()
            .map(|n| ProgressEntry {
                id: n.id,
                at: seconds(n.at),
                step: n.step,
                event: n.event,
                item: n.item,
                done: count(n.done),
                total: count(n.total),
            })
            .collect(),
    }))
}

/// `POST /v1/admin/elections/{election_id}/allow-spending`: allows one more step of spending on Sepolia for
/// an election whose write waits at its limit, and puts that write back into the queue. It signs nothing and
/// sends nothing: the aggregator holds the wallet's key and keeps to the limit.
pub async fn allow_spending(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
    body: Bytes,
) -> AppResult<Json<Ack>> {
    let id = parse_election_id(&election_id)?;
    let request = parse_body(&body, |r: &AllowSpendingRequest| r.v)?;
    let shown: u128 = request
        .limit_wei
        .parse()
        .map_err(|_| AppError::malformed())?;
    let bad = |_| AppError::internal();
    // An unknown election is a 404, not a conflict.
    load(&state.pool, &id).await?;
    let mut tx = state.pool.begin().await?;
    let raised = spending::allow_more(&mut tx, &id.to_bytes(), shown, state.sepolia_step_wei)
        .await
        .map_err(bad)?
        .ok_or_else(|| {
            AppError::new(
                ErrorCode::Conflict,
                "the limit has changed, or no write waits for an approval",
            )
        })?;
    audit::record(
        &mut *tx,
        Some(&state.admin_hash),
        Action::AllowSpending,
        Some(&id),
        &[("limit_wei", &raised.to_string())],
    )
    .await
    .map_err(bad)?;
    tx.commit().await?;
    Ok(Json(Ack::default()))
}

/// `GET /v1/admin/elections/{election_id}/report`: the election's open report ([`ElectionReport`]): counts,
/// the recorded Ethereum transactions and Arweave uploads, their totals and the USD rates. Any time: what is
/// spent so far, and counts the detail shows already.
pub async fn report(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Json<ElectionReport>> {
    let id = parse_election_id(&election_id)?;
    let e = load(&state.pool, &id).await?;
    let bad = |_| AppError::internal();
    let key = id.to_bytes();
    let turnout = voting::turnout(&state.pool, &key).await.map_err(bad)?;
    let spent = spending::election_spending(&state.pool, &key)
        .await
        .map_err(bad)?;
    Ok(Json(ElectionReport {
        v: API_VERSION,
        election_id: id,
        phase: e.phase,
        eligible: e.eligible,
        commitments: submissions(turnout.commitments),
        ballots: submissions(turnout.ballots),
        totals: ReportTotals {
            transactions: spent.transactions.len() as u64,
            gas: spent.gas().to_string(),
            fee_wei: spent.fee_wei().to_string(),
            upload_bytes: spent.upload_bytes().to_string(),
            winc: spent.winc().to_string(),
        },
        transactions: spent
            .transactions
            .into_iter()
            .map(|t| ReportTransaction {
                profile: t.profile,
                kind: t.kind,
                hash: format!("0x{}", hex::encode(t.tx_hash)),
                gas_used: t.gas_used,
                gas_price_wei: t.gas_price_wei.to_string(),
                fee_wei: t.fee_wei.to_string(),
            })
            .collect(),
        uploads: spent
            .uploads
            .into_iter()
            .map(|(kind, u)| {
                let n = |n: i64| u64::try_from(n).unwrap_or(0);
                ReportUploads {
                    kind,
                    items: n(u.items),
                    uploaded: n(u.uploaded),
                    unrecorded: n(u.unrecorded),
                    bytes: u.bytes.to_string(),
                    winc: u.winc.to_string(),
                }
            })
            .collect(),
        rates: state.prices.rates().await,
    }))
}

/// `GET /v1/admin/elections/{election_id}/tally`: 403 until the election is closed.
pub async fn tally(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Json<TallyResponse>> {
    let id = parse_election_id(&election_id)?;
    let e = load(&state.pool, &id).await?;
    if !e.closed() {
        return Err(not_closed());
    }
    let bad = |_| AppError::internal();
    // Checks the phase once more in the database (crates/db): no path to these numbers skips it.
    let unofficial = voting::unofficial_tally(
        &state.pool,
        &id.to_bytes(),
        e.manifest.choice_count() as usize,
    )
    .await
    .map_err(bad)?
    .ok_or_else(not_closed)?
    .into_iter()
    .map(|n| u64::try_from(n).unwrap_or(0))
    .collect();
    let signed = match e.manifest.proof_profile {
        ProofProfile::BabyBear4 { .. } => voting::stored_result(&state.pool, &id)
            .await
            .map_err(bad)?
            .and_then(|(_, signed)| signed)
            .map(SignedResult::Narrow),
        ProofProfile::BabyBear8 => voting::stored_result_wide(&state.pool, &id)
            .await
            .map_err(bad)?
            .and_then(|(_, signed)| signed)
            .map(SignedResult::Wide),
    };
    let survey = voting::survey_totals(&state.pool, &id.to_bytes())
        .await
        .map_err(bad)?
        .map(|(confirm, dispute)| SurveyCounts {
            confirm: u64::try_from(confirm).unwrap_or(0),
            dispute: u64::try_from(dispute).unwrap_or(0),
        });
    Ok(Json(TallyResponse {
        v: API_VERSION,
        unofficial,
        signed,
        survey,
    }))
}
