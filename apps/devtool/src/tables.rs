// SPDX-License-Identifier: MIT OR Apache-2.0

//! The report's tables: the raw measurements as CSV files and `summary.md`, the summary for a person.
//!
//! Everything here is a function of the run folder's files ([`Inputs`]): the same files always give the
//! same bytes (no clock, no map with a random order, fixed number formats). The CSV files are for programs:
//! a dot as the decimal point, no grouping, exact integers for wei and winc. `summary.md` is for people: the
//! Turkish way (`1.234,5`), like docs/METRICS.md.

use std::fmt::Write as _;

use crate::charts::{bytes, bytes_range, grouped};
use crate::report::Inputs;
use crate::spending::{self, Cost, SpendingFile};
use crate::stats::{self, Stage};

/// The percentiles of every stage that has timings, from `timings.csv` (not from `summary.json`, which
/// has no p95 before phase 12).
pub fn stage_summaries(timings: &[(Stage, f64)]) -> Vec<(Stage, stats::Summary)> {
    Stage::ALL
        .into_iter()
        .filter_map(|stage| {
            let v: Vec<f64> = timings
                .iter()
                .filter(|t| t.0 == stage)
                .map(|t| t.1)
                .collect();
            stats::summarize(&v).map(|s| (stage, s))
        })
        .collect()
}

/// One CSV field: quoted when it holds a comma, a quote or a line break.
fn field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

/// A CSV file from a header and rows.
fn csv(header: &[&str], rows: impl IntoIterator<Item = Vec<String>>) -> String {
    let mut out = header.join(",");
    out.push('\n');
    for row in rows {
        out.push_str(&row.iter().map(|f| field(f)).collect::<Vec<_>>().join(","));
        out.push('\n');
    }
    out
}

/// An integer amount of the smallest unit (wei: 18 places, winc: 12) as an exact decimal (`0.0015`).
pub fn exact(units: &str, places: u32) -> String {
    let Ok(x) = units.parse::<u128>() else {
        return String::new();
    };
    let scale = 10u128.pow(places);
    let frac = format!("{:0width$}", x % scale, width = places as usize);
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() {
        (x / scale).to_string()
    } else {
        format!("{}.{frac}", x / scale)
    }
}

