// SPDX-License-Identifier: MIT OR Apache-2.0

//! `verifier-cli`: independent verification of an election result.
//!
//! ```text
//! verifier-cli election <election id> --admin-key <key file> [--gateway <url>] [--receipt <file>]
//!                       [--all-layers] [--recount]
//! verifier-cli verify <result folder> [--admin-key <key file>]
//! ```
//!
//! `election` reads the election from Ethereum and Arweave; `verify` checks a result folder on this disk, with a
//! full recount of its ballots. Both read the election's proof profile from its signed manifest.
//! Exit code 0 = valid, 1 = invalid, 2 = usage or input error, 3 = something could not be read, so not
//! everything was checked. See the library docs for the checks.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use zk_pqc_voting_verifier_cli::election::{Options, verify_election};
use zk_pqc_voting_verifier_cli::http::Http;
use zk_pqc_voting_verifier_cli::{NO_BALLOTS, read_key, tally_lines, verify_result};
use zkv_core::ElectionId;

const USAGE: &str = "\
usage: verifier-cli election <election id> --admin-key <key file> [options]
       verifier-cli verify <result folder> [--admin-key <key file>]

election: checks an election from its records on Ethereum and Arweave. No service of the election is asked.
  --admin-key <file>   the election administration's public key, from a source you trust
  --gateway <url>      Arweave gateway (default https://arweave.net)
  --receipt <file>     also look up your own ballot with the receipt you saved; nothing about it is sent
  --all-layers         check every proof below the final one, not only the few its key needs
  --recount            recommended: also download and check every ballot's own proof (about 122 KB each);
                       without it the result rests on the aggregate proof alone. A BabyBear⁸ election has
                       no aggregate proof and is always recounted (about 403 KB per ballot)
  ETH_RPC_URL          environment variable: the Ethereum node (it may contain an access key, so it is not
                       an option)

exit code: 0 valid, 1 invalid, 2 usage or input error, 3 not everything could be checked";

const GATEWAY: &str = "https://arweave.net";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outcome = match args.first().map(String::as_str) {
        Some("election") => election(&args[1..]),
        Some("verify") => folder(&args[1..]),
        _ => Err(USAGE.into()),
    };
    outcome.unwrap_or_else(|message| {
        eprintln!("{message}");
        ExitCode::from(2)
    })
}

/// The value that follows option `name`.
fn value<'a>(name: &str, it: &mut std::slice::Iter<'a, String>) -> Result<&'a str, String> {
    it.next()
        .map(String::as_str)
        .ok_or_else(|| format!("error: {name} needs a value"))
}

fn election(args: &[String]) -> Result<ExitCode, String> {
    let error = |e: String| format!("error: {e}");
    let (mut id, mut key, mut gateway) = (None, None, GATEWAY);
    let mut options = Options::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--admin-key" => key = Some(PathBuf::from(value(a, &mut it)?)),
            "--gateway" => gateway = value(a, &mut it)?,
            "--receipt" => options.receipt = Some(value(a, &mut it)?.into()),
            "--all-layers" => options.all_layers = true,
            "--recount" => options.recount = true,
            _ if a.starts_with('-') || id.is_some() => return Err(USAGE.into()),
            _ => {
                let parsed = ElectionId::from_hex(a);
                id = Some(parsed.map_err(|_| "error: the election id is 56 hexadecimal digits")?);
            }
        }
    }
    // Without a pinned key the check would only say that somebody signed something.
    let (Some(id), Some(key)) = (id, key) else {
        return Err(USAGE.into());
    };
    let key = read_key(&key).map_err(error)?;
    let node = std::env::var("ETH_RPC_URL").ok().filter(|u| !u.is_empty());
    let net = Http::new(gateway, node.as_deref()).map_err(error)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| error(e.to_string()))?;
    let print = |line: &str| println!("{line}");
    let exit = runtime.block_on(verify_election(&net, &id, &key, &options, &print));
    Ok(ExitCode::from(exit.code()))
}

fn folder(args: &[String]) -> Result<ExitCode, String> {
    let error = |e: String| format!("error: {e}");
    let (mut dir, mut key) = (None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--admin-key" => key = Some(PathBuf::from(value(a, &mut it)?)),
            _ if a.starts_with('-') || dir.is_some() => return Err(USAGE.into()),
            _ => dir = Some(PathBuf::from(a)),
        }
    }
    let dir = dir.ok_or(USAGE)?;
    let total = Instant::now();
    let key = key.map(|k| read_key(&k)).transpose().map_err(error)?;
    let report =
        verify_result(&dir, key.as_ref(), &mut |line| println!("{line}")).map_err(error)?;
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
    Ok(ExitCode::from(u8::from(!valid)))
}
