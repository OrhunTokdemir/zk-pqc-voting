// SPDX-License-Identifier: MIT OR Apache-2.0

//! Budget, gas price cap and the mainnet confirmation (docs/decisions.md, "Faz 7", "Bütçe").
//!
//! [`Policy::new`] decides from the configuration and the command line alone, before any network call:
//!
//! - `anvil`, `anvil-fork`: no limits unless flags give some; no question.
//! - `sepolia`: `SEPOLIA_BUDGET_ETH` and `SEPOLIA_MAX_GAS_GWEI`; the flags may only lower them; asks for
//!   "yes" on a terminal, or takes `--yes`.
//! - `mainnet`: off while `MAINNET_BUDGET_ETH` or `MAINNET_MAX_GAS_GWEI` is 0. Needs `--budget` and
//!   `--max-gas-price`, both within those caps, a terminal, and the word `mainnet` typed in (`--yes` does
//!   not count). Only the project owner runs it.
//!
//! An election written by the aggregator's loop on Sepolia has a limit of its own in the voting database, which
//! the owner raises step by step (docs/decisions.md, "Sepolia harcama sınırı"): [`Policy::sepolia_with_limit`].
//!
//! The writer then checks before **every** transaction: the node's current gas price is within the cap,
//! and what was spent so far plus the next estimate (with a 20 % margin) is within the budget.

use std::io::{BufRead, IsTerminal, Write};

use zkv_core::profile::EthProfile;

use crate::units;
use crate::{Error, Settings};

/// What the command line adds to the configuration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    /// `--budget <ETH>`, in wei.
    pub budget_wei: Option<u128>,
    /// `--max-gas-price <gwei>`, in wei.
    pub max_fee_wei: Option<u128>,
    /// `--yes`: Sepolia without the question (never mainnet).
    pub yes: bool,
}

/// Asks the operator a question. `None` means there is no terminal to ask on.
pub trait Confirm {
    fn ask(&mut self, prompt: &str) -> Option<String>;
}

/// Asks on the terminal (prompt on stderr, answer from stdin); `None` when stdin is not a terminal.
pub struct Terminal;

impl Confirm for Terminal {
    fn ask(&mut self, prompt: &str) -> Option<String> {
        if !std::io::stdin().is_terminal() {
            return None;
        }
        let mut err = std::io::stderr();
        let _ = write!(err, "{prompt}");
        let _ = err.flush();
        let mut line = String::new();
        std::io::stdin().lock().read_line(&mut line).ok()?;
        Some(line.trim().to_owned())
    }
}

/// No terminal (services, CI, pipes): every question goes unanswered.
pub struct NoTerminal;

impl Confirm for NoTerminal {
    fn ask(&mut self, _prompt: &str) -> Option<String> {
        None
    }
}

/// The question a profile needs before sending.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    None,
    /// Sepolia: "yes", or `--yes`.
    Yes,
    /// Mainnet: the word `mainnet`, on a terminal.
    Mainnet,
}

/// Margin on estimates: cost checks use estimate × 6 / 5.
pub const MARGIN_NUM: u128 = 6;
pub const MARGIN_DEN: u128 = 5;

/// The limits of one run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    pub profile: EthProfile,
    pub budget_wei: Option<u128>,
    pub max_fee_wei: Option<u128>,
    pub question: Question,
    yes: bool,
}

fn refused(msg: impl Into<String>) -> Error {
    Error::Refused(msg.into())
}

/// The configured limit, or the flag when it is lower.
fn lower(configured: u128, flag: Option<u128>) -> u128 {
    flag.map_or(configured, |f| f.min(configured))
}

