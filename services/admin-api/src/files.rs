// SPDX-License-Identifier: MIT OR Apache-2.0

//! The aggregator's result folder (`AGGREGATOR_RESULTS_PATH/<election id>/`), read only: `admin-cli`
//! downloads it, verifies every proof in it on the administration's own computer and only then signs the
//! result.
//!
//! No path is ever made from a request. The folder's name is the parsed election id; a file is found by
//! comparing the requested name with the names the folder holds. Links, hidden files and anything that is
//! not a result file (`zkv_api::admin::is_result_file_name`) are not listed.

use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use zkv_api::API_VERSION;
use zkv_api::admin::{ResultFile, ResultFiles, is_result_file_name};
use zkv_core::ElectionId;
use zkv_net::http::error::{AppError, AppResult};

use crate::AppState;
use crate::drafts::parse_election_id;
use crate::elections::{load, not_closed};

/// The result files under `folder`: `(name, path, size)`, ascending by name. Two levels deep, like the
/// folder the aggregator writes.
fn scan(folder: &FsPath) -> std::io::Result<Vec<(String, PathBuf, u64)>> {
    fn add(
        dir: &FsPath,
        prefix: &str,
        out: &mut Vec<(String, PathBuf, u64)>,
    ) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let name = format!("{prefix}{name}");
            // The entry's own type: a link is neither a file nor a folder here.
            let kind = entry.file_type()?;
            if kind.is_file() && is_result_file_name(&name) {
                out.push((name, entry.path(), entry.metadata()?.len()));
            } else if kind.is_dir() && prefix.is_empty() {
                add(&entry.path(), &format!("{name}/"), out)?;
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    add(folder, "", &mut out)?;
    out.sort();
    Ok(out)
}

/// The files of a closed election's result folder. The folder tells the numbers per candidate, so it is
/// refused before the election is closed, like the count itself.
async fn files_of(state: &AppState, id: &ElectionId) -> AppResult<Vec<(String, PathBuf, u64)>> {
    if !load(&state.pool, id).await?.closed() {
        return Err(not_closed());
    }
    let folder = state.results_dir.join(id.to_hex());
    tokio::task::spawn_blocking(move || scan(&folder))
        .await
        .map_err(|_| AppError::internal())?
        .map_err(|_| AppError::wrong_phase("the election is not aggregated yet"))
}

/// `GET /v1/admin/elections/{election_id}/result-files`.
pub async fn list(
    State(state): State<Arc<AppState>>,
    Path(election_id): Path<String>,
) -> AppResult<Json<ResultFiles>> {
    let id = parse_election_id(&election_id)?;
    Ok(Json(ResultFiles {
        v: API_VERSION,
        files: files_of(&state, &id)
            .await?
            .into_iter()
            .map(|(name, _, size)| ResultFile { name, size })
            .collect(),
    }))
}

/// `GET /v1/admin/elections/{election_id}/result-files/{name}`.
pub async fn read(
    State(state): State<Arc<AppState>>,
    Path((election_id, name)): Path<(String, String)>,
) -> AppResult<Response> {
    let id = parse_election_id(&election_id)?;
    let (_, path, _) = files_of(&state, &id)
        .await?
        .into_iter()
        .find(|(n, _, _)| *n == name)
        .ok_or_else(AppError::not_found)?;
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|_| AppError::internal())?;
    Ok(([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_result_files_are_found() {
        let dir = std::env::temp_dir().join(format!("zkv-admin-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("groups/deeper")).unwrap();
        for name in [
            "manifest.bin",
            "election.json",
            "notes.txt",
            ".hidden.bin",
            "groups/group-0.bin",
            "groups/deeper/x.bin",
        ] {
            std::fs::write(dir.join(name), name).unwrap();
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc/passwd", dir.join("link.bin")).unwrap();
            std::os::unix::fs::symlink("/etc", dir.join("etc")).unwrap();
        }
        let names: Vec<String> = scan(&dir).unwrap().into_iter().map(|f| f.0).collect();
        assert_eq!(
            names,
            ["election.json", "groups/group-0.bin", "manifest.bin"]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
