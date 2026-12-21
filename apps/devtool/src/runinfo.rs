// SPDX-License-Identifier: MIT OR Apache-2.0

//! `run.json`: what a run was, for a machine to read (task 7.3): the code (git commit), the machine
//! (CPU, memory, AVX2/AVX-512 in the CPU and in the build), whether it ran inside a container, the
//! profiles, the tree depth, the group size, the number of voters and the randomness.
//!
//! **No seed.** A run cannot be replayed from a seed, on purpose: the fake voters' secrets, the election id
//! and the random waits come from the operating system's random source, like a real device's (a seeded
//! generator would make the secrets predictable). What a seed would fix elsewhere is fixed already: who
//! carries which injection and who votes for what follow from the options alone (largest remainder,
//! round-robin; `scenario::assign`). `seed` is therefore always `null`, and `randomness` says why.
//!
//! Nothing here identifies a voter or the machine's user: no path, host name, address or account.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// The format name written into `run.json`; a change to the fields' meaning gets a new name.
pub const RUN_FORMAT: &str = "zkv-devtool-runinfo/v1";

/// Why `seed` is `null` (see the module's documentation).
pub const RANDOMNESS: &str = "no seed: voter secrets, the election id and waits come from the \
operating system's random source; the assignment of votes and injections is deterministic";

/// `run.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunInfo {
    /// [`RUN_FORMAT`].
    pub format: String,
    /// When the run started, UTC, to the second (`2026-12-21T09:30:00Z`); its day names the report folder.
    pub started_utc: String,
    pub git: Git,
    pub hardware: Hardware,
    /// True when devtool ran inside a container (Docker, Podman). Measurements (`make bench`) refuse that.
    pub in_container: bool,
    /// `anvil`, `arlocal`/`turbo-dev`, `BabyBear⁴`/`BabyBear⁸`.
    pub eth_profile: String,
    pub arweave_profile: String,
    pub proof_profile: String,
    pub tree_depth: u8,
    /// Ballots per group proof; 0 in BabyBear⁸ (no aggregation).
    pub group_size: u16,
    /// Fake voters (the browser guest, if any, is not counted here).
    pub voters: usize,
    pub candidates: usize,
    /// Through the relay (`false`) or straight to the services (`--direct`).
    pub direct: bool,
    /// The requested injection shares (0.01 = 1 %), by name.
    pub injection_shares: BTreeMap<String, f64>,
    /// Always `None` (see [`RANDOMNESS`]).
    pub seed: Option<String>,
    pub randomness: String,
    /// The whole machine's memory during the run (all processes, not only devtool's).
    pub memory: MemoryUse,
}

/// The code the run used.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Git {
    /// `git rev-parse HEAD`; `None` outside a git checkout.
    pub commit: Option<String>,
    /// Tracked files differ from the commit (`git status --porcelain --untracked-files=no`).
    pub dirty: Option<bool>,
}

/// The machine and the build.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Hardware {
    /// `/proc/cpuinfo`'s `model name`.
    pub cpu_model: Option<String>,
    pub logical_cores: usize,
    /// `MemTotal`, GB (GiB).
    pub memory_gb: Option<f64>,
    /// What the CPU can do (`/proc/cpuinfo` flags).
    pub cpu_avx2: bool,
    pub cpu_avx512f: bool,
    /// What this build uses (`RUSTFLAGS -C target-cpu=…`). `scripts/e2e` builds devtool and the services
    /// in one `cargo build`, so the services were built the same way.
    pub build_avx2: bool,
    pub build_avx512f: bool,
    /// `x86_64`, `aarch64`, …; `linux`, …
    pub arch: String,
    pub os: String,
}

/// The machine's memory use: `MemTotal − MemAvailable`, sampled once a second.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MemoryUse {
    /// In use when the run started, GB.
    pub used_at_start_gb: Option<f64>,
    /// The most in use at any sample, GB.
    pub peak_used_gb: Option<f64>,
}

/// The commit and whether tracked files changed, from `git` in `root`; `None`s when git is missing or
/// `root` is not a checkout.
pub fn git(root: &Path) -> Git {
    let run = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(root)
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    let commit = run(&["rev-parse", "HEAD"]).filter(|c| c.len() == 40);
    let dirty = commit
        .as_ref()
        .and_then(|_| run(&["status", "--porcelain", "--untracked-files=no"]))
        .map(|s| !s.is_empty());
    Git { commit, dirty }
}

/// The CPU and the build, from `/proc/cpuinfo` and `/proc/meminfo` (Linux; elsewhere the `None`s stay).
pub fn hardware() -> Hardware {
    let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let (cpu_model, flags) = parse_cpuinfo(&cpuinfo);
    Hardware {
        cpu_model,
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        memory_gb: meminfo_kib("MemTotal:").map(kib_to_gb),
        cpu_avx2: flags.iter().any(|f| f == "avx2"),
        cpu_avx512f: flags.iter().any(|f| f == "avx512f"),
        build_avx2: cfg!(target_feature = "avx2"),
        build_avx512f: cfg!(target_feature = "avx512f"),
        arch: std::env::consts::ARCH.into(),
        os: std::env::consts::OS.into(),
    }
}

