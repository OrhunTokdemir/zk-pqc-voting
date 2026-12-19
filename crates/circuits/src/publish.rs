// SPDX-License-Identifier: MIT OR Apache-2.0

//! Local result folder written by the aggregator and read by `verifier-cli` (adapted from
//! `plonky3-test-with-wasm@90ee868`, `publish.rs`). **Provisional:** the published form on Ethereum
//! and Arweave is designed in the publication phases; this layout keeps phase 2's end-to-end check
//! (aggregate → files → independent verification) runnable today.
//!
//! ```text
//! <result>/
//!   manifest.bin                 signed manifest (canonical bytes)
//!   voting-root.bin              administration-signed voting root (canonical bytes)
//!   election.json                format, group layout, statement, group receipt roots
//!   final.bin, final.json        the final proof (merged, or the only group) and its statement
//!   groups/group-<i>.bin|json    every group proof and statement
//!   merges/merge-<level>-<i>.bin|json   the merge tree (absent without merging)
//!   ballot-list.bin              the published (N_e, vote) list (`zkv_api::publication::BallotList`)
//!   ballots/ballot-<i>.bin       every counted ballot as published on Arweave (`ballot-proof` item), in
//!                                the list's order, i = 0, 1, …
//!   nullifiers.bin               the N_e for Ethereum's record
//!   result.bin                   the administration-signed result (written once it is signed)
//! ```
//!
//! `ballot-list.bin` and `ballots/` are there for the **full recount before the result is signed**
//! (docs/decisions.md, "Faz 11b"): the administration's tool verifies every ballot's own proof and rebuilds the
//! count from them, without relying on the aggregate proof (whose in-circuit verifier waits for an upstream fix,
//! Plonky3-recursion PR #484).
//!
//! An election in which no valid ballot was counted has nothing to prove: its folder ([`save_empty`])
//! holds no `final`, `groups`, `merges` or `ballots`, `election.json` says 0 groups with an empty statement,
//! and `ballot-list.bin` is the published, empty (N_e, vote) list.
//!
//! A BabyBear⁸ election's folder has no proof of the aggregation at all: `manifest.bin`, `voting-root.bin`,
//! `ballot-list.bin` (the wide list), `ballots/`, `nullifiers.bin` (SHA-256 of each N_e) and `result.bin`
//! (written by the aggregator's count, `services/aggregator/src/recount.rs`).
//!
//! Proofs are postcard bytes ([`crate::aggregate::serialize_agg`]); statements are JSON arrays of
//! canonical `u32`s ([`AggregateStatement::to_u32s`]); digests are hex.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zkv_core::field::Digest;

use crate::aggregate::{AggProof, AggregateStatement, deserialize_agg, serialize_agg};
use crate::election::ElectionAggregate;
use crate::merge::{Place, levels_for};

pub const FORMAT: &str = "zk-pqc-voting-result/v1";
pub const MANIFEST: &str = "manifest.bin";
pub const VOTING_ROOT: &str = "voting-root.bin";
pub const ELECTION: &str = "election.json";
pub const FINAL: &str = "final";
pub const GROUPS: &str = "groups";
pub const MERGES: &str = "merges";
/// The administration-signed result (canonical `Signed<ElectionResult>`).
pub const SIGNED_RESULT: &str = "result.bin";
/// The published ballot list (canonical bytes of the profile's `BallotList`).
pub const BALLOT_LIST: &str = "ballot-list.bin";
/// The folder of the counted ballots' `ballot-proof` items ([`ballot_path`]).
pub const BALLOTS: &str = "ballots";

/// `election.json`. Zero groups: no valid ballot was counted ([`save_empty`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElectionFile {
    pub format: String,
    pub group_depth: usize,
    pub groups: usize,
    /// Merge levels above the groups; `None` without merging.
    pub merged: Option<usize>,
    pub statement: Vec<u32>,
    /// Group receipt roots, hex, in group order.
    pub group_roots: Vec<String>,
}

/// `<dir>/<sub>/<name>` without extension; `.bin` and `.json` are added by the readers/writers.
pub fn proof_path(dir: &Path, sub: &str, name: &str) -> PathBuf {
    dir.join(sub).join(name)
}

pub fn group_path(dir: &Path, i: usize) -> PathBuf {
    proof_path(dir, GROUPS, &format!("group-{i}"))
}

pub fn merge_path(dir: &Path, level: usize, i: usize) -> PathBuf {
    proof_path(dir, MERGES, &format!("merge-{level}-{i}"))
}

/// The file of the `i`-th counted ballot (0-based, in the ballot list's order).
pub fn ballot_path(dir: &Path, i: usize) -> PathBuf {
    dir.join(BALLOTS).join(format!("ballot-{i}.bin"))
}

/// Writes `ballot-list.bin` and every counted ballot's published item (`items`, in the list's order).
pub fn save_ballots(dir: &Path, ballot_list: &[u8], items: &[Vec<u8>]) -> Result<(), String> {
    write(&dir.join(BALLOT_LIST), ballot_list)?;
    for (i, item) in items.iter().enumerate() {
        write(&ballot_path(dir, i), item)?;
    }
    Ok(())
}