/// The CSV files, by name.
pub fn csv_files(i: &Inputs) -> Vec<(String, String)> {
    let s = &i.summary;
    let mut files = Vec::new();
    files.push((
        "stages.csv".to_owned(),
        csv(
            &[
                "stage", "count", "p50_ms", "p90_ms", "p95_ms", "p99_ms", "max_ms", "mean_ms",
            ],
            stage_summaries(&i.timings).into_iter().map(|(stage, x)| {
                vec![
                    stage.as_str().to_owned(),
                    x.count.to_string(),
                    format!("{:.3}", x.p50),
                    format!("{:.3}", x.p90),
                    format!("{:.3}", x.p95),
                    format!("{:.3}", x.p99),
                    format!("{:.3}", x.max),
                    format!("{:.3}", x.mean),
                ]
            }),
        ),
    ));
    files.push((
        "phases.csv".to_owned(),
        csv(
            &["phase", "start_s", "duration_s"],
            s.phases.iter().map(|p| {
                vec![
                    p.name.clone(),
                    format!("{:.3}", p.start_s),
                    format!("{:.3}", p.end_s - p.start_s),
                ]
            }),
        ),
    ));
    files.push((
        "tally.csv".to_owned(),
        csv(
            &["choice", "expected", "proven"],
            s.choices.iter().enumerate().map(|(n, c)| {
                let at = |v: &[u32]| v.get(n).map_or(String::new(), u32::to_string);
                vec![c.clone(), at(&s.expected_tally), at(&s.proven_tally)]
            }),
        ),
    ));
    files.push((
        "refusals.csv".to_owned(),
        csv(
            &["what", "code", "count"],
            s.commitment_refusals
                .iter()
                .map(|(k, v)| ("commitment", k, v))
                .chain(s.ballot_refusals.iter().map(|(k, v)| ("ballot", k, v)))
                .map(|(w, k, v)| vec![w.to_owned(), k.clone(), v.to_string()]),
        ),
    ));
    files.push((
        "injections.csv".to_owned(),
        csv(
            &["injection", "voters"],
            s.injections
                .iter()
                .map(|(k, v)| vec![k.clone(), v.to_string()]),
        ),
    ));
    files.push((
        "sizes.csv".to_owned(),
        csv(
            &["measure", "value"],
            s.sizes.iter().map(|(k, v)| vec![k.clone(), v.clone()]),
        ),
    ));
    if !s.worker_steps.is_empty() {
        files.push((
            "worker_steps.csv".to_owned(),
            csv(
                &["job", "step", "jobs", "seconds"],
                s.worker_steps.iter().map(|w| {
                    vec![
                        w.job.clone(),
                        w.step.clone(),
                        w.jobs.to_string(),
                        format!("{:.6}", w.seconds),
                    ]
                }),
            ),
        ));
    }
    if let Some(sp) = &i.spending {
        files.push((
            "transactions.csv".to_owned(),
            csv(
                &[
                    "n",
                    "kind",
                    "profile",
                    "gas_used",
                    "gas_price_wei",
                    "fee_wei",
                    "fee_eth",
                    "fee_usd",
                ],
                sp.transactions.iter().enumerate().map(|(n, t)| {
                    vec![
                        (n + 1).to_string(),
                        t.kind.clone(),
                        t.profile.clone(),
                        t.gas_used.to_string(),
                        t.gas_price_wei.clone(),
                        t.fee_wei.clone(),
                        exact(&t.fee_wei, 18),
                        format!("{:.6}", spending::eth(&t.fee_wei) * sp.rates.eth_usd),
                    ]
                }),
            ),
        ));
        files.push((
            "spending_items.csv".to_owned(),
            csv(
                &[
                    "item",
                    "transactions",
                    "gas_used",
                    "fee_wei",
                    "inclusion_mean_s",
                ],
                sp.parts().iter().map(|p| {
                    vec![
                        p.name.to_owned(),
                        p.transactions.to_string(),
                        p.gas.to_string(),
                        p.fee_wei.to_string(),
                        p.inclusion_s.map_or(String::new(), |s| format!("{s:.3}")),
                    ]
                }),
            ),
        ));
        files.push((
            "uploads.csv".to_owned(),
            csv(
                &[
                    "kind",
                    "items",
                    "uploaded",
                    "unrecorded",
                    "bytes",
                    "winc",
                    "credits",
                    "usd",
                ],
                sp.uploads.iter().map(|u| {
                    vec![
                        u.kind.clone(),
                        u.items.to_string(),
                        u.uploaded.to_string(),
                        u.unrecorded.to_string(),
                        u.bytes.clone(),
                        u.winc.clone(),
                        exact(&u.winc, 12),
                        format!("{:.6}", spending::credits(&u.winc) * sp.rates.credit_usd),
                    ]
                }),
            ),
        ));
        let c = sp.costs(s.ballots_counted);
        // The estimates for the main networks (empty in runs from before phase 13): the credits in SOL,
        // and the run's gas at Ethereum mainnet's gas price, in ETH and USD.
        let (sol, gas) = (sp.sol(), sp.mainnet_gas_estimate());
        let row = |name: &str, c: &Cost, per: f64| {
            let opt = |x: Option<f64>, places: usize| {
                x.map_or(String::new(), |x| format!("{:.*}", places, x / per))
            };
            vec![
                name.to_owned(),
                format!("{:.18}", c.eth),
                format!("{:.12}", c.credits),
                format!("{:.6}", c.usd_eth),
                format!("{:.6}", c.usd_credits),
                format!("{:.6}", c.usd()),
                opt(sol, 12),
                opt(gas.map(|g| g.0), 18),
                opt(gas.map(|g| g.1), 6),
            ]
        };
        let mut rows = vec![row("total", &c.total, 1.0)];
        if let Some(p) = &c.per_ballot {
            rows.push(row("per_counted_ballot", p, s.ballots_counted as f64));
        }
        files.push((
            "costs.csv".to_owned(),
            csv(
                &[
                    "measure",
                    "eth",
                    "turbo_credits",
                    "usd_eth",
                    "usd_credits",
                    "usd",
                    "sol_for_credits",
                    "eth_at_mainnet_gas_price",
                    "usd_at_mainnet_gas_price",
                ],
                rows,
            ),
        ));
        let r = &sp.rates;
        let source = |x| match x {
            zkv_api::admin::RateSource::Live => "live",
            zkv_api::admin::RateSource::Local => "local",
        };
        let read_at = r.read_at.map_or(String::new(), crate::runinfo::utc);
        files.push((
            "rates.csv".to_owned(),
            csv(
                &["unit", "usd", "source", "read_at_utc", "local_date"],
                [
                    vec![
                        "eth".to_owned(),
                        format!("{}", r.eth_usd),
                        source(r.eth_source).to_owned(),
                        read_at.clone(),
                        r.local_date.clone(),
                    ],
                    vec![
                        "turbo_credit".to_owned(),
                        format!("{}", r.credit_usd),
                        source(r.credit_source).to_owned(),
                        read_at,
                        r.local_date.clone(),
                    ],
                ],
            ),
        ));
        if let Some(m) = &sp.mainnet {
            let read_at = m.read_at.map_or(String::new(), crate::runinfo::utc);
            let row = |name: &str, value: String, src| {
                vec![
                    name.to_owned(),
                    value,
                    source(src).to_owned(),
                    read_at.clone(),
                    m.local_date.clone(),
                ]
            };
            files.push((
                "mainnet_prices.csv".to_owned(),
                csv(
                    &["measure", "value", "source", "read_at_utc", "local_date"],
                    [
                        row("sol_usd", format!("{}", m.sol_usd), m.sol_source),
                        row(
                            "turbo_winc_per_sol",
                            m.winc_per_sol.clone(),
                            m.winc_per_sol_source,
                        ),
                        row(
                            "eth_mainnet_gas_price_wei",
                            m.gas_price_wei.clone(),
                            m.gas_price_source,
                        ),
                    ],
                ),
            ));
        }
    }
    files
}

/// `1.234,5` (summary.md's numbers).
fn md(x: f64, decimals: usize) -> String {
    grouped(x, decimals, '.')
}

/// About `digits` significant digits, at most 12 places (amounts from 10^-9 ETH to thousands of USD).
pub fn sig(x: f64, digits: i32) -> String {
    sig_sep(x, digits, '.')
}