impl Policy {
    /// Decides the limits; refuses what may not run at all. Makes no network call.
    pub fn new(settings: &Settings, profile: EthProfile, flags: Flags) -> Result<Self, Error> {
        if settings.ci && profile != EthProfile::Anvil {
            return Err(refused(format!(
                "CI: only anvil may be used, not {}",
                profile.as_str()
            )));
        }
        let (budget_wei, max_fee_wei, question) = match profile {
            EthProfile::Anvil | EthProfile::AnvilFork => {
                (flags.budget_wei, flags.max_fee_wei, Question::None)
            }
            EthProfile::Sepolia => {
                let budget = lower(settings.sepolia_budget_wei, flags.budget_wei);
                let fee = lower(settings.sepolia_max_fee_wei, flags.max_fee_wei);
                if budget == 0 || fee == 0 {
                    return Err(refused(
                        "sepolia: the budget and the gas price cap must be above 0",
                    ));
                }
                (Some(budget), Some(fee), Question::Yes)
            }
            EthProfile::Mainnet => {
                let (cap_budget, cap_fee) =
                    (settings.mainnet_budget_wei, settings.mainnet_max_fee_wei);
                if cap_budget == 0 || cap_fee == 0 {
                    return Err(refused(
                        "mainnet is off (MAINNET_BUDGET_ETH or MAINNET_MAX_GAS_GWEI is 0)",
                    ));
                }
                let (Some(budget), Some(fee)) = (flags.budget_wei, flags.max_fee_wei) else {
                    return Err(refused(
                        "mainnet needs --budget <ETH> and --max-gas-price <gwei>",
                    ));
                };
                if budget == 0 || fee == 0 {
                    return Err(refused(
                        "mainnet: --budget and --max-gas-price must be above 0",
                    ));
                }
                if budget > cap_budget {
                    return Err(refused("--budget is above MAINNET_BUDGET_ETH"));
                }
                if fee > cap_fee {
                    return Err(refused("--max-gas-price is above MAINNET_MAX_GAS_GWEI"));
                }
                (Some(budget), Some(fee), Question::Mainnet)
            }
        };
        Ok(Self {
            profile,
            budget_wei,
            max_fee_wei,
            question,
            yes: flags.yes,
        })
    }

    /// Sepolia with `remaining_wei` still to spend: what an election's limit in the database leaves. The owner
    /// approved that amount on the terminal or in the panel, so nothing is asked again, and it may be above
    /// `SEPOLIA_BUDGET_ETH` (each approval adds one such step). The gas price cap of the configuration holds.
    pub fn sepolia_with_limit(settings: &Settings, remaining_wei: u128) -> Result<Self, Error> {
        // The configuration's own checks first: CI, a budget or a price cap of 0.
        let base = Self::new(settings, EthProfile::Sepolia, Flags::default())?;
        Ok(Self {
            budget_wei: Some(remaining_wei),
            question: Question::None,
            ..base
        })
    }

    /// The policy for what comes after `spent_wei` was spent under it: the budget is what is left.
    pub fn after(&self, spent_wei: u128) -> Self {
        Self {
            budget_wei: self.budget_wei.map(|b| b.saturating_sub(spent_wei)),
            ..self.clone()
        }
    }

    /// The highest price per gas a transaction may offer: `wanted`, but not above the cap, and never so high that
    /// using its whole `gas_limit` would pass what the budget leaves after `spent_wei`. With [`Self::check_cost`]
    /// passed, that is still at least the current price; a rise beyond it leaves the transaction waiting instead
    /// of spending more than was allowed.
    pub fn max_fee(&self, wanted: u128, gas_limit: u64, spent_wei: u128) -> u128 {
        let mut fee = wanted;
        if let Some(cap) = self.max_fee_wei {
            fee = fee.min(cap);
        }
        if let Some(budget) = self.budget_wei {
            fee = fee.min(budget.saturating_sub(spent_wei) / u128::from(gas_limit.max(1)));
        }
        fee
    }

    /// No limits and no question (tests, measurements on a local Anvil).
    pub fn unlimited(profile: EthProfile) -> Self {
        Self {
            profile,
            budget_wei: None,
            max_fee_wei: None,
            question: Question::None,
            yes: false,
        }
    }

    /// The node's current gas price must not exceed the cap.
    pub fn check_price(&self, current_wei: u128) -> Result<(), Error> {
        match self.max_fee_wei {
            Some(cap) if current_wei > cap => Err(refused(format!(
                "gas price {} gwei is above the cap of {} gwei; nothing more was sent",
                units::format(current_wei, units::GWEI),
                units::format(cap, units::GWEI)
            ))),
            _ => Ok(()),
        }
    }

    /// `gas × price` with the margin. Refuses when `spent_wei` plus that exceeds the budget.
    pub fn check_cost(&self, gas: u64, price_wei: u128, spent_wei: u128) -> Result<u128, Error> {
        let cost = margin(u128::from(gas).saturating_mul(price_wei));
        match self.budget_wei {
            Some(budget) if spent_wei.saturating_add(cost) > budget => Err(Error::OverBudget {
                message: format!(
                    "estimated cost {} ETH (with 20% margin, {} ETH already spent) is above the budget of {} ETH; \
                     nothing more was sent",
                    units::format(cost, units::ETH),
                    units::format(spent_wei, units::ETH),
                    units::format(budget, units::ETH)
                ),
                needed_wei: cost,
            }),
            _ => Ok(cost),
        }
    }