/// The file of the proof at `place` ([`crate::merge::Place`]).
pub fn place_path(dir: &Path, place: Place) -> PathBuf {
    match place {
        (0, i) => group_path(dir, i),
        (level, i) => merge_path(dir, level, i),
    }
}

fn io(path: &Path, e: impl core::fmt::Display) -> String {
    format!("{}: {e}", path.display())
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| io(parent, e))?;
    }
    std::fs::write(path, bytes).map_err(|e| io(path, e))
}

/// Write `<path>.bin` and `<path>.json`.
pub fn save_proof(path: &Path, proof: &AggProof, st: &AggregateStatement) -> Result<(), String> {
    write(&path.with_extension("bin"), &serialize_agg(proof))?;
    let json = serde_json::to_vec(&st.to_u32s()).map_err(|e| io(path, e))?;
    write(&path.with_extension("json"), &json)
}

/// Read `<path>.bin` and `<path>.json`.
pub fn load_proof(path: &Path) -> Result<(AggProof, AggregateStatement), String> {
    let (bin, json) = (path.with_extension("bin"), path.with_extension("json"));
    let bytes = std::fs::read(&bin).map_err(|e| io(&bin, e))?;
    let proof = deserialize_agg(&bytes).ok_or_else(|| io(&bin, "not a proof"))?;
    let values: Vec<u32> = serde_json::from_slice(&std::fs::read(&json).map_err(|e| io(&json, e))?)
        .map_err(|e| io(&json, e))?;
    let st = AggregateStatement::from_u32s(&values).ok_or_else(|| io(&json, "bad statement"))?;
    Ok((proof, st))
}

pub fn digest_hex(d: &Digest) -> String {
    d.to_hex()
}

/// Write the whole result folder. `manifest` and `voting_root` are the signed canonical bytes the
/// aggregator worked from.
pub fn save_result(
    dir: &Path,
    manifest: &[u8],
    voting_root: &[u8],
    agg: &ElectionAggregate,
) -> Result<(), String> {
    write(&dir.join(MANIFEST), manifest)?;
    write(&dir.join(VOTING_ROOT), voting_root)?;
    for (i, g) in agg.groups.iter().enumerate() {
        save_proof(&group_path(dir, i), &g.proof, &g.statement)?;
    }
    let merged = agg.merged.as_ref().map(|tree| {
        for (level, nodes) in tree.levels.iter().enumerate().skip(1) {
            for (i, n) in nodes.iter().enumerate() {
                save_proof(&merge_path(dir, level, i), &n.proof, &n.statement)?;
            }
        }
        Ok::<usize, String>(tree.levels.len() - 1)
    });
    let merged = merged.transpose()?;
    debug_assert!(merged.is_none_or(|l| l == levels_for(agg.groups.len())));
    // The final proof: the merge root, or the only group.
    match (&agg.merged, agg.groups.as_slice()) {
        (Some(tree), _) => {
            save_proof(&dir.join(FINAL), &tree.root().proof, &tree.root().statement)?
        }
        (None, [only]) => save_proof(&dir.join(FINAL), &only.proof, &only.statement)?,
        (None, _) => {}
    }
    let file = ElectionFile {
        format: FORMAT.into(),
        group_depth: agg.plan.group_depth,
        groups: agg.groups.len(),
        merged,
        statement: agg.statement.to_u32s(),
        group_roots: agg.group_roots().iter().map(digest_hex).collect(),
    };
    let json = serde_json::to_vec_pretty(&file).map_err(|e| io(dir, e))?;
    write(&dir.join(ELECTION), &json)
}

/// Write the folder of an election without a counted ballot. There is no proof in it: that no ballot was
/// left out is not proven (a voter whose ballot was counted holds the server's signed receipt).
/// `ballot_list` is the published list, in canonical bytes.
pub fn save_empty(
    dir: &Path,
    manifest: &[u8],
    voting_root: &[u8],
    ballot_list: &[u8],
) -> Result<(), String> {
    write(&dir.join(MANIFEST), manifest)?;
    write(&dir.join(VOTING_ROOT), voting_root)?;
    write(&dir.join(BALLOT_LIST), ballot_list)?;
    let file = ElectionFile {
        format: FORMAT.into(),
        group_depth: 0,
        groups: 0,
        merged: None,
        statement: Vec::new(),
        group_roots: Vec::new(),
    };
    let json = serde_json::to_vec_pretty(&file).map_err(|e| io(dir, e))?;
    write(&dir.join(ELECTION), &json)
}

impl ElectionFile {
    /// Whether this is the file of an election without a counted ballot: zero groups and nothing about
    /// any. `None` if it says zero groups but carries something a proof would need.
    pub fn is_empty_election(&self) -> Option<bool> {
        if self.groups != 0 {
            return Some(false);
        }
        (self.group_depth == 0
            && self.merged.is_none()
            && self.statement.is_empty()
            && self.group_roots.is_empty())
        .then_some(true)
    }
}