/// [`sig`] with `sep` between digit groups (a narrow space in report.html).
pub fn sig_sep(x: f64, digits: i32, sep: char) -> String {
    if x == 0.0 || !x.is_finite() {
        return "0".into();
    }
    let places = (digits - 1 - x.abs().log10().floor() as i32).clamp(0, 12) as usize;
    grouped(x, places, sep)
}

/// A Markdown table cell: no pipe and no line break.
fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace(['\n', '\r'], " ")
}

fn yes(b: bool) -> &'static str {
    if b { "var" } else { "yok" }
}

/// A row of a two-column report table: a label and its value, as plain text (summary.md puts it in a
/// Markdown cell, report.html escapes it).
pub type Row = (String, String);

/// The proof profile's name; runs from before the second profile were all BabyBear⁴ (their summary has none).
pub fn profile_name(i: &Inputs) -> &str {
    if i.summary.proof_profile.is_empty() {
        "BabyBear⁴"
    } else {
        &i.summary.proof_profile
    }
}

/// Seconds as `3.108 s (51 dk 48 s)`; under a minute `12,3 s`.
pub fn duration(secs: f64, sep: char) -> String {
    if secs < 60.0 {
        return format!("{} s", grouped(secs, 1, sep));
    }
    let whole = secs.round() as u64;
    let (h, m, s) = (whole / 3600, whole % 3600 / 60, whole % 60);
    let parts = if h > 0 {
        format!("{h} sa {m} dk")
    } else {
        format!("{m} dk {s} s")
    };
    format!("{} s ({parts})", grouped(secs, 0, sep))
}

/// GiB with one decimal (the memory: what the operating system reports, in binary units).
fn gib(x: Option<f64>, sep: char) -> String {
    x.map_or("–".to_owned(), |g| format!("{} GiB", grouped(g, 1, sep)))
}

/// Where Postgres ran, in words.
pub fn postgres_text(p: Option<&crate::runinfo::PostgresHost>, sep: char) -> String {
    let Some(p) = p else {
        return "–".to_owned();
    };
    let size = |p: &crate::runinfo::PostgresHost| {
        let mut parts = Vec::new();
        if let Some(c) = p.cpus {
            parts.push(format!("{c} çekirdek"));
        }
        if let Some(b) = p.memory_bytes {
            parts.push(gib(Some(b as f64 / (1024.0 * 1024.0 * 1024.0)), sep));
        }
        parts.join(", ")
    };
    if p.is_desktop() {
        format!("Docker Desktop'ın sanal makinesi: {}", size(p))
    } else {
        format!("Docker Engine, makinenin kendisinde ({})", size(p))
    }
}

/// The Postgres settings a run recorded, in words: (sizes and limits, the three that keep a committed receipt
/// across a crash). "–" when Postgres could not be asked.
pub fn postgres_settings_text(s: &crate::runinfo::ServiceSettings) -> (String, String) {
    let list = |names: &[&str]| {
        let parts: Vec<String> = names
            .iter()
            .filter_map(|&n| s.postgres.get(n).map(|v| format!("{n} {v}")))
            .collect();
        if parts.is_empty() {
            "–".to_owned()
        } else {
            parts.join(", ")
        }
    };
    (
        list(&[
            "shared_buffers",
            "wal_buffers",
            "max_wal_size",
            "max_connections",
            "server_version",
        ]),
        list(&["fsync", "synchronous_commit", "full_page_writes"]),
    )
}

/// What a run's decision times start from, in words (`RunSummary::decisions_timed`).
pub fn decisions_text(s: &crate::scenario::RunSummary) -> &'static str {
    if s.decisions_timed == crate::scenario::DECISIONS_FROM_SENDING {
        "isteğin gönderilmesinden"
    } else {
        "devtool'un istek sırasına girilmesinden (sıra beklemesi dahil)"
    }
}

/// The verifier worker's jobs, in the order a voter sends them, and their steps in the order they happen
/// (`job_phase_seconds`, services/verifier-worker/src/metrics.rs), with their Turkish names.
const WORKER_JOBS: [(&str, &str); 2] = [("verify_commitment", "Taahhüt"), ("verify_ballot", "Oy")];
const WORKER_STEPS: [(&str, &str); 6] = [
    ("take", "kuyruktan alma"),
    ("read", "satırın okunması"),
    ("verify", "ispat denetimi"),
    ("sign", "fiş imzası"),
    ("decide", "kararın yazılması"),
    ("commit", "işlemin kapanması (commit)"),
];

