// SPDX-License-Identifier: MIT OR Apache-2.0

//! Independent verification of an election result, without trusting the aggregator or any other service.
//!
//! - [`election`] reads the election from Ethereum and Arweave alone (the checks: `crates/verify`).
//! - [`verify_result`] checks a result folder of the aggregator ([`zkv_circuits::publish`]) on this disk,
//!   before anything is published: the administration's tool runs it before it signs the result.
//!
//! The folder check (adapted from `plonky3-test-with-wasm@90ee868`, `bin/verify_election.rs`) does, from
//! scratch:
//! 1. the manifest's signature under the administration key the user trusts (`--admin-key`; without
//!    it, the manifest's own key is used and its SHA-256 fingerprint printed for comparison);
//! 2. the administration-signed voting root: same election id and tree depth as the manifest;
//! 3. every group proof, against a group verifier key derived here from the circuit alone;
//! 4. the chain of group statements: one voting root and election id, strictly increasing
//!    nullifiers across group borders (nobody voted twice), the running tally and receipt
//!    commitment; that it starts empty, ends at the last group and adds up to its ballot count;
//! 5. the merge tree, if any: every merge key rebuilt here, every merged proof verified, and the
//!    final statement equal to the chain of the groups;
//! 6. that `final.bin` is the top proof and `final.json` its statement;
//! 7. that the published group receipt roots fold to the proven receipt commitment;
//! 8. the **full recount** (docs/decisions.md, "Faz 11b"): every counted ballot's own proof
//!    (`ballots/ballot-<i>.bin`, the items published on Arweave) is verified with the native verifier against
//!    the signed voting root, the ballots are exactly the published list (`ballot-list.bin`), and the list
//!    gives the proven count: the tally, the number of ballots, the receipt commitment (in the aggregator's
//!    groups) and `nullifiers.bin`. This does not rest on the aggregate proof, whose in-circuit verifier waits
//!    for an upstream fix (Plonky3-recursion PR #484); a folder without the ballots is refused;
//! 9. if the folder holds the signed result: that the administration signed exactly this outcome.
//!
//! An election in which no valid ballot was counted has no proof. Steps 3 to 8 are then replaced by one:
//! the published ballot list is this election's and is empty ([`NO_BALLOTS`] is printed with the
//! outcome). **That is not a proof that nobody's ballot was left out**; a voter whose ballot was counted
//! holds the voting server's signed receipt, which contradicts the empty list.
//!
//! A **BabyBear⁸** election's folder (docs/proof-profiles.md) has no aggregate proof: steps 3 to 7 do not exist,
//! the voting root is the wide one, and the outcome is the recount's alone: every ballot's BabyBear⁸ proof, the
//! tally and the wide receipt commitment folded over the list, and `nullifiers.bin` as the SHA-256 of each N_e.

pub mod election;
pub mod http;

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use zkv_api::publication::{BallotList, BallotProofItem};
use zkv_api::wide;
use zkv_circuits::aggregate::{AggregateStatement, AggregateVerifier, MAX_GROUP_DEPTH};
use zkv_circuits::ballot::{Ballot, ElectionShape, verify_ballots};
use zkv_circuits::election::verify_groups;
use zkv_circuits::merge::{levels_for, pairs, verify_tree};
use zkv_circuits::publish::{
    BALLOT_LIST, BALLOTS, ELECTION, ElectionFile, FINAL, FORMAT, GROUPS, MANIFEST, MERGES,
    SIGNED_RESULT, VOTING_ROOT, ballot_path, group_path, load_proof, merge_path,
};
use zkv_circuits::receipts::{Receipts, receipt_commitment, wide_receipt_commitment};
use zkv_circuits::stark_bb8;
use zkv_core::ElectionId;
use zkv_core::codec::from_canonical_bytes;
use zkv_core::field::{Digest, WideDigest};
use zkv_core::manifest::{Manifest, ProofProfile, SignedManifest};
use zkv_core::merkle::depth_supported;
use zkv_core::statement::{ElectionResult, Signed, VotingRoot};
use zkv_pq_crypto::hash::sha256;
use zkv_pq_crypto::mldsa::PublicKey;