    /// Asks the profile's question, with `summary` (what will be sent, what it costs) in front of it.
    pub fn confirm(&self, summary: &str, c: &mut dyn Confirm) -> Result<(), Error> {
        match self.question {
            Question::None => Ok(()),
            Question::Yes if self.yes => Ok(()),
            Question::Yes => match c.ask(&format!("{summary}\nSend to sepolia? Type \"yes\": ")) {
                None => Err(refused("sepolia: confirmation needs a terminal (or --yes)")),
                Some(a) if a == "yes" => Ok(()),
                Some(_) => Err(refused("not confirmed; nothing was sent")),
            },
            Question::Mainnet => match c.ask(&format!(
                "{summary}\nThis spends real ETH on mainnet. Type \"mainnet\" to send: "
            )) {
                None => Err(refused("mainnet: confirmation needs a terminal")),
                Some(a) if a == "mainnet" => Ok(()),
                Some(_) => Err(refused("not confirmed; nothing was sent")),
            },
        }
    }
}

/// `x × 6 / 5`, saturating.
pub fn margin(x: u128) -> u128 {
    x.saturating_mul(MARGIN_NUM) / MARGIN_DEN
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::tests::settings;

    struct Says(&'static str);
    impl Confirm for Says {
        fn ask(&mut self, _: &str) -> Option<String> {
            Some(self.0.to_owned())
        }
    }

    const GWEI: u128 = 1_000_000_000;
    const ETH: u128 = 1_000_000_000_000_000_000;
    fn flags(budget_eth_milli: Option<u128>, gwei: Option<u128>, yes: bool) -> Flags {
        Flags {
            budget_wei: budget_eth_milli.map(|m| m * ETH / 1000),
            max_fee_wei: gwei.map(|g| g * GWEI),
            yes,
        }
    }

    #[test]
    fn mainnet_is_off_by_default_and_needs_both_flags_within_the_caps() {
        let off = settings(&[], false).unwrap();
        let p = Policy::new(&off, EthProfile::Mainnet, flags(Some(100), Some(5), true));
        assert!(matches!(p, Err(Error::Refused(m)) if m.contains("off")));

        let on = settings(
            &[
                ("MAINNET_BUDGET_ETH", "0.5"),
                ("MAINNET_MAX_GAS_GWEI", "20"),
            ],
            false,
        )
        .unwrap();
        for (f, why) in [
            (flags(None, None, false), "--budget"),
            (flags(Some(100), None, false), "--budget"),
            (flags(None, Some(5), false), "--budget"),
            (flags(Some(600), Some(5), false), "MAINNET_BUDGET_ETH"),
            (flags(Some(100), Some(21), false), "MAINNET_MAX_GAS_GWEI"),
        ] {
            let p = Policy::new(&on, EthProfile::Mainnet, f);
            assert!(
                matches!(&p, Err(Error::Refused(m)) if m.contains(why)),
                "{f:?}: {p:?}"
            );
        }
        let p = Policy::new(&on, EthProfile::Mainnet, flags(Some(100), Some(5), true)).unwrap();
        assert_eq!(p.budget_wei, Some(ETH / 10));
        assert_eq!(p.question, Question::Mainnet);
    }

    #[test]
    fn mainnet_confirmation_needs_a_terminal_and_the_exact_word() {
        let on = settings(
            &[
                ("MAINNET_BUDGET_ETH", "0.5"),
                ("MAINNET_MAX_GAS_GWEI", "20"),
            ],
            false,
        )
        .unwrap();
        // --yes is ignored on mainnet.
        let p = Policy::new(&on, EthProfile::Mainnet, flags(Some(100), Some(5), true)).unwrap();
        assert!(p.confirm("x", &mut NoTerminal).is_err());
        assert!(p.confirm("x", &mut Says("yes")).is_err());
        assert!(p.confirm("x", &mut Says("Mainnet")).is_err());
        assert!(p.confirm("x", &mut Says("mainnet")).is_ok());
    }

    #[test]
    fn sepolia_flags_only_lower_the_limits() {
        let s = settings(&[], false).unwrap();
        let p = Policy::new(&s, EthProfile::Sepolia, flags(Some(10), Some(2), false)).unwrap();
        assert_eq!(
            (p.budget_wei, p.max_fee_wei),
            (Some(ETH / 100), Some(2 * GWEI))
        );
        let p = Policy::new(&s, EthProfile::Sepolia, flags(Some(5000), Some(500), false)).unwrap();
        assert_eq!(
            (p.budget_wei, p.max_fee_wei),
            (Some(ETH / 10), Some(10 * GWEI))
        );
        assert!(p.confirm("x", &mut NoTerminal).is_err());
        assert!(p.confirm("x", &mut Says("no")).is_err());
        assert!(p.confirm("x", &mut Says("yes")).is_ok());
        let p = Policy::new(&s, EthProfile::Sepolia, flags(None, None, true)).unwrap();
        assert!(p.confirm("x", &mut NoTerminal).is_ok());
    }

    #[test]
    fn price_and_budget_checks() {
        let s = settings(&[], false).unwrap();
        let p = Policy::new(&s, EthProfile::Sepolia, flags(Some(10), Some(2), true)).unwrap();
        assert!(p.check_price(2 * GWEI).is_ok());
        assert!(p.check_price(2 * GWEI + 1).is_err());
        // 5 M gas at 1 gwei = 0.005 ETH, +20 % = 0.006 ETH: fits 0.01 ETH, not after 0.005 ETH spent.
        assert_eq!(p.check_cost(5_000_000, GWEI, 0).unwrap(), 6 * ETH / 1000);
        assert!(matches!(
            p.check_cost(5_000_000, GWEI, 5 * ETH / 1000),
            Err(Error::OverBudget { needed_wei, .. }) if needed_wei == 6 * ETH / 1000
        ));
        assert!(
            Policy::unlimited(EthProfile::Anvil)
                .check_cost(u64::MAX, u128::MAX, u128::MAX)
                .is_ok()
        );
    }

    #[test]
    fn an_approved_limit_replaces_the_budget_but_not_the_price_cap() {
        let s = settings(&[], false).unwrap(); // 0.1 ETH, 10 gwei
        // Two approved steps, 0.05 ETH of them spent: 0.15 ETH is left, more than one step.
        let p = Policy::sepolia_with_limit(&s, 150 * ETH / 1000).unwrap();
        assert_eq!(p.budget_wei, Some(150 * ETH / 1000));
        assert_eq!(p.max_fee_wei, Some(10 * GWEI));
        assert!(p.confirm("x", &mut NoTerminal).is_ok()); // approved before
        // A transaction offers at most the cap, and at most what the budget can pay for its whole gas limit.
        assert_eq!(p.max_fee(3 * GWEI, 1_000_000, 0), 3 * GWEI);
        assert_eq!(p.max_fee(50 * GWEI, 1_000_000, 0), 10 * GWEI);
        assert_eq!(
            p.max_fee(3 * GWEI, 100_000_000, 50 * ETH / 1000),
            ETH / 1_000_000_000
        );
        // A cost that just passes the check still leaves the current price to offer.
        let (gas, price) = (38_517_471, 3_245_679_013);
        let exact = Policy {
            budget_wei: Some(margin(u128::from(gas) * price)),
            max_fee_wei: None,
            ..p.clone()
        };
        assert!(exact.check_cost(gas, price, 0).is_ok());
        let limit = u64::try_from(margin(u128::from(gas))).unwrap();
        assert!(exact.max_fee(2 * price, limit, 0) >= price);
        // Two writes under one policy share its budget.
        assert_eq!(p.after(ETH / 10).budget_wei, Some(50 * ETH / 1000));
        assert_eq!(p.after(ETH).budget_wei, Some(0));
        // Nothing approved: every cost above 0 is over the limit.
        let none = Policy::sepolia_with_limit(&s, 0).unwrap();
        assert!(none.check_cost(1, 1, 0).is_err());
        // Never under CI, and not while Sepolia is switched off in the configuration.
        let ci = settings(&[], true).unwrap();
        assert!(Policy::sepolia_with_limit(&ci, ETH).is_err());
        let off = settings(&[("SEPOLIA_BUDGET_ETH", "0")], false).unwrap();
        assert!(Policy::sepolia_with_limit(&off, ETH).is_err());
    }

    #[test]
    fn ci_refuses_every_network_but_anvil() {
        let s = settings(&[], true).unwrap();
        assert!(Policy::new(&s, EthProfile::Anvil, Flags::default()).is_ok());
        assert!(Policy::new(&s, EthProfile::Sepolia, flags(None, None, true)).is_err());
    }
}
