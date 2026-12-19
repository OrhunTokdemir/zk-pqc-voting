// SPDX-License-Identifier: MIT OR Apache-2.0

//! Elections the panel prepares (docs/decisions.md, "Faz 10"). A draft is a complete manifest without a
//! signature, with its pictures: the server adds the election id, the networks, the accounts and the keys to
//! what the administration chose. `admin-cli` fetches it, checks every one of these against its own
//! settings, shows it and signs it. Nothing here is published; a draft that is changed is a new draft.

use std::path::PathBuf;
use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use sqlx::PgPool;
use zkv_api::admin::{
    Draft, DraftCreated, DraftList, DraftProfile, DraftRequest, DraftSummary, EmptyRequest,
};
use zkv_api::images::{CandidateImage, check_images};
use zkv_api::{API_VERSION, Ack, ErrorCode, ImageBytes};
use zkv_chain::Contracts;
use zkv_chain::profile::AddressOverrides;
use zkv_core::ElectionId;
use zkv_core::manifest::{
    ArweaveSettings, Candidate, EthAddress, EthereumSettings, FORMAT_VERSION, ImageDigest,
    Manifest, ManifestKeys, NamedAddress, ProofProfile,
};
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_db::audit::{self, Action};
use zkv_db::wallets::{ARWEAVE_WRITER, CHAIN_WRITER, address};
use zkv_net::http::error::{AppError, AppResult};
use zkv_net::http::parse_body;
use zkv_pq_crypto::mldsa::PublicKey;

use crate::AppState;
use crate::auth::db_time;

/// What the server knows about every election it helps to prepare.
#[derive(Clone)]
pub struct Template {
    pub eth_profile: EthProfile,
    pub chain_id: u64,
    /// `contracts/deployments` and the `*_ADDRESS` settings. Read for every draft: the contracts may be
    /// deployed after this service started.
    pub deployments: PathBuf,
    pub overrides: AddressOverrides,
    pub arweave_profile: ArweaveProfile,
    pub group_size: u16,
    pub e_devlet: PublicKey,
    pub server: PublicKey,
}

impl Template {
    /// The contracts of this network, if they are known.
    pub fn contracts(&self) -> Option<Contracts> {
        Contracts::load(&self.deployments, self.chain_id, self.overrides).ok()
    }
}

/// The contracts as the manifest names them.
pub fn named(contracts: &Contracts) -> Vec<NamedAddress> {
    contracts
        .named()
        .iter()
        .map(|(name, a)| NamedAddress {
            name: (*name).into(),
            address: EthAddress(a.0.0),
        })
        .collect()
}

fn not_ready(message: &str) -> AppError {
    AppError::new(ErrorCode::Unavailable, message)
}

/// The manifest of `request`, unsigned and valid, with a new random election id.
async fn complete(state: &AppState, request: &DraftRequest) -> AppResult<Manifest> {
    let t = &state.template;
    let contracts = t
        .contracts()
        .ok_or_else(|| not_ready("the contracts of this network are not deployed"))?;
    // The accounts as the services that use them reported them.
    let institution = address(
        &state.pool,
        CHAIN_WRITER,
        "ethereum",
        t.eth_profile.as_str(),
    )
    .await
    .map_err(|_| AppError::internal())?
    .and_then(|a| a.parse().ok())
    .ok_or_else(|| not_ready("the aggregator has not reported its Ethereum account yet"))?;
    let publisher = address(
        &state.pool,
        ARWEAVE_WRITER,
        "solana",
        t.arweave_profile.as_str(),
    )
    .await
    .map_err(|_| AppError::internal())?
    .and_then(|a| a.parse().ok())
    .ok_or_else(|| not_ready("the Arweave writer has not reported its account yet"))?;

    let manifest = Manifest {
        format_version: FORMAT_VERSION,
        election_id: ElectionId::random().map_err(|_| AppError::internal())?,
        name: request.name.clone(),
        candidates: (1u32..)
            .zip(&request.candidates)
            .map(|(number, c)| Candidate {
                number,
                name: c.name.clone(),
                description: c.description.clone(),
                image: c.image.as_ref().map(|i| ImageDigest::of(&i.0)),
            })
            .collect(),
        blank_vote: request.blank_vote,
        voter_criteria: request.voter_criteria.clone(),
        schedule: request.schedule,
        tree_depth: request.tree_depth,
        // The profile the request asks for; BabyBear⁴'s group size is this server's (its aggregator's).
        proof_profile: match request.proof_profile {
            DraftProfile::BabyBear4 => ProofProfile::BabyBear4 {
                group_size: t.group_size,
            },
            DraftProfile::BabyBear8 => ProofProfile::BabyBear8,
        },
        ethereum: EthereumSettings {
            profile: t.eth_profile,
            chain_id: t.chain_id,
            contracts: named(&contracts),
            institution_address: institution,
        },
        arweave: ArweaveSettings {
            profile: t.arweave_profile,
            publisher,
        },
        keys: ManifestKeys {
            e_devlet: t.e_devlet.clone(),
            admin: state.admin_key.clone(),
            server: t.server.clone(),
        },
    };
    // The messages name the rule that is broken, for the person who fills in the form.
    manifest
        .validate()
        .map_err(|e| AppError::bad_request(&e.to_string()))?;
    Ok(manifest)
}

