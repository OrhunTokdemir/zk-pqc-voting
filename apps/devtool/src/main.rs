// SPDX-License-Identifier: MIT OR Apache-2.0

//! `devtool`: whole elections with fake voters on this machine (see `devtool` without arguments).
//! Run from the repository root; the configuration comes from the `.env` layers (`ZKV_CONFIG=e2e` for
//! the end-to-end test).
//!
//! Exit codes: 0 = every check passed, 1 = a check failed or the run could not go on, 2 = usage error,
//! refused profile (devtool has no main-network profile) or refused development convenience.

use std::process::ExitCode;

use zk_pqc_voting_devtool::args::{self, Command, Conveniences, EXIT_USAGE, USAGE};
use zk_pqc_voting_devtool::{estimate, paper, report, scenario, voter_config};

#[tokio::main]
async fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let command = match args::parse(&argv) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("devtool: {e}\n{USAGE}");
            return ExitCode::from(EXIT_USAGE);
        }
    };
    let Ok(root) = std::env::current_dir() else {
        eprintln!("devtool: no working directory");
        return ExitCode::from(1);
    };
    match command {
        Command::Report { dir, out } => match report::build(&dir, out.as_deref(), &root) {
            Ok(folder) => {
                println!("{}", folder.display());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("devtool: {e}");
                ExitCode::from(1)
            }
        },
        Command::ReportPaper { dirs, out } => {
            let dirs: Vec<&std::path::Path> = dirs.iter().map(|d| d.as_path()).collect();
            let written = paper::paper(&dirs).and_then(|text| match &out {
                Some(file) => std::fs::write(file, text)
                    .map(|()| println!("{}", file.display()))
                    .map_err(|e| format!("{}: {e}", file.display())),
                None => {
                    print!("{text}");
                    Ok(())
                }
            });
            match written {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("devtool: {e}");
                    ExitCode::from(1)
                }
            }
        }
        Command::Estimate(e) => {
            let config = match zkv_config::load(&root) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("devtool: {}", e.message());
                    return ExitCode::from(1);
                }
            };
            let done = async {
                let figures = estimate::run(&config, &root, &e).await?;
                if let Some(file) = &e.json {
                    let json = serde_json::to_string_pretty(&figures).map_err(|e| e.to_string())?;
                    std::fs::write(file, json + "\n")
                        .map_err(|e| format!("{}: {e}", file.display()))?;
                }
                Ok::<_, String>(estimate::text(&figures))
            };
            match done.await {
                Ok(text) => {
                    print!("{text}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("devtool: {e}");
                    ExitCode::from(1)
                }
            }
        }
        Command::VoterConfig(c) => {
            let written = zkv_config::load(&root)
                .map_err(|e| e.message().to_owned())
                .and_then(|config| {
                    voter_config::write(&config, &c.out, c.max_delay_ms, c.verifier.as_deref())
                });
            written_to(written, &c.out)
        }
        Command::VerifierConfig { out } => {
            let written = zkv_config::load(&root)
                .map_err(|e| e.message().to_owned())
                .and_then(|config| voter_config::write_verifier(&config, &out));
            written_to(written, &out)
        }
        Command::Scenario(s) => {
            let config = match zkv_config::load(&root) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("devtool: {}", e.message());
                    return ExitCode::from(1);
                }
            };
            // Refusals that need no network: main networks anywhere, conveniences outside development.
            let profiles = scenario::resolve_profiles(
                config.get("ETH_PROFILE"),
                config.get("ARWEAVE_PROFILE"),
                &s,
            )
            .and_then(|p| {
                args::check_conveniences(
                    config.get("APP_ENV"),
                    Conveniences {
                        direct: s.direct,
                        zero_wait: s.jitter_secs == 0.0,
                        test_accounts: true,
                    },
                )
                .map(|()| p)
            });
            let (eth, arweave) = match profiles {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("devtool: {e}");
                    return ExitCode::from(EXIT_USAGE);
                }
            };
            match scenario::full(&config, &root, &s, eth, arweave).await {
                Ok((summary, dir)) => {
                    for c in &summary.checks {
                        println!(
                            "{} {} ({})",
                            if c.ok { "ok  " } else { "FAIL" },
                            c.name,
                            c.detail
                        );
                    }
                    println!("report: {}", dir.join("report.html").display());
                    // The experiment report under reports/ (--report).
                    if s.report {
                        match report::build(&dir, None, &root) {
                            Ok(folder) => println!("experiment report: {}", folder.display()),
                            Err(e) => {
                                eprintln!("devtool: report: {e}");
                                return ExitCode::from(1);
                            }
                        }
                    }
                    if summary.ok() {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(1)
                    }
                }
                Err(e) => {
                    eprintln!("devtool: {e}");
                    ExitCode::from(1)
                }
            }
        }
    }
}

/// The end of a command that writes a settings file: its path, or why it was not written.
fn written_to(written: Result<(), String>, out: &std::path::Path) -> ExitCode {
    match written {
        Ok(()) => {
            println!("{}", out.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("devtool: {e}");
            ExitCode::from(EXIT_USAGE)
        }
    }
}
