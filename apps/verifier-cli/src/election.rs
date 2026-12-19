// SPDX-License-Identifier: MIT OR Apache-2.0

//! `verifier-cli election`: an election checked from Ethereum and Arweave alone, with every service of the
//! election switched off if need be. What is checked, and what is trusted: `crates/verify`.

use std::path::{Path, PathBuf};
use std::time::Instant;

use zkv_core::{ElectionId, Vote};
use zkv_pq_crypto::mldsa::PublicKey;
use zkv_verify::{Check, CheckId, Event, Own, Problem, Status, Transport, Verdict, Verification};

use crate::{NO_BALLOTS, tally_lines};

/// What to check besides the signatures, the published lists, Ethereum's records and the final proof (a
/// BabyBear⁸ election has no final proof and is always recounted).
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Every proof below the final one, not only the few that its key needs.
    pub all_layers: bool,
    /// Every counted ballot's own proof as well (always, in a BabyBear⁸ election).
    pub recount: bool,
    /// The voter's receipt file. Read here and compared here; nothing about it is sent.
    pub receipt: Option<PathBuf>,
}

/// Printed after a result that was checked without `--recount` (docs/proof-profiles.md, "Bilinen sınırlar").
pub const NO_RECOUNT: &str = "note: without --recount the ballots rest on the aggregate proof alone, whose in-circuit \
verifier waits for an upstream fix (Plonky3-recursion PR #484); --recount verifies every ballot's own proof and is the \
recommended check";

/// How the command ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Valid,
    Invalid,
    /// The receipt file is not one (or not this election's); the election itself is not invalid.
    Input,
    /// Nothing is wrong, but something could not be read.
    Incomplete,
}

impl Exit {
    pub const fn code(self) -> u8 {
        match self {
            Self::Valid => 0,
            Self::Invalid => 1,
            Self::Input => 2,
            Self::Incomplete => 3,
        }
    }
}

/// Runs the checks and prints them as they finish.
pub async fn verify_election<T: Transport>(
    net: &T,
    election: &ElectionId,
    admin: &PublicKey,
    options: &Options,
    print: &dyn Fn(&str),
) -> Exit {
    let start = Instant::now();
    let on = |event: Event<'_>| match event {
        // The slow ones say that they began.
        Event::Started(id @ (CheckId::FinalProof | CheckId::Recount)) => {
            print(&format!("...   {}", id.title()));
        }
        Event::Started(_) => {}
        // About ten lines, however many records there are.
        Event::Progress { done, total, .. } => {
            if done == total || done.is_multiple_of(total.div_ceil(10)) {
                print(&format!("...     {done} of {total} read"));
            }
        }
        Event::Finished(check) => print(&line(check)),
    };
    let mut v = Verification::open(net, election, admin, &on).await;
    if let Some(m) = v.report.manifest.clone() {
        print(&format!(
            "note  published on Ethereum \"{}\" (chain {}) and Arweave \"{}\"",
            m.ethereum.profile, m.ethereum.chain_id, m.arweave.profile
        ));
        // A BabyBear⁸ election has no aggregate proof: the recount is its only check of the ballots, so it
        // always runs (docs/proof-profiles.md).
        let required = v.report.recount_required();
        print(&format!(
            "note  proof profile {}: {}",
            m.proof_profile.name(),
            if required {
                "no aggregate proof; every ballot's own proof is checked (full recount)"
            } else {
                "one aggregate proof for all ballots on Ethereum"
            }
        ));
        v.final_proof(options.all_layers, &on).await;
        if options.recount || required {
            v.recount(&on).await;
        }
        // Only a result that its signature and the published records support is shown.
        if let Some(result) = &v.report.result {
            print(&format!("ballots: {}", result.valid_ballots));
            for line in tally_lines(&m, &result.tally) {
                print(&format!("  {line}"));
            }
            if result.valid_ballots == 0 {
                print(&format!("note: {NO_BALLOTS}"));
            } else if !options.recount && !required {
                // Without the recount, the ballots behind this result were checked only through the aggregate proof,
                // whose in-circuit verifier waits for an upstream fix (Plonky3-recursion PR #484; docs/proof-profiles.md).
                // The recount verifies every ballot proof with the native verifier and does not depend on it.
                print(NO_RECOUNT);
            }
        }
    }
    let mut exit = match v.report.verdict() {
        Verdict::Valid => Exit::Valid,
        Verdict::Invalid => Exit::Invalid,
        Verdict::Incomplete => Exit::Incomplete,
    };
    if let Some(path) = &options.receipt {
        let own = own_ballot(&v, path, print);
        // A wrong election stays wrong, whatever the receipt says.
        if exit != Exit::Invalid && own != Exit::Valid {
            exit = own;
        }
    }
    print(&format!(
        "result: {} ({:.1} s)",
        match exit {
            Exit::Valid => "VALID",
            Exit::Invalid => "INVALID",
            Exit::Input => "the receipt could not be used",
            Exit::Incomplete => "NOT FULLY CHECKED",
        },
        start.elapsed().as_secs_f64()
    ));
    exit
}

/// `ok`, `FAIL` or `??` (could not be checked), the check, and its detail.
fn line(check: &Check) -> String {
    let mark = match check.status {
        Status::Passed => "ok  ",
        Status::Failed => "FAIL",
        Status::Unchecked => "??  ",
    };
    format!("{mark}  {}: {}", check.id.title(), check.detail)
}

/// The voter's own ballot, by the receipt file. The vote is printed: the person asked for it, on their own
/// machine.
fn own_ballot<T: Transport>(v: &Verification<'_, T>, path: &Path, print: &dyn Fn(&str)) -> Exit {
    let Ok(file) = std::fs::read(path) else {
        print("??    your ballot: the receipt file could not be read");
        return Exit::Input;
    };
    let choice = |vote: Vote| {
        let manifest = v.report.manifest.as_ref();
        manifest
            .and_then(|m| m.candidates.get(vote.0 as usize))
            .map_or("blank vote".to_owned(), |c| c.name.clone())
    };
    match v.own_receipt(&file) {
        Ok(Own::Counted(vote)) => {
            print(&format!("ok    your ballot is counted: {}", choice(vote)));
            Exit::Valid
        }
        Ok(Own::CountedDifferently { receipt, listed }) => {
            print(&format!(
                "FAIL  your ballot: the server's signed receipt says {}, the published list {}. Keep the \
                 receipt: it is evidence for a complaint",
                choice(receipt),
                choice(listed)
            ));
            Exit::Invalid
        }
        Ok(Own::Missing) => {
            print(
                "FAIL  your ballot is not in the published list, although the server signed its receipt. \
                 Keep the receipt: it is evidence for a complaint",
            );
            Exit::Invalid
        }
        Err(fault) => {
            print(&format!("??    your ballot: {fault}"));
            if fault.problem == Problem::Depends {
                Exit::Incomplete
            } else {
                Exit::Input
            }
        }
    }
}