/// Where the verifier worker's time went: job, step, jobs, mean (ms), total (s), share of the job (%). Every job
/// ends with its total, whose mean is a whole job's.
pub fn worker_step_rows(i: &Inputs, sep: char) -> Vec<[String; 6]> {
    let mut rows = Vec::new();
    for (job, job_tr) in WORKER_JOBS {
        let step = |name: &str| {
            i.summary
                .worker_steps
                .iter()
                .find(|s| s.job == job && s.step == name)
        };
        // Every job is taken from the queue exactly once: that step's count is the number of jobs.
        let Some(jobs) = step("take").map(|s| s.jobs).filter(|&n| n > 0) else {
            continue;
        };
        let total: f64 = WORKER_STEPS
            .iter()
            .filter_map(|(name, _)| step(name))
            .map(|s| s.seconds)
            .sum();
        let share = |x: f64| {
            if total > 0.0 {
                grouped(100.0 * x / total, 1, sep)
            } else {
                "–".to_owned()
            }
        };
        for (name, step_tr) in WORKER_STEPS {
            let Some(s) = step(name).filter(|s| s.jobs > 0) else {
                continue;
            };
            rows.push([
                job_tr.to_owned(),
                step_tr.to_owned(),
                grouped(s.jobs as f64, 0, sep),
                grouped(1000.0 * s.seconds / s.jobs as f64, 2, sep),
                grouped(s.seconds, 2, sep),
                share(s.seconds),
            ]);
        }
        rows.push([
            job_tr.to_owned(),
            "toplam".to_owned(),
            grouped(jobs as f64, 0, sep),
            grouped(1000.0 * total / jobs as f64, 2, sep),
            grouped(total, 2, sep),
            share(total),
        ]);
    }
    rows
}

/// The run and the device: the "Koşu" table of summary.md and report.html (what run.json says; a run from
/// before phase 12 has only the summary's part).
pub fn run_rows(i: &Inputs, sep: char) -> Vec<Row> {
    let s = &i.summary;
    let n = |x: f64, d: usize| grouped(x, d, sep);
    let mut rows: Vec<Row> = Vec::new();
    let mut row = |k: &str, v: String| rows.push((k.to_owned(), v));
    row("İspat profili", profile_name(i).to_owned());
    row("Ethereum / Arweave", format!("{} / {}", s.eth, s.arweave));
    row(
        "Seçmen / aday",
        format!("{} / {}", n(s.voters as f64, 0), s.candidates),
    );
    row(
        "Ağaç derinliği / grup boyutu",
        format!(
            "{} / {}",
            s.tree_depth,
            if s.group_size == 0 {
                "– (birleştirme yok)".to_owned()
            } else {
                s.group_size.to_string()
            }
        ),
    );
    row(
        "Gönderim",
        if s.direct {
            "doğrudan (aktarıcısız)".into()
        } else {
            "aktarıcı (OHTTP) üzerinden".into()
        },
    );
    row(
        "Aynı anda ispat / istek",
        format!(
            "{} / {}",
            s.machine.proof_concurrency, s.machine.requests_in_flight
        ),
    );
    row("Karar süresinin başı", decisions_text(s).to_owned());
    if s.voting_only {
        row(
            "Kapsam",
            "yalnızca oylama: bütün oylar karara bağlanınca durdu; sayım, yayın ve son denetimler yok".into(),
        );
    }
    match &i.run {
        Some(r) => {
            let shares: Vec<String> = r
                .injection_shares
                .iter()
                .filter(|(_, v)| **v > 0.0)
                .map(|(k, v)| format!("{k} %{}", n(v * 100.0, 1)))
                .collect();
            row(
                "Enjeksiyon payları",
                if shares.is_empty() {
                    "yok".into()
                } else {
                    shares.join(", ")
                },
            );
            let h = &r.hardware;
            row(
                "Cihaz modeli",
                h.device_model.clone().unwrap_or_else(|| "–".into()),
            );
            row(
                "İşlemci",
                format!(
                    "{}, {} mantıksal çekirdek ({})",
                    h.cpu_model.as_deref().unwrap_or("bilinmiyor"),
                    h.logical_cores,
                    h.arch
                ),
            );
            row(
                "RAM",
                format!(
                    "{}; koşuda en çok {} kullanıldı (başta {})",
                    gib(h.memory_gb, sep),
                    gib(r.memory.peak_used_gb, sep),
                    gib(r.memory.used_at_start_gb, sep)
                ),
            );
            row(
                "İşletim sistemi",
                h.os_version.clone().unwrap_or_else(|| h.os.clone()),
            );
            row("Postgres", postgres_text(r.postgres.as_ref(), sep));
            if let Some(services) = &r.services {
                let (sizes, durability) = postgres_settings_text(services);
                row("Postgres ayarları", sizes);
                row("Postgres dayanıklılığı", durability);
                row(
                    "İşçinin aynı anda yaptığı iş",
                    services
                        .verifier_concurrency
                        .map_or("–".into(), |c| c.to_string()),
                );
            }
            row(
                "AVX2 / AVX-512",
                format!(
                    "işlemcide {} / {}; derlemede {} / {}",
                    yes(h.cpu_avx2),
                    yes(h.cpu_avx512f),
                    yes(h.build_avx2),
                    yes(h.build_avx512f)
                ),
            );
            row(
                "Konteyner",
                if r.in_container {
                    "evet (konteyner içinde)".into()
                } else {
                    "hayır (makinede, Docker dışında)".into()
                },
            );
            row(
                "Rastgelelik",
                match &r.seed {
                    Some(seed) => format!("seed {seed}"),
                    None => "seed yok: seçmen sırları, oylama kimliği ve beklemeler işletim sisteminin rastgele kaynağından; \
                             oyların ve enjeksiyonların dağılımı seçeneklerden belirlenir"
                        .into(),
                },
            );
            row(
                "Commit",
                r.git.commit.as_deref().map_or("–".into(), |c| {
                    format!(
                        "{}{}",
                        &c[..c.len().min(12)],
                        if r.git.dirty == Some(true) {
                            " (kaydedilmemiş değişiklikle)"
                        } else {
                            ""
                        }
                    )
                }),
            );
            row("Başlangıç (UTC)", r.started_utc.clone());
        }
        None => row("Mantıksal çekirdek", s.machine.cores.to_string()),
    }
    row(
        "devtool tepe belleği",
        s.peak_rss_mib
            .map_or("–".into(), |x| format!("{} MiB", n(x, 0))),
    );
    row("Toplam süre", duration(s.total_s, sep));
    rows
}