/// The aggregator's file of the N_e for Ethereum's record (`services/aggregator`, `chain_cmd::NULLIFIERS`).
pub const NULLIFIERS: &str = "nullifiers.bin";

/// Outcome of a verification.
#[derive(Debug)]
pub struct Report {
    /// `(check, passed, detail)` in order.
    pub checks: Vec<(String, bool, String)>,
    /// What the folder shows, once the group chain and the recount (or the empty ballot list) verified.
    pub outcome: Option<Outcome>,
    pub manifest: Option<Manifest>,
    /// The number of commitments under the folder's signed voting root, once its signature verified.
    pub prepared: Option<u32>,
}

/// The outcome of an election: proven by the group chain and recounted, recounted (BabyBear⁸), or all zeros
/// with an empty ballot list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub valid_ballots: u32,
    /// Votes per choice, in manifest order (the blank vote last, if allowed).
    pub tally: Vec<u32>,
    pub receipt_commitment: ReceiptCommitment,
}

/// The receipt commitment of either proof profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptCommitment {
    /// BabyBear⁴: the commitment over the groups' receipt roots.
    Narrow(Digest),
    /// BabyBear⁸: the wide commitment folded over the ballot list.
    Wide(WideDigest),
}

impl Outcome {
    /// Whether `result` states exactly this outcome for `election`. Its other counts (eligible voters,
    /// commitments) are those of the signed trees, which are not in the folder.
    pub fn matches(&self, result: &ElectionResult, election: &ElectionId) -> bool {
        result.election_id == *election
            && result.tally == self.tally
            && result.valid_ballots == self.valid_ballots
            && self.receipt_commitment == ReceiptCommitment::Narrow(result.receipt_commitment)
    }

    /// [`Self::matches`] for a BabyBear⁸ election's result.
    pub fn matches_wide(
        &self,
        result: &zkv_core::statement::wide::ElectionResult,
        election: &ElectionId,
    ) -> bool {
        result.election_id == *election
            && result.tally == self.tally
            && result.valid_ballots == self.valid_ballots
            && self.receipt_commitment == ReceiptCommitment::Wide(result.receipt_commitment)
    }
}

/// Shown with the outcome of an election without a counted ballot: here, by the administration's tool
/// before it signs, and (translated) by the voter application.
pub const NO_BALLOTS: &str = "Bu oylamada geçerli oy kullanılmadı. Oylamanın yeniden yapılması seçim kurumunun \
değerlendirmesindedir. (No valid vote was cast in this election; whether it is held again is for the \
election authority to decide.)";

/// How the full recount's check begins (step 8).
const RECOUNT: &str = "full recount:";

impl Report {
    pub fn valid(&self) -> bool {
        !self.checks.is_empty() && self.checks.iter().all(|c| c.1)
    }

    /// Whether the full recount ran and passed: every counted ballot's own proof was verified here. The
    /// administration's tool signs a result with ballots only then.
    pub fn recounted(&self) -> bool {
        self.checks.iter().any(|c| c.0.starts_with(RECOUNT) && c.1)
    }

    fn check(&mut self, what: &str, ok: bool, detail: impl Into<String>) -> bool {
        self.checks.push((what.into(), ok, detail.into()));
        ok
    }
}

/// Progress lines (check results and timings) as they happen.
pub type Log<'a> = &'a mut dyn FnMut(&str);

fn check(r: &mut Report, log: Log<'_>, what: &str, ok: bool, detail: String) -> bool {
    log(&format!(
        "{}  {what}{}",
        if ok { "ok  " } else { "FAIL" },
        if detail.is_empty() {
            String::new()
        } else {
            format!(": {detail}")
        }
    ));
    r.check(what, ok, detail)
}

fn read(dir: &Path, name: &str) -> Result<Vec<u8>, String> {
    std::fs::read(dir.join(name)).map_err(|e| format!("{}: {e}", dir.join(name).display()))
}

/// Admin key from a file: base64 text or the raw 1952 bytes.
pub fn read_key(path: &Path) -> Result<PublicKey, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    PublicKey::from_slice(&bytes)
        .or_else(|_| PublicKey::from_base64(String::from_utf8_lossy(&bytes).trim()))
        .map_err(|_| format!("{}: not an ML-DSA-65 public key", path.display()))
}

