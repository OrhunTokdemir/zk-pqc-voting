// SPDX-License-Identifier: MIT OR Apache-2.0

//! The command line, and the rules about networks and development conveniences that apply before
//! anything runs.
//!
//! - **No Ethereum main network.** devtool has no `mainnet` profile: asking for it is a usage error (exit code
//!   2), whatever the configuration says. It is `anvil`, or `sepolia` in the project owner's own runs
//!   (scripts/e2e --sepolia: the estimate, the question and the spending limit are there and in the aggregator;
//!   devtool itself sends no transaction).
//! - **Arweave mainnet only when it is named, and only as the one election that was measured for it**
//!   ([`check_permanent`]): what goes there is permanent. A configuration that says `arweave-mainnet` is not
//!   enough. scripts/e2e --arweave-mainnet asks the owner first; the writer keeps inside the free tier.
//! - **Single-machine conveniences only in development** (`APP_ENV=dev`): sending straight to the
//!   services instead of through the relay (`--direct`), no random wait between a device's requests, and
//!   opening `TEST-` accounts in the e-Devlet mock. Outside development devtool behaves like the voter
//!   application and refuses them. Tests and measurements use fake voters; the system is for real voters.

use std::path::PathBuf;

use zkv_chain::NullifierMode;
use zkv_core::profile::{ArweaveProfile, EthProfile};

pub const USAGE: &str = "usage:
  devtool scenario full --voters N [options]
      --direct                 send to the services directly instead of through the relay (dev only)
      --concurrency K          proofs at once (default: from the cores and free memory)
      --eth anvil|sepolia      Ethereum profile (devtool has no mainnet profile; sepolia: the owner's own runs
                               only, started by scripts/e2e --sepolia)
      --arweave arlocal|turbo-dev|arweave-mainnet
                               Arweave profile of the election (the last two: the owner's own runs only;
                               arweave-mainnet is PERMANENT: with --eth sepolia, babybear4, at most 64 voters
                               including the guest, not with --panel)
      --distribution W,W,..    vote shares per choice, candidates then the blank vote (default even)
      --candidates C           number of candidates, 1-8 (default 2; a blank vote is always offered)
      --profile babybear4|babybear8
                               the election's proof profile (default babybear4; with --panel, the profile
                               the panel's election must have)
      --group-size G           the manifest's ballots per group proof, 2-32 (default 32; babybear4 only)
      --invalid P              share of voters who send a ballot whose proof is for another vote
      --double P               share of voters who send a second ballot after the first counted
      --race P                 share of voters who send two different ballots at the same time
      --wrong-root P           share of voters who prove against a voting root that is not the election's
      --unsigned P             share of voters who send a commitment without e-Devlet's signature
      --jitter S               random wait of up to S seconds before a device's requests (default 0)
      --panel                  a person publishes the election, signs the voting root and signs the result
                               in the panel; devtool only brings the fake voters (the election's shape
                               comes from the panel: not with --candidates, --distribution, --group-size
                               or --register)
      --register S             with --guest: publish at once and keep the registration open for S seconds
                               (30 to 3600); the guest may take part or not
      --out DIR                run folder (default data/devtool/runs/<election id>)
      --report                 also write the experiment report under reports/ (as devtool report does)
      --voting-only            stop when every ballot is decided: no count, no publication, no end checks on
                               them (measuring the decisions; anvil and arlocal only; not with --panel,
                               --guest or --report)
  devtool estimate [--voters N,N,..] [--profile babybear4,babybear8] [--nullifiers batch,slots] [--json FILE]
                               what writing such elections to Sepolia takes (gas, SepoliaETH, USD) by part, and
                               on mainnet: every write on a local copy of Sepolia (anvil-fork), nothing sent
                               (default: 64 voters, babybear4, batch)
  devtool report <run folder> [--out DIR]
                               the experiment report of a run: summary.md, CSV files, SVG charts and
                               report.html from summary.json, timings.csv, run.json, spending.json (and
                               verifier.txt); default folder reports/<day>-<eth>-<arweave>-<N>oy-<bb4|bb8>/
  devtool report-paper [--out FILE] <report folder>...
                               Markdown tables over the reports, one column per folder (default: printed)
  devtool voter-config --out FILE [--max-delay MS] [--verifier URL]
                               the public keys and addresses built into a development build of the voter
                               application; MS shortens its random wait (dev only); URL is the verifier
                               page its links lead to
  devtool verifier-config --out FILE
                               the administration's public key, ArLocal and Anvil, for a development build
                               of the verifier page
