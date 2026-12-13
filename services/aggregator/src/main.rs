// SPDX-License-Identifier: MIT OR Apache-2.0

//! `aggregator`: aggregation and publication of election results. Run from the repository root: the
//! configuration (`.env` layers) and `contracts/deployments` are read from the working directory.
//!
//! ```text
//! aggregator run                 the job queue loop (aggregate, chain_write); Ctrl+C stops it
//! aggregator chain …             publish a result folder on Ethereum by hand (see `aggregator chain`)
//! ```
//!
//! Keys used by `run`: `AGGREGATOR_MEMORY_BUDGET_GB`, `AGGREGATOR_GROUP_SIZE`, `AGGREGATOR_RESULTS_DIR`,
//! `ETH_PROFILE` (the loop writes to `anvil` only) and the database and chain keys.
//!
//! Exit code 0 = done, 1 = refused or failed, 2 = usage error.

use std::process::ExitCode;
use std::sync::Arc;

use zk_pqc_voting_aggregator::chain_cmd::{self, Paths, USAGE};
use zk_pqc_voting_aggregator::worker::{self, Worker};
use zkv_chain::Settings;
use zkv_chain::guard::Terminal;
use zkv_config::Config;
use zkv_db::Database;

const RUN_USAGE: &str = "usage:
  aggregator run
  aggregator chain …";

/// The loop's settings from the configuration; errors name the key, never a value.
async fn worker(config: &Config, root: &std::path::Path) -> Result<Worker, String> {
    let msg = |e: zkv_config::ConfigError| e.message().to_owned();
    let budget: f64 = config
        .require("AGGREGATOR_MEMORY_BUDGET_GB")
        .map_err(msg)?
        .parse()
        .ok()
        .filter(|g: &f64| g.is_finite() && *g >= 1.0)
        .ok_or("AGGREGATOR_MEMORY_BUDGET_GB: a number of GB, at least 1")?;
    let group_size: usize = config
        .require("AGGREGATOR_GROUP_SIZE")
        .map_err(msg)?
        .parse()
        .ok()
        .filter(|n: &usize| n.is_power_of_two() && (2..=32).contains(n))
        .ok_or("AGGREGATOR_GROUP_SIZE: a power of two from 2 to 32")?;
    let settings = Settings::from_config(config).map_err(|e| e.to_string())?;
    let eth_profile = config.eth_profile().map_err(msg)?;
    let results_dir = config.path("AGGREGATOR_RESULTS_DIR").map_err(msg)?;
    // One connection for the running job, one for the queue waiter, one spare.
    let pool = zkv_db::connect(config, Database::Voting, 3)
        .await
        .map_err(|e| e.to_string())?;
    zkv_db::migrate(&pool, Database::Voting)
        .await
        .map_err(|e| e.to_string())?;
    Ok(Worker {
        pool,
        settings,
        eth_profile,
        paths: Paths::in_repo(root),
        results_dir,
        memory_budget_gb: budget,
        max_group_depth: group_size.trailing_zeros() as usize,
        log: worker::stderr_log(),
    })
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Ok(root) = std::env::current_dir() else {
        eprintln!("aggregator: no working directory");
        return ExitCode::from(1);
    };
    let config = match zkv_config::load(&root) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("aggregator: {}", e.message());
            return ExitCode::from(1);
        }
    };
    match args.split_first() {
        Some((first, [])) if first == "run" => {
            let w = match worker(&config, &root).await {
                Ok(w) => Arc::new(w),
                Err(e) => {
                    eprintln!("aggregator: {e}");
                    return ExitCode::from(1);
                }
            };
            eprintln!(
                "aggregator: running (chain {}, results in {})",
                w.eth_profile.as_str(),
                w.results_dir.display()
            );
            tokio::select! {
                r = worker::run(w) => match r {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(e) => {
                        eprintln!("aggregator: {e}");
                        ExitCode::from(1)
                    }
                },
                _ = tokio::signal::ctrl_c() => ExitCode::SUCCESS,
            }
        }
        Some((first, rest)) if first == "chain" => {
            let cmd = match chain_cmd::parse(rest) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("aggregator: {e}\n{USAGE}");
                    return ExitCode::from(2);
                }
            };
            let settings = match Settings::from_config(&config) {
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
        _ => {
            eprintln!("{RUN_USAGE}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
