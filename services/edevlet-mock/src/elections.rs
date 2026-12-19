// SPDX-License-Identifier: MIT OR Apache-2.0

//! Eligibility trees: the administration's request, the tree built at the registration cutoff, and the
//! audit counts.
//!
//! - `POST /v1/elections` carries the administration's signed manifest. The signature (under the admin
//!   key e-Devlet trusts on its own, not the one in the manifest) is the authorization. The manifest
//!   must name this e-Devlet's key and arrive before its registration cutoff. Sending the same manifest
//!   again changes nothing; a different manifest for the same election id is refused.
//! - `POST /v1/elections/{election_id}/preparation-end` carries the administration's signed order to end
//!   the preparation before the announced time; permits stop at its time.
//! - At the cutoff, [`build_due_trees`] takes every active K whose (fake) birth date and province meet
//!   the manifest's criteria, computes the leaves H(K, election id), sorts them, builds the tree and
//!   signs (election id, root, leaf count, depth). Age is the age on the cutoff date (UTC). A BabyBear⁸
//!   election's tree is built from the wide K with the wide hash and its root signed as a BabyBear⁸
//!   statement (docs/decisions.md, "Faz 11b"); a registration without a wide K is left out of it.
//! - The counts break eligible voters down by province and age band only. Permits are counted in total:
//!   e-Devlet does not know whose C_e a permit is for, and must not.
//!
//! Known limit: registrations carry no time stamp (privacy), so the tree contains the registrations
//! that are active when the build runs, at most [`CUTOFF_POLL`] after the cutoff.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use serde_json::json;
use zkv_api::edevlet::{EligibilityCounts, EligibilityRequest, MIN_PUBLISHED_COUNT};
use zkv_api::voting::{PreparationEndRequest, verify_preparation_end};
use zkv_api::{API_VERSION, Ack, ClientCheckError, ErrorCode};
use zkv_core::codec::{from_canonical_bytes, to_canonical_bytes};
use zkv_core::field::{Digest, WideDigest};
use zkv_core::manifest::{Manifest, ProofProfile, SignedManifest};
use zkv_core::merkle::MerkleTree;
use zkv_core::statement::{EligibilityRoot, PreparationEnd, Signed, Statement};
use zkv_core::suite::SuiteDigest;
use zkv_core::{ElectionId, RegistrationKey};

use crate::counters::Counters;
use crate::error::{AppError, AppResult};
use crate::{AppState, parse_body};

/// How often the background task looks for elections whose cutoff has passed.
pub const CUTOFF_POLL: Duration = Duration::from_secs(5);

