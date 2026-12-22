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
//! **The device** (docs/decisions.md, "Rapor ekleri"): only its model (maker and model name), the CPU, the
//! memory and the operating system, and where Postgres ran (Docker Engine on the machine, or Docker
//! Desktop's virtual machine with its cores and memory). What is read, and nothing else:
//! - `/sys/class/dmi/id/{sys_vendor,product_name,product_version}` (readable without root; the serial
//!   number and the UUID beside them are never opened); on GitHub Actions the runner's kind instead
//!   (`RUNNER_ENVIRONMENT`, `ImageOS`, `RUNNER_ARCH`);
//! - `/proc/cpuinfo` (`model name`, `flags`) and `/proc/meminfo` (`MemTotal`, `MemAvailable`);
//! - `/etc/os-release` (`PRETTY_NAME`) and `/proc/sys/kernel/osrelease`;
//! - `docker info --format '{{.OperatingSystem}}|{{.NCPU}}|{{.MemTotal}}'`: three fields only (no
//!   `docker inspect`, no `docker compose config`: they can print settings).
//!
//! Nothing here identifies a voter or the machine's user: no serial number, UUID, host name, user name,
//! IP or MAC address, or home folder path. The report's test checks every file against this machine's
//! own host name and user name ([`private_names`]).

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
    /// Where Postgres ran; `None` when Docker could not be asked (and in runs from before phase 13).
    #[serde(default)]
    pub postgres: Option<PostgresHost>,
    /// The settings the decisions' speed depends on; `None` in runs from before phase 14.
    #[serde(default)]
    pub services: Option<ServiceSettings>,
}

/// How the services were set up for the run (docs/METRICS.md, "İşçinin eşzamanlılığı ve Postgres ayarı").
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceSettings {
    /// `VERIFIER_CONCURRENCY`: the jobs the verifier worker does at once.
    pub verifier_concurrency: Option<u32>,
    /// The voting database's own answer for each of [`POSTGRES_SETTINGS`], by name (`shared_buffers` →
    /// `128MB`). Empty when it could not be asked.
    pub postgres: BTreeMap<String, String>,
}

/// The Postgres settings a run records: the sizes and limits that were measured, and the three that keep a
/// committed receipt across a crash (all three must be `on`).
pub const POSTGRES_SETTINGS: [&str; 8] = [
    "fsync",
    "full_page_writes",
    "max_connections",
    "max_wal_size",
    "server_version",
    "shared_buffers",
    "synchronous_commit",
    "wal_buffers",
];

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
    /// The maker and model (`LENOVO ThinkPad X1 Carbon Gen 9 (20XW0055UK)`), or the CI runner's kind
    /// (`GitHub Actions (github-hosted, ubuntu24, X64)`); `None` when neither is known (runs from before
    /// phase 13 too).
    #[serde(default)]
    pub device_model: Option<String>,
    /// The operating system's name and kernel (`Ubuntu 26.04.1 LTS, Linux 7.0.0-48-generic`).
    #[serde(default)]
    pub os_version: Option<String>,
}

/// Where the voting database ran: Docker Engine on this machine, or Docker Desktop's virtual machine.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PostgresHost {
    /// `docker-desktop` or `docker-engine`.
    pub engine: String,
    /// The cores and the memory Docker reports: the virtual machine's on Docker Desktop, the machine's on
    /// Docker Engine.
    pub cpus: Option<u32>,
    pub memory_bytes: Option<u64>,
}

impl PostgresHost {
    pub fn is_desktop(&self) -> bool {
        self.engine == "docker-desktop"
    }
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
        device_model: device_model(),
        os_version: os_version(),
    }
}

