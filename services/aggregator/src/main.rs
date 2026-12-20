// SPDX-License-Identifier: MIT OR Apache-2.0

//! `aggregator`: aggregation and publication of election results. Run from the repository root: the
//! configuration (`.env` layers) and `contracts/deployments` are read from the working directory.
//!
//! ```text
//! aggregator run                 the job queue loop (aggregate, chain_write); Ctrl+C stops it
//! aggregator chain …             publish a result folder on Ethereum by hand (see `aggregator chain`)
//! ```
//!
//! Keys used by `run`: `AGGREGATOR_MEMORY_BUDGET_GB`, `AGGREGATOR_GROUP_SIZE`, `AGGREGATOR_RESULTS_PATH`,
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

/// The loop: its settings from the configuration (worker.rs, tested against the committed layers), and a
/// voting database pool with the migrations applied.
async fn worker(config: &Config, root: &std::path::Path) -> Result<Worker, String> {
    let s = worker::LoopSettings::from_config(config)?;
    // One connection for the running job, one for the queue waiter, one spare.
    let pool = zkv_db::connect(config, Database::Voting, 3)
        .await
        .map_err(|e| e.to_string())?;
    zkv_db::migrate(&pool, Database::Voting)
        .await
        .map_err(|e| e.to_string())?;
    worker::report_wallet(&pool, &s.settings, s.eth_profile).await?;
    Ok(Worker {
        pool,
        settings: s.settings,
        eth_profile: s.eth_profile,
        paths: Paths::in_repo(root),
        results_dir: s.results_dir,
        memory_budget_gb: s.memory_budget_gb,
        max_group_depth: s.max_group_depth,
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
            if let Err(e) =
                zkv_net::metrics::start_logged(&config, "AGGREGATOR_METRICS_PORT", "aggregator")
                    .await
            {
                eprintln!("aggregator: {e}");
                return ExitCode::from(1);
            }
            zk_pqc_voting_aggregator::metrics::register();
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
            // A write records its transactions as the election's spending when the voting database is
            // reachable (docs/decisions.md, "Harcamaların kaydı"); without it the write goes on, printed only.
            let ledger = match &cmd {
                chain_cmd::Command::Write { .. } => {
                    match zkv_db::connect(&config, Database::Voting, 1).await {
                        Ok(pool) => Some(pool),
                        Err(e) => {
                            eprintln!(
                                "aggregator: the transactions will not be recorded in the database: {e}"
                            );
                            None
                        }
                    }
                }
                _ => None,
            };
            let mut out = std::io::stdout();
            match chain_cmd::run_recording(
                cmd,
                &settings,
                &Paths::in_repo(&root),
                ledger.as_ref(),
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