/// Verify the result folder `dir`. `Err` only for unreadable or malformed input; a failed check
/// is a report with `valid() == false`.
pub fn verify_result(
    dir: &Path,
    trusted_admin: Option<&PublicKey>,
    log: Log<'_>,
) -> Result<Report, String> {
    let mut r = Report {
        checks: Vec::new(),
        outcome: None,
        manifest: None,
        prepared: None,
    };

    // 1. Manifest.
    let signed_manifest = SignedManifest::from_canonical_bytes(&read(dir, MANIFEST)?)
        .map_err(|e| format!("{MANIFEST}: {e}"))?;
    let own_key = signed_manifest.manifest.keys.admin.clone();
    let admin = match trusted_admin {
        Some(k) => k.clone(),
        None => {
            log(&format!(
                "note  admin key not pinned: compare its SHA-256 {} with the published fingerprint",
                hex::encode(sha256(own_key.as_bytes()))
            ));
            own_key
        }
    };
    let manifest = match signed_manifest.verify(&admin) {
        Ok(m) => m.clone(),
        Err(e) => {
            check(
                &mut r,
                log,
                "manifest signed by the trusted admin key",
                false,
                e.to_string(),
            );
            return Ok(r);
        }
    };
    check(
        &mut r,
        log,
        "manifest signed by the trusted admin key",
        true,
        String::new(),
    );
    if manifest.proof_profile == ProofProfile::BabyBear8 {
        verify_wide(&mut r, log, dir, &manifest)?;
        r.manifest = Some(manifest);
        return Ok(r);
    }

    // 2. Voting root.
    let signed_root: Signed<VotingRoot> = from_canonical_bytes(&read(dir, VOTING_ROOT)?)
        .map_err(|e| format!("{VOTING_ROOT}: {e}"))?;
    let root = match signed_root.verify(&manifest.keys.admin) {
        Ok(v) => v.clone(),
        Err(e) => {
            check(
                &mut r,
                log,
                "voting root signed by the admin",
                false,
                e.to_string(),
            );
            return Ok(r);
        }
    };
    r.prepared = Some(root.leaf_count);
    let same = root.election_id == manifest.election_id && root.tree_depth == manifest.tree_depth;
    check(
        &mut r,
        log,
        "voting root signed by the admin, for this election and depth",
        same,
        String::new(),
    );
    let shape = ElectionShape {
        voting_root: root.root,
        election_id: manifest.election_id,
        tree_depth: usize::from(manifest.tree_depth),
        choices: manifest.choice_count(),
    };

    // 3–4. Groups and their chain.
    let e: ElectionFile =
        serde_json::from_slice(&read(dir, ELECTION)?).map_err(|e| format!("{ELECTION}: {e}"))?;
    if e.format != FORMAT {
        return Err(format!("{ELECTION}: unknown format {}", e.format));
    }
    let empty = e
        .is_empty_election()
        .ok_or_else(|| format!("{ELECTION}: zero groups with a statement or group roots"))?;
    if empty {
        // No counted ballot, no proof: the published list must be this election's and empty, and
        // nothing that looks like a proof may lie beside it.
        let list = BallotList::from_bytes(&read(dir, BALLOT_LIST)?)
            .map_err(|e| format!("{BALLOT_LIST}: {e}"))?;
        let no_proof = [GROUPS, MERGES, BALLOTS]
            .iter()
            .all(|d| !dir.join(d).exists())
            && !dir.join(FINAL).with_extension("bin").exists();
        let ok = list.election_id == manifest.election_id && list.entries.is_empty() && no_proof;
        check(
            &mut r,
            log,
            "no valid ballot was counted: the published ballot list is empty (there is no proof)",
            ok,
            String::new(),
        );
        if ok {
            r.outcome = Some(Outcome {
                valid_ballots: 0,
                tally: vec![0; shape.choices as usize],
                receipt_commitment: ReceiptCommitment::Narrow(receipt_commitment(&[])),
            });
        }
        check_signed_result(&mut r, log, dir, &manifest)?;
        r.manifest = Some(manifest);
        return Ok(r);
    }
    if !depth_supported(shape.tree_depth)
        || !(1..=MAX_GROUP_DEPTH).contains(&e.group_depth)
        || e.groups > 1 << shape.tree_depth
    {
        return Err(format!(
            "{ELECTION}: unsupported tree depth, group depth or group count"
        ));
    }
    check(
        &mut r,
        log,
        "group size within the manifest's",
        manifest
            .group_size()
            .is_some_and(|g| 1usize << e.group_depth <= usize::from(g)),
        format!("{} slots", 1 << e.group_depth),
    );
    let groups = (0..e.groups)
        .map(|i| load_proof(&group_path(dir, i)))
        .collect::<Result<Vec<_>, _>>()?;
    let t = Instant::now();
    let key = AggregateVerifier::derive_group(shape.tree_depth, shape.choices, e.group_depth)
        .map_err(|e| format!("derive group key: {e}"))?;
    log(&format!(
        "time  derive the group verifier key: {:.1} s",
        t.elapsed().as_secs_f64()
    ));
    let t = Instant::now();
    let chained = verify_groups(&key, &groups);
    log(&format!(
        "time  verify group proofs and their chain: {:.1} s",
        t.elapsed().as_secs_f64()
    ));
    let statement = match chained {
        Ok(st) => st,
        Err(err) => {
            check(
                &mut r,
                log,
                "group proofs and chain",
                false,
                err.to_string(),
            );
            return Ok(r);
        }
    };
    check(
        &mut r,
        log,
        "group proofs and chain (no nullifier twice, tally carried)",
        true,
        String::new(),
    );
    let election = statement.check_election(&shape);
    check(
        &mut r,
        log,
        "chain matches the signed election",
        election.is_ok(),
        election.err().unwrap_or_default(),
    );
    let claimed = AggregateStatement::from_u32s(&e.statement);
    check(
        &mut r,
        log,
        "chain equals the published statement",
        claimed.as_ref() == Some(&statement),
        String::new(),
    );

    // 5. Merge tree.
    let mut top = group_path(dir, 0);
    if let Some(levels) = e.merged {
        if levels != levels_for(e.groups) {
            return Err(format!(
                "{ELECTION}: {levels} merge levels for {} groups",
                e.groups
            ));
        }
        let mut tree = vec![
            groups
                .into_iter()
                .map(|(p, s)| (Arc::new(p), s))
                .collect::<Vec<_>>(),
        ];
        let mut width = e.groups;
        for level in 1..=levels {
            let (ps, carry) = pairs(width);
            width = ps.len() + usize::from(carry);
            tree.push(
                (0..width)
                    .map(|i| load_proof(&merge_path(dir, level, i)).map(|(p, s)| (Arc::new(p), s)))
                    .collect::<Result<Vec<_>, _>>()?,
            );
        }
        let t = Instant::now();
        let merged = verify_tree(&key, &tree);
        log(&format!(
            "time  rebuild merge keys and verify the merge tree: {:.1} s",
            t.elapsed().as_secs_f64()
        ));
        let detail = merged
            .as_ref()
            .err()
            .map(ToString::to_string)
            .unwrap_or_default();
        check(
            &mut r,
            log,
            "merged proof states the same election",
            merged.is_ok_and(|st| st == statement),
            detail,
        );
        top = merge_path(dir, levels, 0);
    }

    // 6. The final proof.
    if e.merged.is_some() || e.groups == 1 {
        let same_proof = std::fs::read(dir.join(FINAL).with_extension("bin"))
            .ok()
            .is_some_and(|f| {
                std::fs::read(top.with_extension("bin")).ok().as_deref() == Some(f.as_slice())
            });
        let final_statement = load_proof(&dir.join(FINAL)).ok().map(|(_, s)| s);
        check(
            &mut r,
            log,
            "final.bin is the top proof and final.json its statement",
            same_proof && final_statement.as_ref() == Some(&statement),
            String::new(),
        );
    }

    // 7. Receipt roots.
    let roots: Option<Vec<Digest>> = e
        .group_roots
        .iter()
        .map(|h| Digest::from_hex(h).ok())
        .collect();
    check(
        &mut r,
        log,
        "published group receipt roots fold to the proven receipt commitment",
        roots.is_some_and(|roots| {
            roots.len() == e.groups && receipt_commitment(&roots) == statement.receipt_commitment()
        }),
        String::new(),
    );
    let proven = Outcome {
        valid_ballots: statement.count,
        tally: statement.tally(),
        receipt_commitment: ReceiptCommitment::Narrow(statement.receipt_commitment()),
    };

    // 8. The full recount, without the aggregate proof.
    let slots = 1usize << e.group_depth;
    let recounted = recount_narrow(dir, &manifest, &shape, slots, log)?;
    let detail = match &recounted {
        Ok(o) if *o == proven => format!("{} ballots", o.valid_ballots),
        Ok(_) => "the ballots give another result than the aggregate proof".into(),
        Err(why) => why.clone(),
    };
    let same = recounted.as_ref().is_ok_and(|o| *o == proven);
    if !check(
        &mut r,
        log,
        &format!("{RECOUNT} every ballot's own proof, the list gives the proven result"),
        same,
        detail,
    ) {
        return Ok(r);
    }
    r.outcome = Some(proven);
    check_signed_result(&mut r, log, dir, &manifest)?;
    r.manifest = Some(manifest);
    Ok(r)
}