/// The first processor's model name and flags.
fn parse_cpuinfo(text: &str) -> (Option<String>, Vec<String>) {
    let field = |name: &str| {
        text.lines()
            .find(|l| l.split(':').next().is_some_and(|k| k.trim() == name))
            .and_then(|l| l.split_once(':'))
            .map(|(_, v)| v.trim().to_owned())
    };
    let flags = field("flags")
        .map(|f| f.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default();
    (field("model name").filter(|m| !m.is_empty()), flags)
}

/// True inside a Docker or Podman container: their marker files, or a container runtime in PID 1's
/// control groups.
pub fn in_container() -> bool {
    Path::new("/.dockerenv").exists()
        || Path::new("/run/.containerenv").exists()
        || std::fs::read_to_string("/proc/1/cgroup").is_ok_and(|c| {
            ["docker", "containerd", "kubepods", "libpod"]
                .iter()
                .any(|k| c.contains(k))
        })
}

/// One `/proc/meminfo` line's value, KiB.
fn meminfo_kib(key: &str) -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    info.lines()
        .find_map(|l| l.strip_prefix(key))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()
}

fn kib_to_gb(kib: u64) -> f64 {
    kib as f64 / (1024.0 * 1024.0)
}

/// Memory in use now (`MemTotal − MemAvailable`), KiB.
fn used_kib() -> Option<u64> {
    Some(meminfo_kib("MemTotal:")?.saturating_sub(meminfo_kib("MemAvailable:")?))
}

/// Samples the machine's memory use once a second until dropped.
pub struct MemorySampler {
    start: Option<u64>,
    peak: Arc<AtomicU64>,
    task: tokio::task::JoinHandle<()>,
}

impl MemorySampler {
    /// Starts sampling (needs a Tokio runtime).
    pub fn start() -> Self {
        let start = used_kib();
        let peak = Arc::new(AtomicU64::new(start.unwrap_or(0)));
        let p = peak.clone();
        let task = tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                if let Some(u) = used_kib() {
                    p.fetch_max(u, Ordering::Relaxed);
                }
            }
        });
        Self { start, peak, task }
    }

    /// What was seen so far.
    pub fn read(&self) -> MemoryUse {
        // One last sample, so a short run has its end in the peak too.
        if let Some(u) = used_kib() {
            self.peak.fetch_max(u, Ordering::Relaxed);
        }
        MemoryUse {
            used_at_start_gb: self.start.map(kib_to_gb),
            peak_used_gb: self
                .start
                .map(|_| kib_to_gb(self.peak.load(Ordering::Relaxed))),
        }
    }
}

impl Drop for MemorySampler {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Now, UTC, to the second.
pub fn now_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    utc(secs)
}

/// Unix seconds as `YYYY-MM-DDTHH:MM:SSZ` (the proleptic Gregorian calendar; days from 1970-01-01 to a
/// civil date by Howard Hinnant's `civil_from_days`).
pub fn utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Shift the epoch to 0000-03-01, so a leap day is the last day of its "year".
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097; // day of the era, 0..=146096
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // year of the era, 0..=399
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // day of the year from March 1
    let mp = (5 * doy + 2) / 153; // month from March, 0..=11
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_seconds_become_utc_dates() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        // A leap day and the day after it.
        assert_eq!(utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(utc(951_868_799), "2000-02-29T23:59:59Z");
        assert_eq!(utc(951_868_800), "2000-03-01T00:00:00Z");
        // 2026-12-21 09:30:15 UTC.
        assert_eq!(utc(1_797_845_415), "2026-12-21T09:30:15Z");
    }

    #[test]
    fn the_first_processor_is_read() {
        let text = "processor\t: 0\nmodel name\t: Example CPU 9000\nflags\t\t: fpu sse2 avx2 avx512f\n\n\
                    processor\t: 1\nmodel name\t: Example CPU 9000\nflags\t\t: fpu\n";
        let (model, flags) = parse_cpuinfo(text);
        assert_eq!(model.as_deref(), Some("Example CPU 9000"));
        assert!(flags.iter().any(|f| f == "avx2") && flags.iter().any(|f| f == "avx512f"));
        assert_eq!(parse_cpuinfo(""), (None, Vec::new()));
    }

    #[test]
    fn this_checkout_has_a_commit() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let g = git(&root);
        // A source archive without .git has no commit: then both are unknown together.
        assert_eq!(g.commit.is_some(), g.dirty.is_some());
        if let Some(c) = g.commit {
            assert!(c.chars().all(|ch| ch.is_ascii_hexdigit()));
        }
        assert!(git(Path::new("/")).commit.is_none());
    }
}
