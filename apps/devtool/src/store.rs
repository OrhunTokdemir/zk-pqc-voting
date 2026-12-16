// SPDX-License-Identifier: MIT OR Apache-2.0

//! Where a run keeps its files: `data/devtool/runs/<election hex>/` (git ignores `data/`).
//!
//! The fake voters' secrets (s, passwords) are in `voters.json`; like a device's key store it is
//! readable by its owner only: folders 0700, files 0600. Everything else in the folder (summary,
//! expected tally, timings, report) carries no secret, no N_e, no C_e and no address.

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Creates `dir` and its missing parents with mode 0700 (and tightens `dir` itself if it existed).
pub fn private_dir(dir: &Path) -> Result<(), String> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
        .map_err(|e| format!("{}: {e}", dir.display()))
}

/// Writes `bytes` to `path` with mode 0600, replacing it (through a temporary file and a rename).
pub fn private_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    f.write_all(bytes)
        .and_then(|()| f.sync_all())
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The default run folder of an election.
pub fn run_dir(root: &Path, election_hex: &str) -> PathBuf {
    root.join("data/devtool/runs").join(election_hex)
}

/// One fake voter as stored in `voters.json`. Never printed or logged.
#[derive(Clone, Serialize, Deserialize)]
pub struct StoredVoter {
    /// `TEST-…` identity in the e-Devlet mock.
    pub identity: String,
    pub password: String,
    /// s, hex.
    pub secret: String,
    /// Fake birth date (`YYYY-MM-DD`) and province plate code.
    pub birth_date: String,
    pub province: u8,
}

impl std::fmt::Debug for StoredVoter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StoredVoter(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_and_files_are_private() {
        let root = std::env::temp_dir().join(format!("zkv-devtool-store-{}", std::process::id()));
        let dir = root.join("a/b");
        private_dir(&dir).unwrap();
        let file = dir.join("voters.json");
        private_file(&file, b"[]").unwrap();
        private_file(&file, b"[1]").unwrap(); // replaced, still private
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&dir), mode(&file)), (0o700, 0o600));
        assert_eq!(fs::read(&file).unwrap(), b"[1]");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_voter_is_never_printed() {
        let v = StoredVoter {
            identity: "TEST-1".into(),
            password: "p".into(),
            secret: "00".into(),
            birth_date: "1990-01-01".into(),
            province: 6,
        };
        assert_eq!(format!("{v:?}"), "StoredVoter(..)");
    }
}