/// `POST /v1/elections`.
pub async fn request_eligibility(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> AppResult<Json<Ack>> {
    let request: EligibilityRequest = parse_body(&body, |r: &EligibilityRequest| r.v)?;
    let signed = request.manifest;
    let manifest = signed.verify(&state.admin_key).map_err(|_| {
        Counters::bump(&state.counters.rejected_requests);
        AppError::new(
            ErrorCode::Forbidden,
            "manifest is not signed by the administration or is invalid",
        )
    })?;
    if &manifest.keys.e_devlet != state.public_key() {
        Counters::bump(&state.counters.rejected_requests);
        return Err(AppError::bad_request("manifest names another e-Devlet key"));
    }
    let cutoff = manifest.schedule.registration_cutoff;
    if state.now() >= cutoff {
        return Err(AppError::wrong_phase("the registration cutoff has passed"));
    }

    let election_id = manifest.election_id.to_bytes().to_vec();
    let bytes = signed
        .to_canonical_bytes()
        .map_err(|_| AppError::internal())?;
    let cutoff_db = i64::try_from(cutoff).map_err(|_| AppError::malformed())?;
    let inserted = sqlx::query(
        "INSERT INTO elections (election_id, signed_manifest, registration_cutoff) \
         VALUES ($1, $2, $3) ON CONFLICT (election_id) DO NOTHING",
    )
    .bind(&election_id)
    .bind(&bytes)
    .bind(cutoff_db)
    .execute(&state.pool)
    .await?
    .rows_affected();
    if inserted == 0 {
        // Already known: the same manifest again is fine, another one is not. The manifests are
        // compared, not the signed bytes: ML-DSA signing is randomized, so signing the same manifest
        // twice gives two different (equally valid) signatures.
        let stored: Vec<u8> =
            sqlx::query_scalar("SELECT signed_manifest FROM elections WHERE election_id = $1")
                .bind(&election_id)
                .fetch_one(&state.pool)
                .await?;
        let same = SignedManifest::from_canonical_bytes(&stored)
            .is_ok_and(|stored| stored.manifest == signed.manifest);
        if !same {
            Counters::bump(&state.counters.rejected_requests);
            return Err(AppError::new(
                ErrorCode::Conflict,
                "another manifest was already received for this election",
            ));
        }
    }
    Counters::bump(&state.counters.eligibility_requests);
    Ok(Json(Ack::default()))
}

/// `POST /v1/elections/{election_id}/preparation-end`: the administration ends the preparation before the
/// announced time (docs/decisions.md, "Faz 10"). From the signed time on no permit is given. Once per
/// election: the same order again is fine, another one is not.
pub async fn preparation_end(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
    body: Bytes,
) -> AppResult<Json<Ack>> {
    let refused = |e: AppError| {
        Counters::bump(&state.counters.rejected_requests);
        e
    };
    let id = parse_election_id(&election_id)?.to_bytes().to_vec();
    let request: PreparationEndRequest =
        parse_body(&body, |r: &PreparationEndRequest| r.v).map_err(refused)?;

    let mut tx = state.pool.begin().await?;
    let row: Option<(Vec<u8>, Option<Vec<u8>>)> = sqlx::query_as(
        "SELECT signed_manifest, preparation_end FROM elections WHERE election_id = $1 FOR UPDATE",
    )
    .bind(&id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((manifest_bytes, stored)) = row else {
        return Err(AppError::not_found());
    };
    let manifest = SignedManifest::from_canonical_bytes(&manifest_bytes)
        .map_err(|_| AppError::internal())?
        .manifest;
    let ends_at =
        verify_preparation_end(&request.end, &state.admin_key, &manifest).map_err(|e| {
            refused(match e {
                ClientCheckError::BadSignature => AppError::new(
                    ErrorCode::Forbidden,
                    "preparation end is not signed by the administration",
                ),
                _ => AppError::bad_request(
                    "preparation end is not inside this election's announced preparation",
                ),
            })
        })?;
    if let Some(stored) = stored {
        let stored: Signed<PreparationEnd> =
            from_canonical_bytes(&stored).map_err(|_| AppError::internal())?;
        if stored.statement == request.end.statement {
            return Ok(Json(Ack::default()));
        }
        return Err(refused(AppError::new(
            ErrorCode::Conflict,
            "the preparation of this election was already ended early",
        )));
    }
    let now = state.now();
    if now < manifest.schedule.preparation_start || ends_at <= now {
        return Err(refused(AppError::wrong_phase(
            "only a running preparation can be ended, at a time still ahead",
        )));
    }
    let bytes = to_canonical_bytes(&request.end).map_err(|_| AppError::internal())?;
    sqlx::query("UPDATE elections SET preparation_end = $2 WHERE election_id = $1")
        .bind(&id)
        .bind(&bytes)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(Ack::default()))
}

/// Age band label of an age in years (on the cutoff date).
pub fn age_band(age: i32) -> &'static str {
    match age {
        ..=17 => "0-17",
        18..=24 => "18-24",
        25..=34 => "25-34",
        35..=44 => "35-44",
        45..=54 => "45-54",
        55..=64 => "55-64",
        _ => "65+",
    }
}

/// Whether a voter of `age` in `province` meets the manifest's criteria.
fn eligible(manifest: &Manifest, age: i32, province: i16) -> bool {
    let c = &manifest.voter_criteria;
    let old_enough = age >= i32::from(c.min_age);
    let young_enough = c.max_age.is_none_or(|max| age <= i32::from(max));
    let in_province = c.provinces.is_empty()
        || u8::try_from(province).is_ok_and(|p| c.provinces.binary_search(&p).is_ok());
    old_enough && young_enough && in_province
}

/// Elections whose tree could not be built (too many eligible voters for the depth); reported once.
static REPORTED: Mutex<Option<HashSet<Vec<u8>>>> = Mutex::new(None);

