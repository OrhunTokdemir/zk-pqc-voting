// SPDX-License-Identifier: MIT OR Apache-2.0

//! `aggregator`: publication of an election result (phase 7: `aggregator chain …`; the aggregation loop
//! comes in phase 8). Run from the repository root: the configuration (`.env`) and
//! `contracts/deployments` are read from the working directory.
//!
//! Exit code 0 = done, 1 = refused or failed, 2 = usage error.

use std::process::ExitCode;

use zk_pqc_voting_aggregator::chain_cmd::{self, Paths, USAGE};
use zkv_chain::Settings;
use zkv_chain::guard::Terminal;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = match args.split_first() {
        Some((first, rest)) if first == "chain" => match chain_cmd::parse(rest) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("aggregator: {e}\n{USAGE}");
                return ExitCode::from(2);
            }
        },
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let Ok(root) = std::env::current_dir() else {
        eprintln!("aggregator: no working directory");
        return ExitCode::from(1);
    };
    let settings = match zkv_config::load(&root)
        .map_err(|e| e.message().to_owned())
        .and_then(|c| Settings::from_config(&c).map_err(|e| e.to_string()))
    {
        Ok(s) => s,
        Err(e) => {
            eprintln!("aggregator: {e}");
            return ExitCode::from(1);
        }
    };
    let mut out = std::io::stdout();
    match chain_cmd::run(
        cmd,
        &settings,
        &Paths::in_repo(&root),
        &mut Terminal,
        &mut out,
    )
    .await
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("aggregator: {e}");
            ExitCode::from(1)
        }
    }
}