Shares are a fraction (0.02) or a percentage (2%).";

/// Exit code of a usage error, a refused profile or a refused convenience.
pub const EXIT_USAGE: u8 = 2;

/// A parsed command.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Scenario(Scenario),
    Estimate(Estimate),
    Report {
        dir: PathBuf,
        out: Option<PathBuf>,
    },
    ReportPaper {
        dirs: Vec<PathBuf>,
        out: Option<PathBuf>,
    },
    VoterConfig(VoterConfig),
    VerifierConfig {
        out: PathBuf,
    },
}

/// `estimate`: every combination of the three lists is one case.
#[derive(Clone, Debug, PartialEq)]
pub struct Estimate {
    pub voters: Vec<usize>,
    pub profiles: Vec<Profile>,
    pub nullifiers: Vec<NullifierMode>,
    /// The figures as JSON, besides the text on standard output.
    pub json: Option<PathBuf>,
}

/// Ballots per group proof unless `--group-size` says otherwise.
const DEFAULT_GROUP_SIZE: u16 = 32;

/// `voter-config`.
#[derive(Clone, Debug, PartialEq)]
pub struct VoterConfig {
    pub out: PathBuf,
    /// Longest random wait of the application, ms; `None` = the application's own 10 s.
    pub max_delay_ms: Option<u32>,
    /// The verifier page's address, for the voter's link.
    pub verifier: Option<String>,
}

/// `scenario full`.
#[derive(Clone, Debug, PartialEq)]
pub struct Scenario {
    /// Fake voters, 1 to [`MAX_VOTERS`].
    pub voters: usize,
    /// Send to the services directly instead of through the relay (development only).
    pub direct: bool,
    /// Proofs at once; `None` = from the cores and free memory (limits.rs).
    pub concurrency: Option<usize>,
    /// `anvil`, or `sepolia` (the parser refuses every other profile).
    pub eth: EthProfile,
    /// `None` = the writer's configured profile (arlocal or turbo-dev; arweave-mainnet has to be named).
    pub arweave: Option<ArweaveProfile>,
    /// Vote shares per choice (candidates, then the blank vote), normalized to sum to 1; `None` = even.
    pub distribution: Option<Vec<f64>>,
    /// Candidates, 1 to 8; the blank vote comes on top.
    pub candidates: usize,
    /// The election's proof profile (docs/decisions.md, "Faz 11b").
    pub profile: Profile,
    /// The manifest's ballots per group proof: a power of two, 2 to 32 (BabyBear⁴ only).
    pub group_size: u16,
    pub injections: Injections,
    /// Random wait of up to this many seconds before each device request (0 = none, development only).
    pub jitter_secs: f64,
    /// One more voter, who uses the voter application in a browser: devtool opens the account
    /// (`guest.json`), waits for the registration and makes both windows this many seconds longer. With
    /// [`Self::panel`] or [`Self::register_secs`] nothing waits: the guest may take part or not.
    pub guest_secs: Option<u64>,
    /// Publishes the election at once and leaves the registration open for this many seconds (scripts/demo).
    pub register_secs: Option<u64>,
    /// The administration's part is done by a person in the panel (apps/admin-web): devtool waits for the
    /// election and for each signature instead of signing itself.
    pub panel: bool,
    /// Run folder; `None` = `data/devtool/runs/<election hex>`.
    pub out: Option<PathBuf>,
    /// Also write the experiment report under `reports/` (report.rs, `build`).
    pub report: bool,
    /// Stop when every ballot is decided. The rest of a large run (uploads, aggregation, publication) takes
    /// hours and says nothing about the decisions.
    pub voting_only: bool,
}

/// `--profile`: the proof profile of the run's election.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Profile {
    /// BabyBear⁴ ballot proofs, aggregated in groups.
    #[default]
    BabyBear4,
    /// BabyBear⁸ ballot proofs, each verified on its own at the count.
    BabyBear8,
}