/// The proofs' and the packet's sizes, in decimal units (the exact bytes are in sizes.csv).
pub fn size_rows(i: &Inputs, sep: char) -> Vec<Row> {
    let sizes = &i.summary.sizes;
    [
        ("permit_proof", "İzin ispatı (en küçük–en büyük)"),
        ("ballot_proof", "Oy ispatı (en küçük–en büyük)"),
        ("final_proof", "Son ispat (final.bin)"),
        ("aggregate_packet", "Zincirdeki paket"),
    ]
    .into_iter()
    .filter_map(|(k, label)| {
        sizes
            .get(k)
            .map(|v| (label.to_owned(), bytes_range(v, sep)))
    })
    .collect()
}

/// The space the ballots take, next to the Arweave total: every ballot sent (refused ones too) and the
/// counted ones, each as its Arweave item; what was uploaded to Arweave in all (every kind of item); what
/// was read back from ArLocal.
pub fn ballot_space_rows(i: &Inputs, sep: char) -> Vec<Row> {
    let s = &i.summary;
    let get = |k: &str| s.sizes.get(k).and_then(|v| v.parse::<f64>().ok());
    let n = |x: f64| grouped(x, 0, sep);
    let mut rows = Vec::new();
    if let (Some(count), Some(b)) = (get("ballots_sent"), get("ballots_sent_bytes")) {
        rows.push((
            format!(
                "Gönderilen bütün oylar ({} oy, reddedilenler dahil)",
                n(count)
            ),
            bytes(b, sep),
        ));
    }
    if let Some(b) = get("ballots_counted_bytes") {
        rows.push((
            format!("Sayılan oylar ({} oy)", n(s.ballots_counted as f64)),
            bytes(b, sep),
        ));
    }
    if let Some(sp) = &i.spending {
        let items: u64 = sp.uploads.iter().map(|u| u.uploaded).sum();
        rows.push((
            format!(
                "Arweave'e yüklenen toplam ({} öğe, bütün türler)",
                n(items as f64)
            ),
            bytes(spending::amount(&sp.totals.upload_bytes), sep),
        ));
    }
    if let (Some(items), Some(b)) = (get("arweave_items"), get("arweave_bytes")) {
        rows.push((
            format!("Arweave'den geri okunan ({} mantıksal öğe)", n(items)),
            bytes(b, sep),
        ));
    }
    rows
}

/// The Ethereum spending by item, then the total: name, transactions, gas, fee, USD, mean time from sending to
/// the receipt.
pub fn eth_part_rows(sp: &SpendingFile, sep: char) -> Vec<[String; 6]> {
    let usd = |eth: f64| sig_sep(eth * sp.rates.eth_usd, 4, sep);
    let mut rows: Vec<[String; 6]> = sp
        .parts()
        .iter()
        .map(|p| {
            let fee = p.fee_wei as f64 / 1e18;
            [
                p.name.to_owned(),
                p.transactions.to_string(),
                grouped(p.gas as f64, 0, sep),
                sig_sep(fee, 4, sep),
                usd(fee),
                p.inclusion_s.map_or("–".into(), |t| duration(t, sep)),
            ]
        })
        .collect();
    let fee = spending::eth(&sp.totals.fee_wei);
    rows.push([
        "Toplam".into(),
        sp.totals.transactions.to_string(),
        grouped(spending::amount(&sp.totals.gas), 0, sep),
        sig_sep(fee, 4, sep),
        usd(fee),
        String::new(),
    ]);
    rows
}

/// The rates line: `1 ETH = 1.560,00 USD, tahmin (yerel kur, 2026-12-20); 1 Turbo kredisi …`.
pub fn rates_text(sp: &SpendingFile, sep: char) -> String {
    let r = &sp.rates;
    let mut text = format!(
        "1 ETH = {} USD, {}; 1 Turbo kredisi (10¹² winc) = {} USD, {}",
        grouped(r.eth_usd, 2, sep),
        spending::source_tr(r.eth_source, &r.local_date),
        grouped(r.credit_usd, 2, sep),
        spending::source_tr(r.credit_source, &r.local_date)
    );
    if let Some(t) = r.read_at {
        let _ = write!(text, "; canlı kur {} UTC'de okundu", crate::runinfo::utc(t));
    }
    text
}

