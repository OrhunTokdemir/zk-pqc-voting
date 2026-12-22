// SPDX-License-Identifier: MIT OR Apache-2.0

//! The owner's approval of Sepolia spending on the terminal (docs/decisions.md, "Sepolia harcama sınırı"): the
//! options of `aggregator run` and the question of `aggregator allow-more`. The panel asks the same question
//! through the admin API (`POST /v1/admin/elections/{id}/allow-spending`); both raise the limit with
//! [`zkv_db::spending::allow_more`], by one step of `SEPOLIA_BUDGET_ETH`.

use std::io::Write;

use sqlx::PgPool;
use zkv_chain::guard::Confirm;
use zkv_chain::{NullifierMode, Settings, units};
use zkv_config::Config;
use zkv_db::{Database, spending};

/// `aggregator run`'s options.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunFlags {
    /// The owner approved this run's Sepolia writes on the terminal.
    pub allow_sepolia: bool,
    /// Instead of `NULLIFIER_MODE`.
    pub nullifiers: Option<NullifierMode>,
}

/// Parses the arguments after `run`. Unknown ones are errors: a typo must not change what is spent.
pub fn parse_run(args: &[String]) -> Result<RunFlags, String> {
    let mut flags = RunFlags::default();
    let mut it = args.iter().map(String::as_str);
    while let Some(a) = it.next() {
        match a {
            "--allow-sepolia" => flags.allow_sepolia = true,
            "--nullifiers" => {
                flags.nullifiers = Some(
                    it.next()
                        .and_then(NullifierMode::parse)
                        .ok_or("--nullifiers: slots or batch")?,
                );
            }
            _ => return Err(format!("run: unknown argument {a}")),
        }
    }
    Ok(flags)
}

fn eth(wei: u128) -> String {
    format!("{} SepoliaETH", units::format(wei, units::ETH))
}

/// Shows every election that waits at its limit and asks whether to allow one more step. `false` when the
/// owner did not say so, there is no terminal, or nothing waits.
pub async fn allow_more(
    config: &Config,
    confirm: &mut dyn Confirm,
    out: &mut dyn Write,
) -> Result<bool, String> {
    let step = Settings::from_config(config)
        .map_err(|e| e.to_string())?
        .sepolia_budget_wei;
    let pool = zkv_db::connect(config, Database::Voting, 2)
        .await
        .map_err(|e| e.to_string())?;
    ask(&pool, step, confirm, out).await
}

/// [`allow_more`] on `pool` with steps of `step_wei`.
pub async fn ask(
    pool: &PgPool,
    step_wei: u128,
    confirm: &mut dyn Confirm,
    out: &mut dyn Write,
) -> Result<bool, String> {
    let io = |e: std::io::Error| e.to_string();
    let db = |e: zkv_db::Error| e.to_string();
    let mut allowed = false;
    for id in spending::waiting_at_limit(pool).await.map_err(db)? {
        let Some(limit) = spending::limit(pool, &id).await.map_err(db)? else {
            continue;
        };
        let name: String = id.iter().map(|b| format!("{b:02x}")).collect();
        writeln!(
            out,
            "aggregator: election {name} waits at its Sepolia spending limit.\n  \
             allowed {}, spent {}, the remaining writes need about {} (20% margin included)",
            eth(limit.limit_wei),
            eth(limit.spent_wei),
            eth(limit.needed_wei.unwrap_or(0)),
        )
        .map_err(io)?;
        let answer = confirm.ask(&format!(
            "Allow {} more (test network, no real money)? Type 'evet' to go on: ",
            eth(step_wei)
        ));
        if answer.as_deref() != Some("evet") {
            writeln!(out, "aggregator: not allowed; the write stays stopped").map_err(io)?;
            continue;
        }
        let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
        let raised = spending::allow_more(&mut tx, &id, limit.limit_wei, step_wei)
            .await
            .map_err(db)?;
        tx.commit().await.map_err(|e| e.to_string())?;
        match raised {
            Some(new) => {
                writeln!(out, "aggregator: the limit is now {}", eth(new)).map_err(io)?;
                allowed = true;
            }
            // Someone allowed it in the panel in the meantime: the write goes on all the same.
            None => allowed = true,
        }
    }
    Ok(allowed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &str) -> Result<RunFlags, String> {
        parse_run(&s.split_whitespace().map(str::to_owned).collect::<Vec<_>>())
    }

    #[test]
    fn nothing_is_allowed_unless_asked_for() {
        assert_eq!(run("").unwrap(), RunFlags::default());
        assert!(!RunFlags::default().allow_sepolia);
        let f = run("--nullifiers slots --allow-sepolia").unwrap();
        assert!(f.allow_sepolia);
        assert_eq!(f.nullifiers, Some(NullifierMode::Slots));
        for bad in [
            "--allow-sepoli",
            "--nullifiers",
            "--nullifiers both",
            "sepolia",
        ] {
            assert!(run(bad).is_err(), "{bad}");
        }
    }
}