/// The device's model: on GitHub Actions the runner's kind, elsewhere the firmware's maker and model.
fn device_model() -> Option<String> {
    if std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true") {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let parts: Vec<String> = ["RUNNER_ENVIRONMENT", "ImageOS", "RUNNER_ARCH"]
            .iter()
            .filter_map(|k| var(k))
            .collect();
        return Some(if parts.is_empty() {
            "GitHub Actions".to_owned()
        } else {
            format!("GitHub Actions ({})", parts.join(", "))
        });
    }
    let dmi = |f: &str| std::fs::read_to_string(Path::new("/sys/class/dmi/id").join(f)).ok();
    model_name(
        dmi("sys_vendor").as_deref(),
        dmi("product_name").as_deref(),
        dmi("product_version").as_deref(),
    )
}

/// The firmware's strings as one name: `maker version (name)` when the version is the model's marketing
/// name (Lenovo puts it there, and the machine type in the name), else `maker name`. The placeholders
/// that firmware leaves in these fields ("To be filled by O.E.M.", "System Version", "1.0", …) are dropped.
fn model_name(vendor: Option<&str>, name: Option<&str>, version: Option<&str>) -> Option<String> {
    fn real(s: Option<&str>) -> Option<String> {
        let s = s?.trim();
        let low = s.to_ascii_lowercase();
        let placeholder = s.is_empty()
            || [
                "none",
                "default string",
                "not applicable",
                "not specified",
                "not available",
                "unknown",
                "system product name",
                "system version",
                "system manufacturer",
                "type1productconfigid",
                "invalid",
            ]
            .contains(&low.as_str())
            || low.contains("o.e.m")
            || low.contains("filled by")
            // Version numbers ("1.0", "0.1", "x.x"), not names.
            || s.chars().all(|c| c.is_ascii_digit() || c == '.' || c == 'x' || c == 'X');
        (!placeholder).then(|| s.split_whitespace().collect::<Vec<_>>().join(" "))
    }
    let (vendor, name, version) = (real(vendor), real(name), real(version));
    let model = match (name, version) {
        // The version holds letters and a space: a marketing name ("ThinkPad X1 Carbon Gen 9").
        (Some(n), Some(v)) if v.contains(' ') && v != n => format!("{v} ({n})"),
        (Some(n), _) => n,
        (None, Some(v)) => v,
        (None, None) => return vendor,
    };
    Some(match vendor {
        Some(m) if !model.to_lowercase().starts_with(&m.to_lowercase()) => format!("{m} {model}"),
        _ => model,
    })
}

/// The operating system's `PRETTY_NAME` and the kernel's release.
fn os_version() -> Option<String> {
    let pretty = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| pretty_name(&t));
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .ok()
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty());
    match (pretty, kernel) {
        (Some(p), Some(k)) => Some(format!("{p}, Linux {k}")),
        (Some(p), None) => Some(p),
        (None, Some(k)) => Some(format!("Linux {k}")),
        (None, None) => None,
    }
}

/// `PRETTY_NAME="Ubuntu 26.04.1 LTS"` → `Ubuntu 26.04.1 LTS`.
fn pretty_name(os_release: &str) -> Option<String> {
    os_release
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|v| v.trim().trim_matches('"').trim_matches('\'').to_owned())
        .filter(|v| !v.is_empty())
}

/// The run's [`ServiceSettings`]: the worker's setting from the configuration the services share, Postgres's from
/// Postgres itself (what is in force, not what a file asks for).
pub async fn service_settings(config: &zkv_config::Config) -> ServiceSettings {
    let names: Vec<String> = POSTGRES_SETTINGS.iter().map(|&n| n.to_owned()).collect();
    let postgres = match zkv_db::connect(config, zkv_db::Database::Voting, 1).await {
        Ok(pool) => {
            let rows: Vec<(String, String)> = sqlx::query_as(
                "SELECT name, current_setting(name) FROM pg_settings WHERE name = ANY($1)",
            )
            .bind(&names)
            .fetch_all(&pool)
            .await
            .unwrap_or_default();
            pool.close().await;
            rows.into_iter().collect()
        }
        Err(_) => BTreeMap::new(),
    };
    ServiceSettings {
        verifier_concurrency: config
            .get("VERIFIER_CONCURRENCY")
            .and_then(|v| v.parse().ok()),
        postgres,
    }
}