/// What the run's test-network spending is, in words: no real money, and how its USD value was found.
pub fn network_notes(i: &Inputs) -> Vec<&'static str> {
    let s = &i.summary;
    let mut notes = Vec::new();
    match s.eth.as_str() {
        "anvil" => notes.push(
            "Anvil yerel bir test zinciridir ve gas fiyatı yapaydır: ETH tutarları bu koşunun harcamasının biçimidir, \
             gerçek maliyet değildir.",
        ),
        "sepolia" => notes.push(
            "Sepolia test ağıdır, harcanan ETH gerçek para değildir: USD karşılığı ana ağ kuruyla hesaplanmış bir tahmindir. \
             Sepolia'nın gas fiyatı ana ağınkinden farklıdır; ana ağdaki karşılık ayrıca, koşu günündeki ana ağ gas fiyatıyla tahmin edilir. \
             Sepolia Amsterdam kurallarındadır: ana ağ bu kurallara geçene kadar aynı paket orada yaklaşık 7 kat az gas tüketir.",
        ),
        _ => {}
    }
    match s.arweave.as_str() {
        "arlocal" => notes.push("ArLocal yerel bir Arweave benzeridir ve ücret almaz."),
        "turbo-dev" => notes.push(
            "turbo-dev'in kredisi Solana devnet SOL'uyla alınan test kredisidir, gerçek para değildir: SOL ve USD karşılıkları \
             ana ağ fiyatlarıyla hesaplanmış tahminlerdir.",
        ),
        "arweave-mainnet" => notes.push(
            "Arweave öğeleri ana ağdadır: kalıcı ve herkese açıktır. Yükleme Turbo'nun ücretsiz sınırı içinde yapılır \
             (öğe başına 107.520 bayt, cüzdan başına toplam 10 MiB); kredi harcanmaz.",
        ),
        _ => {}
    }
    notes
}

/// The main networks' equivalents of a test-network run (estimates): the run's gas at Ethereum mainnet's
/// gas price, and the Turbo credits in SOL. Empty without the prices (runs from before phase 13) and for
/// spending on a main network itself.
pub fn mainnet_rows(i: &Inputs, sep: char) -> Vec<Row> {
    let s = &i.summary;
    let Some(sp) = &i.spending else {
        return Vec::new();
    };
    let Some(m) = &sp.mainnet else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    if spending::eth_is_test(&s.eth)
        && let Some((eth, usd)) = sp.mainnet_gas_estimate()
    {
        rows.push((
            "Ethereum: bu koşunun gas'ı, ana ağın gas fiyatıyla".to_owned(),
            format!(
                "{} gas × {} gwei = {} ETH ≈ {} USD; gas fiyatı {}",
                grouped(spending::amount(&sp.totals.gas), 0, sep),
                sig_sep(spending::amount(&m.gas_price_wei) / 1e9, 3, sep),
                sig_sep(eth, 4, sep),
                sig_sep(usd, 4, sep),
                spending::value_source_tr(m.gas_price_source, &m.local_date)
            ),
        ));
    }
    if spending::arweave_is_test(&s.arweave)
        && s.arweave != "arlocal"
        && let Some(sol) = sp.sol()
    {
        let credits_per_sol = spending::amount(&m.winc_per_sol) / 1e12;
        rows.push((
            "Turbo kredisinin SOL karşılığı".to_owned(),
            format!(
                "{} kredi = {} SOL ≈ {} USD; 1 SOL = {} kredi, {}; 1 SOL = {} USD, {}",
                sig_sep(spending::credits(&sp.totals.winc), 4, sep),
                sig_sep(sol, 4, sep),
                sig_sep(sol * m.sol_usd, 4, sep),
                grouped(credits_per_sol, 2, sep),
                spending::value_source_tr(m.winc_per_sol_source, &m.local_date),
                grouped(m.sol_usd, 2, sep),
                spending::source_tr(m.sol_source, &m.local_date)
            ),
        ));
    }
    rows
}

/// The result line (`result: VALID (7.6 s)`) of the independent verifier's full recount: the first run
/// after a command line with `--recount` (scripts/e2e prints each command), or else the first result.
pub fn verifier_result(text: &str) -> Option<&str> {
    fn result<'a>(mut lines: impl Iterator<Item = &'a str>) -> Option<&'a str> {
        lines
            .find_map(|l| l.strip_prefix("result: "))
            .map(str::trim)
    }
    let after = text
        .lines()
        .skip_while(|l| !(l.starts_with("e2e: verifier-cli") && l.contains("--recount")));
    result(after).or_else(|| result(text.lines()))
}