impl Profile {
    /// As `--profile` names it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BabyBear4 => "babybear4",
            Self::BabyBear8 => "babybear8",
        }
    }

    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "babybear4" => Ok(Self::BabyBear4),
            "babybear8" => Ok(Self::BabyBear8),
            _ => Err("--profile: babybear4 or babybear8".into()),
        }
    }
}

/// Shares of fake voters who misbehave, each in one way (docs/TESTS.md, devtool).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Injections {
    /// A ballot whose proof is for another vote than the one sent (refused: `invalid_proof`).
    pub invalid: f64,
    /// A second ballot with the same N_e after the first counted (refused: conflict).
    pub double: f64,
    /// Two different ballots with the same N_e at the same time: the first to arrive counts, the other
    /// is refused (`duplicate`, or conflict).
    pub race: f64,
    /// A ballot proved against a root that is not the election's voting root (refused).
    pub wrong_root: f64,
    /// A commitment with a permit e-Devlet did not sign (refused at once, before any proof check).
    pub unsigned: f64,
}

impl Injections {
    /// All shares together (at most [`MAX_INJECTED`]: every injected voter but an unsigned one still
    /// ends with one counted ballot, and at least a quarter of the voters stay plain honest voters).
    pub fn total(&self) -> f64 {
        self.invalid + self.double + self.race + self.wrong_root + self.unsigned
    }
}

/// Largest share of voters that carry an injection.
pub const MAX_INJECTED: f64 = 0.75;

/// Most fake voters in one run: the deepest supported tree (2^10).
pub const MAX_VOTERS: usize = 1024;

/// Parses the arguments after the program name. Errors are usage errors (exit code 2).
pub fn parse(args: &[String]) -> Result<Command, String> {
    let mut it = args.iter().map(String::as_str);
    match (it.next(), it.next()) {
        (Some("scenario"), Some("full")) => parse_scenario(it.collect()).map(Command::Scenario),
        (Some("estimate"), first) => {
            parse_estimate(first.into_iter().chain(it).collect()).map(Command::Estimate)
        }
        (Some("report"), Some(dir)) if !dir.starts_with("--") => {
            match (it.next(), it.next(), it.next()) {
                (None, _, _) => Ok(Command::Report {
                    dir: PathBuf::from(dir),
                    out: None,
                }),
                (Some("--out"), Some(out), None) => Ok(Command::Report {
                    dir: PathBuf::from(dir),
                    out: Some(PathBuf::from(out)),
                }),
                _ => Err("report: <run folder> [--out DIR]".into()),
            }
        }
        (Some("report-paper"), first) => {
            let mut rest: Vec<&str> = first.into_iter().chain(it).collect();
            let out = match rest.iter().position(|a| *a == "--out") {
                Some(n) if n + 1 < rest.len() => {
                    let out = PathBuf::from(rest[n + 1]);
                    rest.drain(n..=n + 1);
                    Some(out)
                }
                Some(_) => return Err("report-paper: --out FILE".into()),
                None => None,
            };
            if rest.is_empty() || rest.iter().any(|a| a.starts_with("--")) {
                return Err("report-paper: [--out FILE] <report folder>...".into());
            }
            Ok(Command::ReportPaper {
                dirs: rest.into_iter().map(PathBuf::from).collect(),
                out,
            })
        }
        (Some("voter-config"), first) => {
            parse_voter_config(first.into_iter().chain(it).collect()).map(Command::VoterConfig)
        }
        (Some("verifier-config"), Some("--out")) => match (it.next(), it.next()) {
            (Some(out), None) => Ok(Command::VerifierConfig {
                out: PathBuf::from(out),
            }),
            _ => Err("verifier-config: --out FILE only".into()),
        },
        _ => Err("unknown command".into()),
    }
}