fn report_once(election_id: &[u8], message: &str) {
    let mut reported = REPORTED.lock().unwrap_or_else(|e| e.into_inner());
    if reported
        .get_or_insert_with(HashSet::new)
        .insert(election_id.to_vec())
    {
        // The election id is public; no voter data is in this line.
        eprintln!("edevlet-mock: election {}: {message}", hex(election_id));
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Builds the tree of every election whose cutoff is at or before `now` and that has none yet. Returns
/// how many were built. Safe to run from several processes: each election is locked while it is built.
pub async fn build_due_trees(state: &AppState, now: u64) -> Result<usize, sqlx::Error> {
    let now_db = i64::try_from(now).unwrap_or(i64::MAX);
    let due: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT election_id FROM elections e WHERE registration_cutoff <= $1 \
         AND NOT EXISTS (SELECT 1 FROM eligibility_trees t WHERE t.election_id = e.election_id)",
    )
    .bind(now_db)
    .fetch_all(&state.pool)
    .await?;

    let mut built = 0;
    for election_id in due {
        if build_tree(state, &election_id).await? {
            built += 1;
            Counters::bump(&state.counters.trees_built);
        }
    }
    Ok(built)
}

/// Builds one election's tree in one transaction. `Ok(false)` if another process built it first or it
/// cannot be built.
async fn build_tree(state: &AppState, election_id: &[u8]) -> Result<bool, sqlx::Error> {
    let mut tx = state.pool.begin().await?;
    let row: Option<(Vec<u8>, i64)> = sqlx::query_as(
        "SELECT signed_manifest, registration_cutoff FROM elections \
         WHERE election_id = $1 FOR UPDATE",
    )
    .bind(election_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((manifest_bytes, cutoff)) = row else {
        return Ok(false);
    };
    let has_tree: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM eligibility_trees WHERE election_id = $1)",
    )
    .bind(election_id)
    .fetch_one(&mut *tx)
    .await?;
    if has_tree {
        return Ok(false);
    }
    // Stored by this service after verification, so it decodes; refuse quietly if it does not.
    let Ok(signed) = SignedManifest::from_canonical_bytes(&manifest_bytes) else {
        report_once(election_id, "stored manifest does not decode");
        return Ok(false);
    };
    let manifest = &signed.manifest;

    // Active registrations, with both keys, the voter's age on the cutoff date (UTC) and province.
    type Registration = (Vec<u8>, Option<Vec<u8>>, i32, i16);
    let rows: Vec<Registration> = sqlx::query_as(
        "SELECT r.registration_key, r.registration_key_wide, \
                date_part('year', age((to_timestamp($1) AT TIME ZONE 'UTC')::date, c.birth_date))::int, \
                c.province \
         FROM registrations r JOIN credentials c USING (identity) WHERE NOT r.revoked",
    )
    .bind(cutoff as f64)
    .fetch_all(&mut *tx)
    .await?;

    let wide = manifest.proof_profile == ProofProfile::BabyBear8;
    let (mut narrow_leaves, mut wide_leaves) = (Vec::new(), Vec::new());
    let mut by_province: BTreeMap<String, u32> = BTreeMap::new();
    let mut by_age_band: BTreeMap<String, u32> = BTreeMap::new();
    for (key_bytes, key_wide_bytes, age, province) in rows {
        if !eligible(manifest, age, province) {
            continue;
        }
        // The leaf of the election's profile: H(K ‖ election id ‖ ELIGIBILITY) with that profile's K and hash.
        if wide {
            let Some(Ok(digest)) = key_wide_bytes.map(|b| WideDigest::from_bytes(&b)) else {
                continue; // a registration from before the BabyBear⁸ profile
            };
            wide_leaves.push(
                *zkv_core::derive::wide::RegistrationKey(digest)
                    .eligibility_leaf(&manifest.election_id)
                    .digest(),
            );
        } else {
            let Ok(digest) = Digest::from_bytes(&key_bytes) else {
                continue;
            };
            narrow_leaves.push(
                *RegistrationKey(digest)
                    .eligibility_leaf(&manifest.election_id)
                    .digest(),
            );
        }
        *by_province.entry(province.to_string()).or_default() += 1;
        *by_age_band.entry(age_band(age).to_owned()).or_default() += 1;
    }

    let depth = usize::from(manifest.tree_depth);
    let built = if wide {
        signed_tree(wide_leaves, depth, state, |root, leaf_count| {
            zkv_core::statement::wide::EligibilityRoot {
                election_id: manifest.election_id,
                root,
                leaf_count,
                tree_depth: manifest.tree_depth,
            }
        })
    } else {
        signed_tree(narrow_leaves, depth, state, |root, leaf_count| {
            EligibilityRoot {
                election_id: manifest.election_id,
                root,
                leaf_count,
                tree_depth: manifest.tree_depth,
            }
        })
    };
    let (root_bytes, leaf_bytes, leaf_count) = match built {
        Ok(built) => built,
        Err(why) => {
            report_once(election_id, why);
            return Ok(false);
        }
    };
    sqlx::query(
        "INSERT INTO eligibility_trees (election_id, signed_root, leaf_count, tree_depth, leaves) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(election_id)
    .bind(&root_bytes)
    .bind(leaf_count as i32)
    .bind(i16::from(manifest.tree_depth))
    .bind(&leaf_bytes)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE elections SET eligible_counts = $2 WHERE election_id = $1")
        .bind(election_id)
        .bind(json!({
            "total": leaf_count,
            "by_province": by_province,
            "by_age_band": by_age_band,
        }))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

/// The tree over `leaves` (sorted, padded to `depth`), the canonical bytes of its signed root, the real leaves'
/// bytes (sorted, without the padding) and their count; or why it cannot be built.
fn signed_tree<D, R>(
    leaves: Vec<D>,
    depth: usize,
    state: &AppState,
    root: impl FnOnce(D, u32) -> R,
) -> Result<(Vec<u8>, Vec<u8>, usize), &'static str>
where
    D: SuiteDigest,
    R: Statement,
{
    let leaf_count = leaves.len();
    let tree = MerkleTree::build_sorted(leaves, depth).map_err(
        |_| "eligibility tree cannot be built (more eligible voters than the depth allows)",
    )?;
    let root_bytes = Signed::sign(root(tree.root(), leaf_count as u32), &state.signer)
        .and_then(|r| zkv_core::codec::to_canonical_bytes(&r))
        .map_err(|_| "eligibility root could not be signed")?;
    let leaf_bytes = tree.leaves()[..leaf_count]
        .iter()
        .flat_map(SuiteDigest::to_byte_vec)
        .collect();
    Ok((root_bytes, leaf_bytes, leaf_count))
}

/// Runs [`build_due_trees`] every [`CUTOFF_POLL`] until the process ends. Database errors are retried
/// at the next poll.
pub async fn run_cutoff_task(state: Arc<AppState>) {
    let mut ticker = tokio::time::interval(CUTOFF_POLL);
    loop {
        ticker.tick().await;
        if build_due_trees(&state, state.now()).await.is_err() {
            eprintln!("edevlet-mock: building due eligibility trees failed; retrying");
        }
    }
}

/// Parses an election id from a URL path (lowercase hex).
pub fn parse_election_id(text: &str) -> AppResult<ElectionId> {
    ElectionId::from_hex(text).map_err(|_| AppError::bad_request("invalid election id"))
}

/// Hides cells below [`MIN_PUBLISHED_COUNT`].
fn publish<K: Ord>(cells: BTreeMap<K, u32>) -> BTreeMap<K, Option<u32>> {
    cells
        .into_iter()
        .map(|(k, n)| (k, (n >= MIN_PUBLISHED_COUNT).then_some(n)))
        .collect()
}

/// `GET /v1/elections/{election_id}/counts`: available after the tree is built.
pub async fn counts(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Json<EligibilityCounts>> {
    let id = parse_election_id(&election_id)?.to_bytes().to_vec();
    let stored: Option<Option<serde_json::Value>> =
        sqlx::query_scalar("SELECT eligible_counts FROM elections WHERE election_id = $1")
            .bind(&id)
            .fetch_optional(&state.pool)
            .await?;
    let counts = match stored {
        None => return Err(AppError::not_found()),
        Some(None) => {
            return Err(AppError::wrong_phase(
                "the eligibility tree is not built yet",
            ));
        }
        Some(Some(c)) => c,
    };
    let permits: i64 = sqlx::query_scalar("SELECT count(*) FROM approvals WHERE election_id = $1")
        .bind(&id)
        .fetch_one(&state.pool)
        .await?;

    let cells = |name: &str| -> BTreeMap<String, u32> {
        serde_json::from_value(counts[name].clone()).unwrap_or_default()
    };
    let by_province = cells("by_province")
        .into_iter()
        .filter_map(|(k, n)| k.parse::<u8>().ok().map(|k| (k, n)))
        .collect();
    Ok(Json(EligibilityCounts {
        v: API_VERSION,
        eligible_total: counts["total"].as_u64().unwrap_or(0) as u32,
        by_province: publish(by_province),
        by_age_band: publish(cells("by_age_band")),
        permits_total: permits as u32,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands() {
        assert_eq!(age_band(17), "0-17");
        assert_eq!(age_band(18), "18-24");
        assert_eq!(age_band(64), "55-64");
        assert_eq!(age_band(65), "65+");
    }

    #[test]
    fn small_cells_are_hidden() {
        let cells = BTreeMap::from([(6u8, 4u32), (34, 5), (35, 120)]);
        let published = publish(cells);
        assert_eq!(published[&6], None);
        assert_eq!(published[&34], Some(5));
        assert_eq!(published[&35], Some(120));
    }
}
