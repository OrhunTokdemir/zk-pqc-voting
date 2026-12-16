// SPDX-License-Identifier: MIT OR Apache-2.0

//! `verifier-cli`: independent verification of an election result.
//!
//! ```text
//! verifier-cli verify <result folder> [--admin-key <key file>]
//! ```
//!
//! Exit code 0 = valid, 1 = invalid, 2 = usage or input error. See the library docs for the checks.
//! Reading the result from Ethereum and Arweave comes in phase 11.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use zk_pqc_voting_verifier_cli::{NO_BALLOTS, read_key, tally_lines, verify_result};

const USAGE: &str = "usage: verifier-cli verify <result folder> [--admin-key <key file>]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut dir = None;
    let mut key = None;
    let mut it = args.iter();
    match it.next().map(String::as_str) {
        Some("verify") => {}
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    }
    while let Some(a) = it.next() {
        match a.as_str() {
            "--admin-key" => key = it.next().map(PathBuf::from),
            "-h" | "--help" => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
            _ => dir = Some(PathBuf::from(a)),
        }
    }
    let Some(dir) = dir else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let total = Instant::now();
    let key = match key.map(|k| read_key(&k)).transpose() {
        Ok(k) => k,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    match verify_result(&dir, key.as_ref(), &mut |line| println!("{line}")) {
        Ok(report) => {
            if let (Some(o), Some(m)) = (&report.outcome, &report.manifest) {
                println!("ballots: {}", o.valid_ballots);
                for line in tally_lines(m, &o.tally) {
                    println!("  {line}");
                }
                if o.valid_ballots == 0 {
                    println!("note: {NO_BALLOTS}");
                }
            }
            let valid = report.valid();
            println!(
                "result: {} ({:.1} s)",
                if valid { "VALID" } else { "INVALID" },
                total.elapsed().as_secs_f64()
            );
            if valid {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}