/// Parses `estimate`'s options. An empty entry or one named twice is an error, like every other typo.
fn parse_estimate(args: Vec<&str>) -> Result<Estimate, String> {
    fn list<T: PartialEq>(
        flag: &str,
        value: &str,
        one: impl Fn(&str) -> Result<T, String>,
    ) -> Result<Vec<T>, String> {
        let mut out = Vec::new();
        for part in value.split(',') {
            let item = one(part)?;
            if out.contains(&item) {
                return Err(format!("{flag}: {part} twice"));
            }
            out.push(item);
        }
        Ok(out)
    }
    let mut e = Estimate {
        voters: vec![64],
        profiles: vec![Profile::BabyBear4],
        nullifiers: vec![NullifierMode::Batch],
        json: None,
    };
    let mut it = args.into_iter();
    while let Some(flag) = it.next() {
        let value = it.next().ok_or_else(|| format!("{flag}: missing value"))?;
        match flag {
            "--voters" => e.voters = list(flag, value, |v| number(flag, v, 1, MAX_VOTERS))?,
            "--profile" => e.profiles = list(flag, value, Profile::parse)?,
            "--nullifiers" => {
                e.nullifiers = list(flag, value, |v| {
                    NullifierMode::parse(v).ok_or_else(|| "--nullifiers: batch or slots".to_owned())
                })?;
            }
            "--json" => e.json = Some(PathBuf::from(value)),
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    Ok(e)
}

/// Parses `voter-config`'s options.
fn parse_voter_config(args: Vec<&str>) -> Result<VoterConfig, String> {
    let (mut out, mut max_delay_ms, mut verifier) = (None, None, None);
    let mut it = args.into_iter();
    while let Some(flag) = it.next() {
        let value = it.next().ok_or_else(|| format!("{flag}: missing value"))?;
        match flag {
            "--out" => out = Some(PathBuf::from(value)),
            "--max-delay" => max_delay_ms = Some(number(flag, value, 0, 10_000)? as u32),
            "--verifier" => verifier = Some(value.to_owned()),
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    Ok(VoterConfig {
        out: out.ok_or("--out is required")?,
        max_delay_ms,
        verifier,
    })
}

/// Parses `scenario full`'s options. Every option takes a value except `--direct`, `--panel`, `--report` and
/// `--voting-only`; an unknown option, a missing value or a value out of range is an error (a typo must never silently change a run).
fn parse_scenario(args: Vec<&str>) -> Result<Scenario, String> {
    // The defaults: two candidates, groups of 32, no injection, no wait, devtool's own folder.
    let mut s = Scenario {
        voters: 0,
        direct: false,
        concurrency: None,
        eth: EthProfile::Anvil,
        arweave: None,
        distribution: None,
        candidates: 2,
        profile: Profile::BabyBear4,
        group_size: DEFAULT_GROUP_SIZE,
        injections: Injections::default(),
        jitter_secs: 0.0,
        guest_secs: None,
        register_secs: None,
        panel: false,
        out: None,
        report: false,
        voting_only: false,
    };
    // An option that says what the election is like; with `--panel` the person decides that.
    let mut shaped = None;
    let mut group_size_given = false;
    let mut it = args.into_iter();
    while let Some(flag) = it.next() {
        match flag {
            "--direct" => {
                s.direct = true;
                continue;
            }
            "--panel" => {
                s.panel = true;
                continue;
            }
            "--report" => {
                s.report = true;
                continue;
            }
            "--voting-only" => {
                s.voting_only = true;
                continue;
            }
            "--candidates" | "--distribution" | "--group-size" | "--register" => {
                shaped = Some(flag);
            }
            _ => {}
        }
        let value = it.next().ok_or_else(|| format!("{flag}: missing value"))?;
        match flag {
            "--voters" => s.voters = number(flag, value, 1, MAX_VOTERS)?,
            "--concurrency" => s.concurrency = Some(number(flag, value, 1, 256)?),
            "--eth" => s.eth = eth_profile(value)?,
            "--arweave" => s.arweave = Some(arweave_profile(value)?),
            "--distribution" => s.distribution = Some(distribution(value)?),
            "--candidates" => s.candidates = number(flag, value, 1, 8)?,
            "--profile" => s.profile = Profile::parse(value)?,
            "--group-size" => {
                group_size_given = true;
                let g = number(flag, value, 2, 32)?;
                if !g.is_power_of_two() {
                    return Err("--group-size: a power of two from 2 to 32".into());
                }
                s.group_size = g as u16;
            }
            "--invalid" => s.injections.invalid = share(flag, value)?,
            "--double" => s.injections.double = share(flag, value)?,
            "--race" => s.injections.race = share(flag, value)?,
            "--wrong-root" => s.injections.wrong_root = share(flag, value)?,
            "--unsigned" => s.injections.unsigned = share(flag, value)?,
            "--jitter" => {
                s.jitter_secs = value
                    .parse::<f64>()
                    .ok()
                    .filter(|j| j.is_finite() && (0.0..=60.0).contains(j))
                    .ok_or("--jitter: seconds from 0 to 60")?;
            }
            "--guest" => s.guest_secs = Some(number(flag, value, 10, 3600)? as u64),
            "--register" => s.register_secs = Some(number(flag, value, 30, 3600)? as u64),
            "--out" => s.out = Some(PathBuf::from(value)),
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    if s.voters == 0 {
        return Err("--voters is required".into());
    }
    if group_size_given && s.profile == Profile::BabyBear8 {
        return Err("--group-size: a BabyBear⁸ election aggregates nothing".into());
    }
    if let (true, Some(flag)) = (s.panel, shaped) {
        return Err(format!("{flag} does not go with --panel"));
    }
    if s.register_secs.is_some() && s.guest_secs.is_none() {
        return Err("--register is the time a guest has: it needs --guest".into());
    }
    if s.guest_secs.is_some() && s.voters == MAX_VOTERS {
        return Err("--guest: the deepest tree has no room for one more voter".into());
    }
    if s.voting_only && (s.panel || s.guest_secs.is_some() || s.report) {
        return Err(
            "--voting-only has no result to sign, to show or to report: not with --panel, --guest or --report"
                .into(),
        );
    }
    if s.arweave == Some(ArweaveProfile::ArweaveMainnet) {
        check_permanent(&s)?;
    }
    if s.injections.total() > MAX_INJECTED {
        return Err("the injected shares add up to more than three quarters of the voters".into());
    }
    if let Some(d) = &s.distribution
        && d.len() != s.candidates + 1
    {
        return Err(format!(
            "--distribution: {} shares expected (the candidates and the blank vote)",
            s.candidates + 1
        ));
    }
    Ok(s)
}

/// A whole number from `min` to `max`.
fn number(flag: &str, value: &str, min: usize, max: usize) -> Result<usize, String> {
    value
        .parse()
        .ok()
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| format!("{flag}: a whole number from {min} to {max}"))
}

/// `0.02` or `2%`, from 0 to 1.
fn share(flag: &str, value: &str) -> Result<f64, String> {
    let parsed = match value.strip_suffix('%') {
        Some(p) => p.parse::<f64>().map(|p| p / 100.0),
        None => value.parse::<f64>(),
    };
    parsed
        .ok()
        .filter(|p| p.is_finite() && (0.0..=1.0).contains(p))
        .ok_or_else(|| format!("{flag}: a share from 0 to 1 (or 0% to 100%)"))
}

/// `--distribution 3,2,1`: non-negative weights, not all zero, scaled to sum to 1 (so `60,40` and
/// `0.6,0.4` mean the same).
fn distribution(value: &str) -> Result<Vec<f64>, String> {
    let weights: Vec<f64> = value
        .split(',')
        .map(|w| w.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .map_err(|_| "--distribution: comma-separated numbers")?;
    let sum: f64 = weights.iter().sum();
    if weights.iter().any(|w| !w.is_finite() || *w < 0.0) || sum <= 0.0 {
        return Err("--distribution: shares must be 0 or more and not all 0".into());
    }
    Ok(weights.into_iter().map(|w| w / sum).collect())
}

/// The Ethereum profiles devtool accepts: anvil and sepolia (no mainnet profile at all).
pub fn eth_profile(value: &str) -> Result<EthProfile, String> {
    match value.parse::<EthProfile>().ok() {
        Some(p @ (EthProfile::Anvil | EthProfile::Sepolia)) => Ok(p),
        Some(EthProfile::Mainnet) => Err("devtool has no mainnet profile".into()),
        Some(EthProfile::AnvilFork) => Err("anvil-fork is a preview only; use anvil".into()),
        None => Err(format!("unknown Ethereum profile {value:?}")),
    }
}

pub fn arweave_profile(value: &str) -> Result<ArweaveProfile, String> {
    value
        .parse::<ArweaveProfile>()
        .map_err(|_| format!("unknown Arweave profile {value:?}"))
}

/// The most voters of an election on Arweave mainnet, the guest included: what Turbo's free tier (10 MiB per wallet, for
/// good) has room for. The writer has the same number (services/arweave-writer/src/funding.mjs).
pub const PERMANENT_MAX_VOTERS: usize = 64;

/// The only election devtool puts on Arweave mainnet (docs/decisions.md, "Arweave ana ağı koşusu"): BabyBear⁴
/// with at most [`PERMANENT_MAX_VOTERS`] voters, whose size was measured, with its result on Sepolia. Nothing in
/// it is written by a person: not with `--panel`, where the election's name, the candidates and their pictures
/// would stay public for good. The guest may vote (the owner's decision of 2026-12-24): a ballot is one of the
/// given choices, and its N_e belongs to a made-up account.
pub fn check_permanent(s: &Scenario) -> Result<(), String> {
    let problem = if s.eth != EthProfile::Sepolia {
        "it goes with --eth sepolia"
    } else if s.profile != Profile::BabyBear4 {
        "babybear4 only"
    } else if s.voters + usize::from(s.guest_secs.is_some()) > PERMANENT_MAX_VOTERS {
        "at most 64 voters, the guest included"
    } else if s.group_size != DEFAULT_GROUP_SIZE {
        // Smaller groups mean more layer proofs, so more bytes than were measured.
        "the default --group-size only"
    } else if s.panel {
        "not with --panel: what a person writes there would stay public"
    } else {
        return Ok(());
    };
    Err(format!("--arweave arweave-mainnet is permanent: {problem}"))
}

/// The single-machine conveniences a scenario uses. Each one is something real voters' traffic never
/// looks like, so production profiles refuse them (`check_conveniences`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Conveniences {
    /// Requests that skip the relay.
    pub direct: bool,
    /// Many devices sending at the same instant, with no random wait.
    pub zero_wait: bool,
    /// TEST- accounts opened straight in the e-Devlet mock's database.
    pub test_accounts: bool,
}

/// Refuses every convenience outside development (`APP_ENV=dev`), naming them.
pub fn check_conveniences(app_env: Option<&str>, c: Conveniences) -> Result<(), String> {
    if app_env == Some("dev") {
        return Ok(());
    }
    let used: Vec<&str> = [
        (c.direct, "--direct"),
        (c.zero_wait, "no random wait (--jitter 0)"),
        (c.test_accounts, "TEST- accounts in the e-Devlet mock"),
    ]
    .into_iter()
    .filter_map(|(on, name)| on.then_some(name))
    .collect();
    if used.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "only in development (APP_ENV=dev): {}",
            used.join(", ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    fn scenario(s: &str) -> Result<Scenario, String> {
        match parse(&args(&format!("scenario full {s}")))? {
            Command::Scenario(s) => Ok(s),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn arweave_mainnet_takes_only_the_measured_election() {
        let ok = "--voters 64 --eth sepolia --arweave arweave-mainnet";
        let s = scenario(ok).unwrap();
        assert_eq!(s.arweave, Some(ArweaveProfile::ArweaveMainnet));
        for (options, why) in [
            (
                "--voters 64 --arweave arweave-mainnet",
                "goes with --eth sepolia",
            ),
            (
                "--voters 65 --eth sepolia --arweave arweave-mainnet",
                "at most 64",
            ),
            (&format!("{ok} --profile babybear8"), "babybear4 only"),
            (&format!("{ok} --group-size 2"), "--group-size"),
            (&format!("{ok} --panel"), "not with --panel"),
            (&format!("{ok} --guest 60"), "the guest included"),
        ] {
            let e = scenario(options).unwrap_err();
            assert!(e.contains("permanent") && e.contains(why), "{options}: {e}");
        }
        // The demo's run: the person votes as the guest, the 64th voter.
        let demo = scenario(
            "--voters 63 --guest 60 --register 180 --candidates 3 --eth sepolia --arweave arweave-mainnet",
        );
        assert_eq!(demo.unwrap().guest_secs, Some(60));
    }

    #[test]
    fn there_is_no_main_network_profile() {
        assert!(
            scenario("--voters 8 --eth mainnet")
                .unwrap_err()
                .contains("no mainnet")
        );
        assert_eq!(
            scenario("--voters 8 --eth sepolia").unwrap().eth,
            EthProfile::Sepolia
        );
        // Never by default.
        assert_eq!(scenario("--voters 8").unwrap().eth, EthProfile::Anvil);
        assert!(scenario("--voters 8 --eth anvil-fork").is_err());
        assert!(scenario("--voters 8 --eth main").is_err());
        let s = scenario("--voters 8 --eth anvil --arweave turbo-dev").unwrap();
        assert_eq!(
            (s.eth, s.arweave),
            (EthProfile::Anvil, Some(ArweaveProfile::TurboDev))
        );
    }

    #[test]
    fn options_are_read_exactly() {
        let s = scenario(
            "--voters 64 --direct --concurrency 4 --distribution 3,1,0 --invalid 2% --double 0.01 \
             --race 3% --wrong-root 1% --unsigned 1% --group-size 4 --jitter 1.5 --guest 60 --out x",
        )
        .unwrap();
        assert_eq!((s.voters, s.direct, s.concurrency), (64, true, Some(4)));
        assert_eq!(s.distribution, Some(vec![0.75, 0.25, 0.0]));
        assert!((s.injections.invalid - 0.02).abs() < 1e-12);
        assert!((s.injections.double - 0.01).abs() < 1e-12);
        assert!((s.injections.race - 0.03).abs() < 1e-12);
        assert_eq!((s.group_size, s.jitter_secs), (4, 1.5));
        assert_eq!(s.guest_secs, Some(60));
        assert_eq!(scenario("--voters 8").unwrap().guest_secs, None);
        assert!(!s.panel);
        let demo = scenario("--voters 8 --guest 60 --register 180").unwrap();
        assert_eq!(demo.register_secs, Some(180));
        let by_hand = scenario("--voters 8 --guest 60 --panel").unwrap();
        assert!(by_hand.panel && by_hand.guest_secs.is_some());
        assert!(scenario("--voters 8 --panel --double 1%").unwrap().panel);
        assert_eq!(s.out, Some(PathBuf::from("x")));
        assert_eq!(s.profile, Profile::BabyBear4);
        let wide = scenario("--voters 8 --profile babybear8 --panel").unwrap();
        assert_eq!((wide.profile, wide.panel), (Profile::BabyBear8, true));
        assert_eq!(
            parse(&args("report data/x")).unwrap(),
            Command::Report {
                dir: PathBuf::from("data/x"),
                out: None
            }
        );
        assert_eq!(
            parse(&args("report data/x --out r/y")).unwrap(),
            Command::Report {
                dir: PathBuf::from("data/x"),
                out: Some(PathBuf::from("r/y"))
            }
        );
        assert_eq!(
            parse(&args("report-paper reports/a --out p.md reports/b")).unwrap(),
            Command::ReportPaper {
                dirs: vec![PathBuf::from("reports/a"), PathBuf::from("reports/b")],
                out: Some(PathBuf::from("p.md"))
            }
        );
        assert!(scenario("--voters 8 --report").unwrap().report);
        assert!(!scenario("--voters 8").unwrap().voting_only);
        assert!(scenario("--voters 8 --voting-only").unwrap().voting_only);
    }

    #[test]
    fn an_estimate_takes_lists() {
        let estimate = |s: &str| match parse(&args(&format!("estimate {s}"))) {
            Ok(Command::Estimate(e)) => Ok(e),
            Ok(other) => panic!("{other:?}"),
            Err(e) => Err(e),
        };
        let e = estimate("").unwrap();
        assert_eq!((e.voters, e.json), (vec![64], None));
        assert_eq!(e.nullifiers, vec![NullifierMode::Batch]);
        let e = estimate(
            "--voters 64,256,1024 --profile babybear4,babybear8 --nullifiers slots,batch --json x",
        )
        .unwrap();
        assert_eq!(e.voters, vec![64, 256, 1024]);
        assert_eq!(e.profiles, vec![Profile::BabyBear4, Profile::BabyBear8]);
        assert_eq!(
            e.nullifiers,
            vec![NullifierMode::Slots, NullifierMode::Batch]
        );
        assert_eq!(e.json, Some(PathBuf::from("x")));
        for bad in [
            "--voters 0",
            "--voters 64,",
            "--voters 64,64",
            "--voters 2048",
            "--profile babybear16",
            "--nullifiers both",
            "--json",
            "--eth mainnet",
        ] {
            assert!(estimate(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn typos_and_out_of_range_values_are_refused() {
        for bad in [
            "",
            "--voters 0",
            "--voters 1025",
            "--voters 8 --concurency 2",
            "--voters 8 --group-size 6",
            "--voters 8 --group-size 64",
            "--voters 8 --invalid 120%",
            "--voters 8 --invalid 40% --double 20% --race 20%",
            "--voters 8 --distribution 1,1",
            "--voters 8 --distribution 1,-1,1",
            "--voters 8 --candidates 9",
            "--voters 8 --jitter",
            "--voters 8 --guest 5",
            "--voters 1024 --guest 60",
            "--voters 8 --panel --candidates 2",
            "--voters 8 --guest 60 --register 10",
            "--voters 8 --register 60",
            "--voters 8 --guest 60 --register 60 --panel",
            "--voters 8 --voting-only --panel",
            "--voters 8 --voting-only --guest 60",
            "--voters 8 --voting-only --report",
            "--voters 8 --profile babybear16",
            "--voters 8 --profile BabyBear8",
            "--voters 8 --profile babybear8 --group-size 4",
        ] {
            assert!(scenario(bad).is_err(), "{bad}");
        }
        assert!(parse(&args("scenario")).is_err());
        for bad in [
            "",
            "--out",
            "--max-delay 5",
            "--out x --max-delay 10001",
            "--out x --typo 1",
        ] {
            assert!(
                parse(&args(&format!("voter-config {bad}"))).is_err(),
                "{bad}"
            );
        }
        assert_eq!(
            parse(&args("voter-config --out x.json --max-delay 0")).unwrap(),
            Command::VoterConfig(VoterConfig {
                out: PathBuf::from("x.json"),
                max_delay_ms: Some(0),
                verifier: None,
            })
        );
        assert_eq!(
            parse(&args(
                "voter-config --verifier http://127.0.0.1:3002 --out x.json"
            ))
            .unwrap(),
            Command::VoterConfig(VoterConfig {
                out: PathBuf::from("x.json"),
                max_delay_ms: None,
                verifier: Some("http://127.0.0.1:3002".into()),
            })
        );
        assert_eq!(
            parse(&args("verifier-config --out v.json")).unwrap(),
            Command::VerifierConfig {
                out: PathBuf::from("v.json")
            }
        );
        for bad in ["", "--out", "--out v.json x", "--typo v.json"] {
            assert!(
                parse(&args(&format!("verifier-config {bad}"))).is_err(),
                "{bad}"
            );
        }
        assert!(parse(&args("report a b")).is_err());
        assert!(parse(&args("report a --out")).is_err());
        assert!(parse(&args("report --out x")).is_err());
        assert!(parse(&args("report-paper")).is_err());
        assert!(parse(&args("report-paper --out x")).is_err());
        assert!(parse(&args("report-paper a --bogus")).is_err());
    }

    #[test]
    fn conveniences_only_in_development() {
        let all = Conveniences {
            direct: true,
            zero_wait: true,
            test_accounts: true,
        };
        let none = Conveniences {
            direct: false,
            zero_wait: false,
            test_accounts: false,
        };
        assert!(check_conveniences(Some("dev"), all).is_ok());
        for env in [Some("ci"), Some("prod"), None] {
            let e = check_conveniences(env, all).unwrap_err();
            assert!(e.contains("--direct") && e.contains("TEST-"), "{e}");
            assert!(check_conveniences(env, none).is_ok());
        }
        let direct_only = Conveniences {
            direct: true,
            ..none
        };
        assert!(check_conveniences(Some("ci"), direct_only).is_err());
    }
}