/// The published ballot list's items, `ballots/ballot-<i>.bin` for every listed ballot: exactly as many files as
/// entries, none more.
fn ballot_files(dir: &Path, entries: usize) -> Result<Vec<Vec<u8>>, String> {
    let present = match std::fs::read_dir(dir.join(BALLOTS)) {
        Ok(files) => files.count(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
        Err(e) => return Err(format!("{BALLOTS}: {e}")),
    };
    if present != entries {
        return Err(format!(
            "{BALLOTS}: {present} ballot files for {entries} listed ballots"
        ));
    }
    (0..entries)
        .map(|i| {
            std::fs::read(ballot_path(dir, i))
                .map_err(|_| format!("{BALLOTS}: ballot {i} is missing"))
        })
        .collect()
}

/// `nullifiers.bin` holds exactly `expected` (absent when nothing was counted).
fn nullifier_file(dir: &Path, expected: &[u8]) -> Result<(), String> {
    match std::fs::read(dir.join(NULLIFIERS)) {
        Ok(b) if b == expected && !expected.is_empty() => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && expected.is_empty() => Ok(()),
        _ => Err(format!("{NULLIFIERS} is not the list's")),
    }
}

/// Step 8 of a BabyBear⁴ folder: every listed ballot's own proof, and what the list gives in the aggregator's
/// groups of `slots`. `Ok(Err(why))`: the folder does not hold together.
fn recount_narrow(
    dir: &Path,
    manifest: &Manifest,
    shape: &ElectionShape,
    slots: usize,
    log: Log<'_>,
) -> Result<Result<Outcome, String>, String> {
    let list = match BallotList::from_bytes(&read(dir, BALLOT_LIST)?) {
        Ok(l) => l,
        Err(e) => return Ok(Err(format!("{BALLOT_LIST}: {e}"))),
    };
    if list.election_id != manifest.election_id
        || !list.entries.iter().all(|e| manifest.is_valid_vote(e.vote))
    {
        return Ok(Err(format!(
            "{BALLOT_LIST}: another election's, or a vote off the ballot"
        )));
    }
    let files = match ballot_files(dir, list.entries.len()) {
        Ok(f) => f,
        Err(why) => return Ok(Err(why)),
    };
    let mut ballots = Vec::with_capacity(files.len());
    for (bytes, entry) in files.iter().zip(&list.entries) {
        let Ok(item) = BallotProofItem::from_bytes(bytes) else {
            return Ok(Err(format!("{BALLOTS}: a ballot item is not readable")));
        };
        if item.election_id != manifest.election_id
            || item.nullifier != entry.nullifier
            || item.vote != entry.vote
        {
            return Ok(Err(format!("{BALLOTS}: an item is not the listed ballot")));
        }
        ballots.push(Ballot {
            nullifier: item.nullifier,
            vote: item.vote,
            proof: item.proof.0,
        });
    }
    let t = Instant::now();
    let wrong = verify_ballots(&ballots, shape)
        .iter()
        .filter(|v| v.is_err())
        .count();
    log(&format!(
        "time  verify {} ballot proofs one by one: {:.1} s",
        ballots.len(),
        t.elapsed().as_secs_f64()
    ));
    if wrong > 0 {
        return Ok(Err(format!("{wrong} ballots have no valid proof")));
    }
    let roots = list
        .pairs()
        .chunks(slots)
        .map(|group| Receipts::padded(group, slots).map(|r| r.root()))
        .collect::<Result<Vec<Digest>, _>>();
    let Ok(roots) = roots else {
        return Ok(Err(format!("{BALLOT_LIST} does not fit the groups")));
    };
    let record: Vec<u8> = list
        .entries
        .iter()
        .flat_map(|e| e.nullifier.0.to_bytes())
        .collect();
    if let Err(why) = nullifier_file(dir, &record) {
        return Ok(Err(why));
    }
    Ok(Ok(Outcome {
        valid_ballots: list.entries.len() as u32,
        tally: tally_of(list.entries.iter().map(|e| e.vote), manifest.choice_count()),
        receipt_commitment: ReceiptCommitment::Narrow(receipt_commitment(&roots)),
    }))
}

/// Votes per choice of a list whose votes were checked against the manifest.
fn tally_of(votes: impl Iterator<Item = zkv_core::Vote>, choices: u32) -> Vec<u32> {
    let mut tally = vec![0u32; choices as usize];
    for v in votes {
        tally[v.0 as usize] += 1;
    }
    tally
}

/// A BabyBear⁸ election's folder (module docs): the wide voting root, no aggregate proof, and the outcome from
/// the recount of every ballot.
fn verify_wide(
    r: &mut Report,
    log: Log<'_>,
    dir: &Path,
    manifest: &Manifest,
) -> Result<(), String> {
    use zkv_core::statement::wide::{ElectionResult, VotingRoot};

    let signed_root: Signed<VotingRoot> = from_canonical_bytes(&read(dir, VOTING_ROOT)?)
        .map_err(|e| format!("{VOTING_ROOT}: {e}"))?;
    let Ok(root) = signed_root.verify(&manifest.keys.admin) else {
        check(
            r,
            log,
            "voting root signed by the admin",
            false,
            String::new(),
        );
        return Ok(());
    };
    r.prepared = Some(root.leaf_count);
    let same = root.election_id == manifest.election_id && root.tree_depth == manifest.tree_depth;
    if !check(
        r,
        log,
        "voting root signed by the admin, for this election and depth",
        same,
        String::new(),
    ) {
        return Ok(());
    }
    let aggregated = [GROUPS, MERGES].iter().any(|d| dir.join(d).exists())
        || [ELECTION, &format!("{FINAL}.bin")]
            .iter()
            .any(|f| dir.join(f).exists());
    if !check(
        r,
        log,
        "BabyBear⁸: no aggregate proof, the count is the recount",
        !aggregated,
        String::new(),
    ) {
        return Ok(());
    }
    let shape = stark_bb8::ElectionShape {
        voting_root: root.root,
        election_id: manifest.election_id,
        tree_depth: usize::from(manifest.tree_depth),
        choices: manifest.choice_count(),
    };
    let what = &format!("{RECOUNT} every ballot's own proof, the list gives the result");
    let outcome = match recount_wide(dir, manifest, &shape, log)? {
        Ok(o) => {
            check(r, log, what, true, format!("{} ballots", o.valid_ballots));
            o
        }
        Err(why) => {
            check(r, log, what, false, why);
            return Ok(());
        }
    };
    if dir.join(SIGNED_RESULT).exists() {
        let signed: Signed<ElectionResult> = from_canonical_bytes(&read(dir, SIGNED_RESULT)?)
            .map_err(|e| format!("{SIGNED_RESULT}: {e}"))?;
        let ok = signed.verify(&manifest.keys.admin).is_ok()
            && outcome.matches_wide(&signed.statement, &manifest.election_id);
        check(
            r,
            log,
            "the administration signed exactly this outcome",
            ok,
            String::new(),
        );
    } else {
        log("note  the result is not signed yet");
    }
    r.outcome = Some(outcome);
    Ok(())
}

/// The recount of a BabyBear⁸ folder: every listed ballot's BabyBear⁸ proof, and what the list gives.
fn recount_wide(
    dir: &Path,
    manifest: &Manifest,
    shape: &stark_bb8::ElectionShape,
    log: Log<'_>,
) -> Result<Result<Outcome, String>, String> {
    let list = match wide::BallotList::from_bytes(&read(dir, BALLOT_LIST)?) {
        Ok(l) => l,
        Err(e) => return Ok(Err(format!("{BALLOT_LIST}: {e}"))),
    };
    if list.election_id != manifest.election_id
        || !list.entries.iter().all(|e| manifest.is_valid_vote(e.vote))
    {
        return Ok(Err(format!(
            "{BALLOT_LIST}: another election's, or a vote off the ballot"
        )));
    }
    let files = match ballot_files(dir, list.entries.len()) {
        Ok(f) => f,
        Err(why) => return Ok(Err(why)),
    };
    let mut ballots = Vec::with_capacity(files.len());
    for (bytes, entry) in files.iter().zip(&list.entries) {
        let Ok(item) = wide::BallotProofItem::from_bytes(bytes) else {
            return Ok(Err(format!("{BALLOTS}: a ballot item is not readable")));
        };
        if item.election_id != manifest.election_id
            || item.nullifier != entry.nullifier
            || item.vote != entry.vote
        {
            return Ok(Err(format!("{BALLOTS}: an item is not the listed ballot")));
        }
        ballots.push(stark_bb8::Ballot {
            nullifier: item.nullifier,
            vote: item.vote,
            proof: item.proof.0,
        });
    }
    let t = Instant::now();
    let wrong = stark_bb8::verify_ballots(&ballots, shape)
        .iter()
        .filter(|v| v.is_err())
        .count();
    log(&format!(
        "time  verify {} BabyBear⁸ ballot proofs one by one: {:.1} s",
        ballots.len(),
        t.elapsed().as_secs_f64()
    ));
    if wrong > 0 {
        return Ok(Err(format!("{wrong} ballots have no valid proof")));
    }
    if let Err(why) = nullifier_file(dir, &list.nullifier_record().concat()) {
        return Ok(Err(why));
    }
    let pairs: Vec<_> = list.entries.iter().map(|e| (e.nullifier, e.vote)).collect();
    Ok(Ok(Outcome {
        valid_ballots: pairs.len() as u32,
        tally: tally_of(list.entries.iter().map(|e| e.vote), manifest.choice_count()),
        receipt_commitment: ReceiptCommitment::Wide(wide_receipt_commitment(&pairs)),
    }))
}

/// 8. The signed result, if the folder already holds it.
fn check_signed_result(
    r: &mut Report,
    log: Log<'_>,
    dir: &Path,
    manifest: &Manifest,
) -> Result<(), String> {
    if !dir.join(SIGNED_RESULT).exists() {
        log("note  the result is not signed yet");
        return Ok(());
    }
    let signed: Signed<ElectionResult> = from_canonical_bytes(&read(dir, SIGNED_RESULT)?)
        .map_err(|e| format!("{SIGNED_RESULT}: {e}"))?;
    let ok = signed.verify(&manifest.keys.admin).is_ok()
        && r.outcome
            .as_ref()
            .is_some_and(|o| o.matches(&signed.statement, &manifest.election_id));
    check(
        r,
        log,
        "the administration signed exactly this outcome",
        ok,
        String::new(),
    );
    Ok(())
}

/// One line per choice: `name: votes`.
pub fn tally_lines(manifest: &Manifest, tally: &[u32]) -> Vec<String> {
    tally
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let name = manifest
                .candidates
                .get(i)
                .map_or("blank vote", |c| c.name.as_str());
            format!("{name}: {n}")
        })
        .collect()
}