/// `POST /v1/admin/drafts`.
pub async fn create(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> AppResult<Json<DraftCreated>> {
    let request: DraftRequest = parse_body(&body, |r: &DraftRequest| r.v)?;
    if request.schedule.registration_cutoff <= state.now() {
        return Err(AppError::bad_request(
            "the registration cutoff must be in the future",
        ));
    }
    let manifest = complete(&state, &request).await?;
    let images: Vec<CandidateImage> = (1u32..)
        .zip(request.candidates)
        .filter_map(|(number, c)| {
            Some(CandidateImage {
                number,
                data: c.image?,
            })
        })
        .collect();
    check_images(&manifest, &images).map_err(|e| AppError::bad_request(&e.to_string()))?;

    let id = manifest.election_id;
    let key = id.to_bytes();
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO election_drafts (election_id, manifest, created_by, created_at) \
         VALUES ($1, $2, $3, to_timestamp($4))",
    )
    .bind(key.as_slice())
    .bind(
        manifest
            .to_canonical_bytes()
            .map_err(|_| AppError::internal())?,
    )
    .bind(state.admin_hash.as_slice())
    .bind(db_time(state.now()) as f64)
    .execute(&mut *tx)
    .await?;
    for image in &images {
        sqlx::query(
            "INSERT INTO election_draft_images (election_id, number, image) VALUES ($1, $2, $3)",
        )
        .bind(key.as_slice())
        .bind(i32::try_from(image.number).map_err(|_| AppError::internal())?)
        .bind(&image.data.0)
        .execute(&mut *tx)
        .await?;
    }
    audit::record(
        &mut *tx,
        Some(&state.admin_hash),
        Action::CreateDraft,
        Some(&id),
        &[],
    )
    .await
    .map_err(|_| AppError::internal())?;
    tx.commit().await?;
    Ok(Json(DraftCreated {
        v: API_VERSION,
        election_id: id,
    }))
}

/// `GET /v1/admin/drafts`.
pub async fn list(State(state): State<Arc<AppState>>) -> AppResult<Json<DraftList>> {
    let rows: Vec<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT d.manifest, extract(epoch FROM d.created_at)::bigint FROM election_drafts d \
         WHERE NOT EXISTS (SELECT 1 FROM elections e WHERE e.election_id = d.election_id) \
         ORDER BY d.created_at DESC, d.election_id",
    )
    .fetch_all(&state.pool)
    .await?;
    let drafts = rows
        .into_iter()
        .map(|(manifest, created_at)| {
            let m = Manifest::from_canonical_bytes(&manifest).map_err(|_| AppError::internal())?;
            Ok(DraftSummary {
                election_id: m.election_id,
                name: m.name,
                schedule: m.schedule,
                created_at: u64::try_from(created_at).unwrap_or(0),
            })
        })
        .collect::<AppResult<_>>()?;
    Ok(Json(DraftList {
        v: API_VERSION,
        drafts,
    }))
}

async fn images(pool: &PgPool, key: &[u8]) -> AppResult<Vec<CandidateImage>> {
    let rows: Vec<(i32, Vec<u8>)> = sqlx::query_as(
        "SELECT number, image FROM election_draft_images WHERE election_id = $1 ORDER BY number",
    )
    .bind(key)
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(number, data)| {
            Ok(CandidateImage {
                number: u32::try_from(number).map_err(|_| AppError::internal())?,
                data: ImageBytes(data),
            })
        })
        .collect()
}

/// `GET /v1/admin/drafts/{election_id}`. A draft that was published meanwhile is still answered: the tool
/// that could not reach the second service sends the same manifest again.
pub async fn read(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Json<Draft>> {
    let key = parse_election_id(&election_id)?.to_bytes();
    let manifest: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT manifest FROM election_drafts WHERE election_id = $1")
            .bind(key.as_slice())
            .fetch_optional(&state.pool)
            .await?;
    let manifest = manifest.ok_or_else(AppError::not_found)?;
    Ok(Json(Draft {
        v: API_VERSION,
        manifest: Manifest::from_canonical_bytes(&manifest).map_err(|_| AppError::internal())?,
        images: images(&state.pool, key.as_slice()).await?,
    }))
}

/// `POST /v1/admin/drafts/{election_id}/discard`. Not possible once the election is published.
pub async fn discard(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
    body: Bytes,
) -> AppResult<Json<Ack>> {
    parse_body(&body, |r: &EmptyRequest| r.v)?;
    let id = parse_election_id(&election_id)?;
    let mut tx = state.pool.begin().await?;
    let published: Option<bool> = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM elections e WHERE e.election_id = d.election_id) \
         FROM election_drafts d WHERE d.election_id = $1 FOR UPDATE OF d",
    )
    .bind(id.to_bytes().as_slice())
    .fetch_optional(&mut *tx)
    .await?;
    match published {
        None => return Err(AppError::not_found()),
        Some(true) => {
            return Err(AppError::new(
                ErrorCode::Conflict,
                "the election is already published",
            ));
        }
        Some(false) => {}
    }
    sqlx::query("DELETE FROM election_drafts WHERE election_id = $1")
        .bind(id.to_bytes().as_slice())
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut *tx,
        Some(&state.admin_hash),
        Action::DiscardDraft,
        Some(&id),
        &[],
    )
    .await
    .map_err(|_| AppError::internal())?;
    tx.commit().await?;
    Ok(Json(Ack::default()))
}

/// Parses an election id from a URL path (lowercase hex).
pub fn parse_election_id(text: &str) -> AppResult<ElectionId> {
    ElectionId::from_hex(text).map_err(|_| AppError::bad_request("invalid election id"))
}