/// `summary.md`.
pub fn summary_md(i: &Inputs, files: &[String]) -> String {
    let s = &i.summary;
    let mut m = String::new();
    let _ = writeln!(
        m,
        "# Deney raporu: {} sahte seçmen, {}, {} + {}\n",
        md(s.voters as f64, 0),
        profile_name(i),
        s.eth,
        s.arweave
    );
    let mut line = Vec::new();
    if let Some(r) = &i.run {
        line.push(r.started_utc.clone());
        if let Some(model) = &r.hardware.device_model {
            line.push(model.clone());
        }
    }
    line.push(format!("oylama `{}`", s.election_id));
    let _ = writeln!(
        m,
        "{}\n\nTestler ve ölçümler sahte seçmenlerle yapılır; sistem gerçek seçmenler içindir.\n",
        line.join(" · ")
    );

    // The run and the device: what run.json says.
    let table = |m: &mut String, title: &str, rows: Vec<Row>| {
        let _ = writeln!(m, "## {title}\n\n| Alan | Değer |\n|---|---|");
        for (k, v) in rows {
            let _ = writeln!(m, "| {} | {} |", cell(&k), cell(&v));
        }
        m.push('\n');
    };
    table(&mut m, "Koşu ve cihaz", run_rows(i, '.'));

    // Checks.
    let passed = s.checks.iter().filter(|c| c.ok).count();
    let _ = writeln!(
        m,
        "## Son denetimler ({passed} / {} geçti)\n\n| Denetim | Durum | Ayrıntı |\n|---|---|---|",
        s.checks.len()
    );
    for c in &s.checks {
        let _ = writeln!(
            m,
            "| {} | {} | {} |",
            cell(&c.name),
            if c.ok {
                "✓ geçti"
            } else {
                "✗ başarısız"
            },
            cell(&c.detail)
        );
    }

    // Tally.
    m.push_str("\n## Sayım\n\n| Seçenek | Beklenen | İspatlanan |\n|---|---:|---:|\n");
    for (n, c) in s.choices.iter().enumerate() {
        let at = |v: &[u32]| v.get(n).map_or("–".into(), |x| md(f64::from(*x), 0));
        let _ = writeln!(
            m,
            "| {} | {} | {} |",
            cell(c),
            at(&s.expected_tally),
            at(&s.proven_tally)
        );
    }

    // Phases and durations.
    m.push_str("\n## Aşamalar\n\n| Aşama | Başlangıç (s) | Süre (s) |\n|---|---:|---:|\n");
    for p in &s.phases {
        let _ = writeln!(
            m,
            "| {} | {} | {} |",
            cell(&p.name),
            md(p.start_s, 1),
            md(p.end_s - p.start_s, 1)
        );
    }
    m.push_str("\n## Süreler (milisaniye)\n\n| Ölçüm | n | p50 | p90 | p95 | p99 | en kötü | ortalama |\n|---|---:|---:|---:|---:|---:|---:|---:|\n");
    for (stage, x) in stage_summaries(&i.timings) {
        let _ = writeln!(
            m,
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            stage.label_tr(),
            md(x.count as f64, 0),
            md(x.p50, 1),
            md(x.p90, 1),
            md(x.p95, 1),
            md(x.p99, 1),
            md(x.max, 1),
            md(x.mean, 1)
        );
    }

    // The worker's time, step by step.
    let steps = worker_step_rows(i, '.');
    if !steps.is_empty() {
        m.push_str("\n## İşçinin süresi, adım adım\n\n| İş | Adım | n | Ortalama (ms) | Toplam (s) | Pay (%) |\n|---|---|---:|---:|---:|---:|\n");
        for r in steps {
            let _ = writeln!(m, "| {} |", r.map(|c| cell(&c)).join(" | "));
        }
    }

    // Refusals.
    m.push_str("\n## Ret nedenleri\n\n| Ret | Sayı |\n|---|---:|\n");
    let refusals: Vec<_> = s
        .commitment_refusals
        .iter()
        .map(|(k, v)| (format!("taahhüt: {k}"), v))
        .chain(
            s.ballot_refusals
                .iter()
                .map(|(k, v)| (format!("oy: {k}"), v)),
        )
        .collect();
    if refusals.is_empty() {
        m.push_str("| yok | 0 |\n");
    }
    for (k, v) in refusals {
        let _ = writeln!(m, "| {} | {} |", cell(&k), md(*v as f64, 0));
    }

    // Sizes and the ballots' space (decimal units; exact bytes in sizes.csv and uploads.csv).
    let sized = |m: &mut String, title: &str, rows: Vec<Row>| {
        if rows.is_empty() {
            return;
        }
        let _ = writeln!(m, "\n## {title}\n\n| Ölçüm | Boyut |\n|---|---:|");
        for (k, v) in rows {
            let _ = writeln!(m, "| {} | {} |", cell(&k), cell(&v));
        }
    };
    sized(&mut m, "Boyutlar", size_rows(i, '.'));
    sized(&mut m, "Oyların kapladığı alan", ballot_space_rows(i, '.'));

    // Spending.
    if let Some(sp) = &i.spending {
        let r = &sp.rates;
        let test = spending::eth_is_test(&s.eth) || spending::arweave_is_test(&s.arweave);
        let unit = spending::eth_unit(&s.eth);
        let _ = writeln!(
            m,
            "\n## Ethereum harcaması, kaleme göre\n\n| Kalem | İşlem | Gas | Ücret ({unit}) | USD | Dahil edilme (ort.) |\n|---|---:|---:|---:|---:|---:|"
        );
        for row in eth_part_rows(sp, '.') {
            let _ = writeln!(m, "| {} |", row.map(|c| cell(&c)).join(" | "));
        }
        let _ = writeln!(
            m,
            "\n## Ethereum işlemleri\n\n| # | Tür | Gas | Gas fiyatı (gwei) | Ücret ({unit}) | USD |\n|---:|---|---:|---:|---:|---:|"
        );
        for (n, t) in sp.transactions.iter().enumerate() {
            let fee = spending::eth(&t.fee_wei);
            let _ = writeln!(
                m,
                "| {} | {} | {} | {} | {} | {} |",
                n + 1,
                cell(&t.kind),
                md(t.gas_used as f64, 0),
                sig(spending::amount(&t.gas_price_wei) / 1e9, 4),
                sig(fee, 4),
                sig(fee * r.eth_usd, 4)
            );
        }
        let _ = writeln!(
            m,
            "| | **toplam ({} işlem)** | **{}** | | **{}** | **{}** |",
            sp.totals.transactions,
            md(spending::amount(&sp.totals.gas), 0),
            sig(spending::eth(&sp.totals.fee_wei), 4),
            sig(spending::eth(&sp.totals.fee_wei) * r.eth_usd, 4)
        );
        m.push_str("\n## Arweave yüklemeleri\n\n| Öğe türü | Öğe | Yüklenen | Maliyeti kayıtsız | Boyut | Kredi | USD |\n|---|---:|---:|---:|---:|---:|---:|\n");
        for u in &sp.uploads {
            let c = spending::credits(&u.winc);
            let _ = writeln!(
                m,
                "| {} | {} | {} | {} | {} | {} | {} |",
                cell(&u.kind),
                md(u.items as f64, 0),
                md(u.uploaded as f64, 0),
                md(u.unrecorded as f64, 0),
                bytes(spending::amount(&u.bytes), '.'),
                sig(c, 4),
                sig(c * r.credit_usd, 4)
            );
        }
        let c = sp.costs(s.ballots_counted);
        let _ = writeln!(
            m,
            "\n## Maliyet{}\n\n| | {unit} | Turbo kredisi | USD (ETH) | USD (kredi) | USD |\n|---|---:|---:|---:|---:|---:|",
            if test {
                " (test ağı: gerçek para değil; USD ana ağ kuruyla, tahmin)"
            } else {
                ""
            }
        );
        let mut cost_row = |name: String, c: &Cost| {
            let _ = writeln!(
                m,
                "| {name} | {} | {} | {} | {} | {} |",
                sig(c.eth, 4),
                sig(c.credits, 4),
                sig(c.usd_eth, 4),
                sig(c.usd_credits, 4),
                sig(c.usd(), 4)
            );
        };
        cost_row("Toplam".into(), &c.total);
        if let Some(p) = &c.per_ballot {
            cost_row(
                format!("Sayılan oy başına ({} oy)", md(s.ballots_counted as f64, 0)),
                p,
            );
        }
        let _ = writeln!(m, "\nKurlar: {}.", rates_text(sp, '.'));
        let estimates = mainnet_rows(i, '.');
        if !estimates.is_empty() {
            m.push_str("\n## Ana ağdaki karşılığı (tahmin)\n\n| Ölçüm | Değer |\n|---|---|\n");
            for (k, v) in estimates {
                let _ = writeln!(m, "| {} | {} |", cell(&k), cell(&v));
            }
        }
        let notes = network_notes(i);
        if !notes.is_empty() {
            let _ = writeln!(m, "\n{}", notes.join(" "));
        }
    }

    // The independent verifier, when scripts/e2e ran it after the election (make bench).
    if let Some(v) = &i.verifier {
        let _ = writeln!(
            m,
            "\n## Bağımsız doğrulayıcı\n\n`verifier-cli`, bütün servisler durduktan sonra yalnızca Ethereum ve Arweave'den okuyarak, bütün katmanlar ve tam yeniden sayımla: **{}**. Çıktının tamamı `verifier.txt`'de.",
            verifier_result(v).unwrap_or("sonuç satırı yok")
        );
    }

    // The folder's files.
    m.push_str("\n## Dosyalar\n\n");
    for f in files {
        let _ = writeln!(m, "- `{f}`");
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_amounts() {
        assert_eq!(exact("1500000000000000", 18), "0.0015");
        assert_eq!(exact("2000000000000", 12), "2");
        assert_eq!(exact("0", 18), "0");
        assert_eq!(exact("x", 18), "");
        assert_eq!(sig(0.000_123_456, 3), "0,000123");
        assert_eq!(sig(1_234.4, 4), "1.234");
        assert_eq!(sig(0.0, 4), "0");
        assert_eq!(duration(12.34, '.'), "12,3 s");
        assert_eq!(duration(3108.3, '.'), "3.108 s (51 dk 48 s)");
        assert_eq!(duration(7_300.0, '.'), "7.300 s (2 sa 1 dk)");
    }

    #[test]
    fn csv_fields_are_quoted_when_needed() {
        assert_eq!(field("Aday 1"), "Aday 1");
        assert_eq!(field("a,b"), "\"a,b\"");
        assert_eq!(field("say \"x\""), "\"say \"\"x\"\"\"");
        assert_eq!(cell("a|b\nc"), "a\\|b c");
        assert_eq!(
            verifier_result("ok x\nresult: VALID (7.6 s)\nresult: NOT FULLY CHECKED (1 s)\n"),
            Some("VALID (7.6 s)")
        );
        // The recount's run, not the short one before it.
        let text = "e2e: verifier-cli --gateway x\nresult: VALID (7.2 s)\n\
                    e2e: verifier-cli --gateway x --all-layers --recount --receipt r\nok y\nresult: VALID (7.6 s)\n\
                    e2e: verifier-cli --gateway x\nresult: NOT FULLY CHECKED (7.4 s)\n";
        assert_eq!(verifier_result(text), Some("VALID (7.6 s)"));
    }
}