/// Where Postgres runs, from `docker info` (three fields; at most 10 s). `None` when Docker does not answer.
pub fn postgres_host() -> Option<PostgresHost> {
    let mut child = std::process::Command::new("docker")
        .args([
            "info",
            "--format",
            "{{.OperatingSystem}}|{{.NCPU}}|{{.MemTotal}}",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    // A stopped Docker Desktop can keep the client waiting: give it 10 s.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) | Err(_) => return None,
            Ok(None) if std::time::Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut out).ok()?;
    parse_docker_info(&out)
}

/// `Docker Desktop|8|7940894720` → Docker Desktop, 8 cores, 7.94 GB. The operating system's name only
/// decides the engine; it is not kept.
fn parse_docker_info(text: &str) -> Option<PostgresHost> {
    let mut parts = text.trim().splitn(3, '|');
    let os = parts.next()?.trim();
    if os.is_empty() {
        return None;
    }
    Some(PostgresHost {
        engine: if os.contains("Docker Desktop") {
            "docker-desktop"
        } else {
            "docker-engine"
        }
        .to_owned(),
        cpus: parts.next().and_then(|n| n.trim().parse().ok()),
        memory_bytes: parts.next().and_then(|n| n.trim().parse().ok()),
    })
}

/// This machine's host name, user name and home folder: what must never be in a public file. Names shorter
/// than 3 characters are left out (they would match ordinary words).
pub fn private_names() -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(h) = std::fs::read_to_string("/proc/sys/kernel/hostname") {
        names.push(h.trim().to_owned());
    }
    for var in ["USER", "LOGNAME", "HOME"] {
        if let Ok(v) = std::env::var(var) {
            names.push(v);
        }
    }
    names.retain(|n| n.chars().count() >= 3 && n != "/root" && n != "root");
    names.sort();
    names.dedup();
    names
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
    fn device_models_skip_firmware_placeholders() {
        assert_eq!(
            model_name(
                Some("LENOVO\n"),
                Some("20XW0055UK\n"),
                Some("ThinkPad X1 Carbon Gen 9\n")
            )
            .as_deref(),
            Some("LENOVO ThinkPad X1 Carbon Gen 9 (20XW0055UK)")
        );
        assert_eq!(
            model_name(Some("Dell Inc."), Some("XPS 13 9310"), Some("1.0")).as_deref(),
            Some("Dell Inc. XPS 13 9310")
        );
        assert_eq!(
            model_name(
                Some("System manufacturer"),
                Some("System Product Name"),
                Some("System Version")
            ),
            None
        );
        assert_eq!(
            model_name(
                Some("ASUS"),
                Some("To be filled by O.E.M."),
                Some("Default string")
            )
            .as_deref(),
            Some("ASUS")
        );
        // A maker already in the model's name is not repeated.
        assert_eq!(
            model_name(
                Some("Microsoft Corporation"),
                Some("Virtual Machine"),
                Some("7.0")
            )
            .as_deref(),
            Some("Microsoft Corporation Virtual Machine")
        );
        assert_eq!(
            model_name(Some("HP"), Some("HP EliteBook 840 G8"), None).as_deref(),
            Some("HP EliteBook 840 G8")
        );
    }

    #[test]
    fn os_release_and_docker_info_are_read() {
        assert_eq!(
            pretty_name("NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 26.04.1 LTS\"\nID=ubuntu\n")
                .as_deref(),
            Some("Ubuntu 26.04.1 LTS")
        );
        assert_eq!(pretty_name("ID=x\n"), None);
        let d = parse_docker_info("Docker Desktop|8|7940894720\n").unwrap();
        assert!(d.is_desktop());
        assert_eq!((d.cpus, d.memory_bytes), (Some(8), Some(7_940_894_720)));
        let e = parse_docker_info("Ubuntu 24.04.3 LTS|4|16772272128").unwrap();
        assert_eq!(e.engine, "docker-engine");
        assert_eq!(parse_docker_info(""), None);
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
