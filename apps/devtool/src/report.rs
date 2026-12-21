// SPDX-License-Identifier: MIT OR Apache-2.0

//! The run's public files and the experiment report (task 7.3).
//!
//! **Inputs** ([`Inputs`]), written by `scenario full` into the run folder: `summary.json` (what the run
//! saw), `timings.csv` (stage, milliseconds), `run.json` (code, machine, profiles; runinfo.rs),
//! `spending.json` (what the election spent and the USD rates; spending.rs) and, after `make bench`,
//! `verifier.txt` (the independent verifier's output). Older run folders lack the last three; the report
//! leaves their parts out.
//!
//! **Outputs** ([`files`]), every one a function of the inputs alone, so the same folder always gives the
//! same bytes (`devtool report` twice gives identical files; a rerun of the same experiment gives the same
//! tables except the durations): the inputs themselves, `expected.json`, `summary.md`, CSV files (tables.rs),
//! one SVG file per chart under `charts/` (charts.rs) and `report.html`.
//!
//! `report.html` is one self-contained file (inline CSS and SVG; no script, no font or CDN request), so
//! it can be downloaded, archived next to a measurement and printed to PDF from the browser. Every chart
//! has a table with the same numbers. Colours: one hue for every single-series chart, status colours only
//! with an icon and a word, a light and a dark set chosen separately.
//!
//! **Folders.** The run folder (`data/devtool/runs/<election>/`, or `--out`) holds the inputs, the outputs and,
//! apart, the fake voters' secrets (`voters.json`). `devtool report <run folder>` writes the outputs into
//! `reports/<day>-<eth>-<arweave>-<N>oy-<bb4|bb8>/` (or `--out`); the day is the run's, from `run.json`.
//!
//! Nothing in these files identifies a voter: no secret, K, N_e, C_e, identity or address; timings are
//! (stage, milliseconds) only. The scenario scans every file for the fake voters' values before writing.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::charts::{self, esc, group_range, num};
use crate::runinfo::RunInfo;
use crate::scenario::RunSummary;
use crate::spending::{self, SpendingFile};
use crate::stats::Stage;
use crate::tables;

/// Everything a report is made from.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    pub summary: RunSummary,
    pub timings: Vec<(Stage, f64)>,
    pub run: Option<RunInfo>,
    pub spending: Option<SpendingFile>,
    /// The independent verifier's output after the run (`scripts/e2e --bench`).
    pub verifier: Option<String>,
}

/// The input files a report folder copies as they are (byte for byte, when read from a folder).
const INPUTS: [&str; 5] = [
    "summary.json",
    "timings.csv",
    "run.json",
    "spending.json",
    "verifier.txt",
];

/// The charts, by key: `tally`, `phases`, a stage's name, `gas`, `uploads` (inline SVG).
pub type Charts = BTreeMap<String, String>;

/// Reads a run folder's inputs. `summary.json` and `timings.csv` are required, the rest is optional.
pub fn read(dir: &Path) -> Result<Inputs, String> {
    let file = |name: &str| std::fs::read(dir.join(name)).map_err(|e| format!("{name}: {e}"));
    let optional = |name: &str| -> Result<Option<Vec<u8>>, String> {
        match std::fs::read(dir.join(name)) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{name}: {e}")),
        }
    };
    fn json<T: serde::de::DeserializeOwned>(name: &str) -> impl Fn(Vec<u8>) -> Result<T, String> {
        move |b| serde_json::from_slice(&b).map_err(|e| format!("{name}: {e}"))
    }
    let summary: RunSummary = json("summary.json")(file("summary.json")?)?;
    if summary.format != crate::scenario::SUMMARY_FORMAT {
        return Err(format!(
            "summary.json: format \"{}\", expected \"{}\"",
            summary.format,
            crate::scenario::SUMMARY_FORMAT
        ));
    }
    let timings = parse_timings(
        &String::from_utf8(file("timings.csv")?).map_err(|_| "timings.csv: not UTF-8")?,
    )?;
    let run: Option<RunInfo> = optional("run.json")?.map(json("run.json")).transpose()?;
    if let Some(r) = &run
        && r.format != crate::runinfo::RUN_FORMAT
    {
        return Err(format!("run.json: format \"{}\"", r.format));
    }
    let spending: Option<SpendingFile> = optional("spending.json")?
        .map(json("spending.json"))
        .transpose()?;
    if let Some(s) = &spending
        && s.format != spending::SPENDING_FORMAT
    {
        return Err(format!("spending.json: format \"{}\"", s.format));
    }
    let verifier = optional("verifier.txt")?
        .map(|b| String::from_utf8(b).map_err(|_| "verifier.txt: not UTF-8".to_owned()))
        .transpose()?;
    Ok(Inputs {
        summary,
        timings,
        run,
        spending,
        verifier,
    })
}

/// Every public file of a report, by path in the folder (`charts/…` for the charts), sorted by path.
/// `voters.json`, the fake voters' secrets, is never among them (the scenario writes it apart).
pub fn files(i: &Inputs) -> Result<Vec<(String, Vec<u8>)>, String> {
    let s = &i.summary;
    let json = |v: &dyn erased::Json| v.pretty();
    let mut out: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    out.insert("summary.json".into(), json(s)?);
    out.insert(
        "expected.json".into(),
        json(&serde_json::json!({
            "election_id": s.election_id,
            "choices": s.choices,
            "tally": s.expected_tally,
            "valid_ballots": s.expected_tally.iter().sum::<u32>(),
            "injections": s.injections,
        }))?,
    );
    out.insert("timings.csv".into(), timings_csv(&i.timings).into_bytes());
    if let Some(r) = &i.run {
        out.insert("run.json".into(), json(r)?);
    }
    if let Some(sp) = &i.spending {
        out.insert("spending.json".into(), json(sp)?);
    }
    if let Some(v) = &i.verifier {
        out.insert("verifier.txt".into(), v.clone().into_bytes());
    }
    for (name, text) in tables::csv_files(i) {
        out.insert(name, text.into_bytes());
    }
    let charts = charts(i);
    for (key, svg) in &charts {
        out.insert(
            format!("charts/{key}.svg"),
            charts::standalone(svg, &chart_title(key, i)).into_bytes(),
        );
    }
    out.insert("report.html".into(), html(i, &charts).into_bytes());
    // summary.md lists the folder's files, itself included.
    let mut names: Vec<String> = out.keys().cloned().collect();
    names.push("summary.md".into());
    names.sort();
    out.insert(
        "summary.md".into(),
        tables::summary_md(i, &names).into_bytes(),
    );
    Ok(out.into_iter().collect())
}

/// Pretty JSON of any serializable value, without a generic closure.
mod erased {
    pub trait Json {
        fn pretty(&self) -> Result<Vec<u8>, String>;
    }
    impl<T: serde::Serialize> Json for T {
        fn pretty(&self) -> Result<Vec<u8>, String> {
            let mut v = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
            v.push(b'\n');
            Ok(v)
        }
    }
}

/// Writes `files` into `dir` (and `dir/charts/`).
pub fn write_files(dir: &Path, files: &[(String, Vec<u8>)]) -> Result<(), String> {
    std::fs::create_dir_all(dir.join("charts")).map_err(|e| format!("{}: {e}", dir.display()))?;
    for (name, bytes) in files {
        std::fs::write(dir.join(name), bytes).map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(())
}

/// Writes every public file of the report into `dir`.
pub fn write_all(dir: &Path, i: &Inputs) -> Result<(), String> {
    write_files(dir, &files(i)?)
}

/// The public files (by name) that contain any of `needles`, compared case-insensitively. The scenario
/// passes every fake voter's s, K, N_e and C_e (hex), identity and password, and the loopback address:
/// none may appear in a file that leaves the machine.
pub fn leaks<'a>(files: &'a [(String, Vec<u8>)], needles: &[String]) -> Vec<&'a str> {
    files
        .iter()
        .filter(|(_, bytes)| {
            let text = String::from_utf8_lossy(bytes).to_lowercase();
            needles
                .iter()
                .any(|n| !n.is_empty() && text.contains(&n.to_lowercase()))
        })
        .map(|(name, _)| name.as_str())
        .collect()
}

/// `stage,ms` rows, sorted (stage, then duration): no order of events survives.
pub fn timings_csv(timings: &[(Stage, f64)]) -> String {
    let mut rows = timings.to_vec();
    rows.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut out = String::from("stage,ms\n");
    for (stage, ms) in rows {
        let _ = writeln!(out, "{},{ms:.3}", stage.as_str());
    }
    out
}

/// Reads `timings.csv` back.
pub fn parse_timings(text: &str) -> Result<Vec<(Stage, f64)>, String> {
    text.lines()
        .skip(1)
        .filter(|l| !l.is_empty())
        .map(|l| {
            let (stage, ms) = l.split_once(',').ok_or("timings.csv: bad row")?;
            Ok((
                Stage::from_name(stage).ok_or("timings.csv: unknown stage")?,
                ms.parse().map_err(|_| "timings.csv: bad number")?,
            ))
        })
        .collect()
}

/// The report folder's name: `<day>-<eth>-<arweave>-<N>oy-<bb4|bb8>` (task 7.3, with the proof profile
/// added so the two profiles' runs of one day do not share a folder). Needs `run.json` (the day).
pub fn folder_name(i: &Inputs) -> Result<String, String> {
    let run = i
        .run
        .as_ref()
        .ok_or("the run folder has no run.json (a run from before phase 12): give --out")?;
    let day = run
        .started_utc
        .get(..10)
        .filter(|d| d.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
        .ok_or("run.json: started_utc is not a date")?;
    let profile = if i.summary.proof_profile == "BabyBear⁸" {
        "bb8"
    } else {
        "bb4"
    };
    let safe = |p: &str| {
        p.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            .then(|| p.to_owned())
            .ok_or_else(|| format!("summary.json: profile name \"{p}\""))
    };
    Ok(format!(
        "{day}-{}-{}-{}oy-{profile}",
        safe(&i.summary.eth)?,
        safe(&i.summary.arweave)?,
        i.summary.voters
    ))
}

/// `devtool report <run folder> [--out DIR]`: the report of a run folder, in `out` or in
/// `reports/<folder_name>/` under `root`. An existing folder is replaced only when it holds the same
/// election's report (a rebuild); another election's report there is an error, never overwritten.
pub fn build(run_dir: &Path, out: Option<&Path>, root: &Path) -> Result<PathBuf, String> {
    let i = read(run_dir)?;
    let dir = match out {
        Some(o) => o.to_path_buf(),
        None => root.join("reports").join(folder_name(&i)?),
    };
    if let Ok(existing) = std::fs::read(dir.join("summary.json")) {
        let other: Option<RunSummary> = serde_json::from_slice(&existing).ok();
        if other.is_none_or(|o| o.election_id != i.summary.election_id) {
            return Err(format!(
                "{}: holds another run's report; give --out",
                dir.display()
            ));
        }
    }
    let mut public = files(&i)?;
    // The inputs are copied byte for byte, so a rebuild never changes them (a float read back and
    // written again could differ in its last digit).
    for (name, bytes) in &mut public {
        if INPUTS.contains(&name.as_str())
            && let Ok(raw) = std::fs::read(run_dir.join(name.as_str()))
        {
            *bytes = raw;
        }
    }
    write_files(&dir, &public)?;
    Ok(dir)
}

/// The charts of the report (inline SVG): the tally, the phases, one histogram per timed stage, the gas of
/// each transaction kind and the uploaded megabytes of each item kind.
pub fn charts(i: &Inputs) -> Charts {
    let s = &i.summary;
    let mut c = Charts::new();
    if !s.proven_tally.is_empty() {
        let proven: Vec<f64> = s.proven_tally.iter().map(|&v| f64::from(v)).collect();
        c.insert(
            "tally".into(),
            charts::bar_chart(
                &s.choices,
                &proven,
                "oy",
                0,
                "İspatlanan oylar, seçenek başına",
            ),
        );
    }
    if !s.phases.is_empty() {
        c.insert("phases".into(), charts::timeline(&s.phases, s.total_s));
    }
    for (stage, sum) in tables::stage_summaries(&i.timings) {
        let values: Vec<f64> = i
            .timings
            .iter()
            .filter(|t| t.0 == stage)
            .map(|t| t.1)
            .collect();
        c.insert(
            stage.as_str().into(),
            charts::histogram(&values, &sum, stage.label_tr()),
        );
    }
    if let Some(sp) = &i.spending {
        // Gas by transaction kind, in the order the kinds first appear.
        let mut kinds: Vec<(String, f64)> = Vec::new();
        for t in &sp.transactions {
            match kinds.iter_mut().find(|(k, _)| *k == t.kind) {
                Some((_, g)) => *g += t.gas_used as f64,
                None => kinds.push((t.kind.clone(), t.gas_used as f64)),
            }
        }
        if !kinds.is_empty() {
            let (labels, values): (Vec<String>, Vec<f64>) = kinds.into_iter().unzip();
            c.insert(
                "gas".into(),
                charts::bar_chart(&labels, &values, "gas", 0, "Gas, işlem türüne göre"),
            );
        }
        if !sp.uploads.is_empty() {
            let labels: Vec<String> = sp.uploads.iter().map(|u| u.kind.clone()).collect();
            let values: Vec<f64> = sp
                .uploads
                .iter()
                .map(|u| spending::amount(&u.bytes) / 1e6)
                .collect();
            c.insert(
                "uploads".into(),
                charts::bar_chart(
                    &labels,
                    &values,
                    "MB",
                    1,
                    "Arweave'e yüklenen megabayt, öğe türüne göre",
                ),
            );
        }
    }
    c
}

/// A chart file's title.
fn chart_title(key: &str, i: &Inputs) -> String {
    let base = match key {
        "tally" => "İspatlanan oylar, seçenek başına".to_owned(),
        "phases" => "Aşamalar, saniye".to_owned(),
        "gas" => "Gas, Ethereum işlem türüne göre".to_owned(),
        "uploads" => "Arweave'e yüklenen megabayt, öğe türüne göre".to_owned(),
        k => Stage::from_name(k).map_or(k.to_owned(), |s| format!("{}, milisaniye", s.label_tr())),
    };
    format!("{base} ({} sahte seçmen)", i.summary.voters)
}

/// The run.json rows of the machine table (nothing for a run from before phase 12).
fn run_rows(h: &mut String, i: &Inputs) {
    let Some(r) = &i.run else { return };
    let hw = &r.hardware;
    let yes = |b: bool| if b { "var" } else { "yok" };
    let gb = |x: Option<f64>| x.map_or("–".to_owned(), |g| num(g, 1));
    let rows = [
        (
            "İşlemci",
            esc(hw.cpu_model.as_deref().unwrap_or("bilinmiyor")),
        ),
        ("Mantıksal çekirdek", hw.logical_cores.to_string()),
        ("Bellek (GB)", gb(hw.memory_gb)),
        (
            "Makinenin en çok kullanılan belleği (GB; başta)",
            format!(
                "{} ({})",
                gb(r.memory.peak_used_gb),
                gb(r.memory.used_at_start_gb)
            ),
        ),
        (
            "AVX2 / AVX-512: işlemci",
            format!("{} / {}", yes(hw.cpu_avx2), yes(hw.cpu_avx512f)),
        ),
        (
            "AVX2 / AVX-512: derleme",
            format!("{} / {}", yes(hw.build_avx2), yes(hw.build_avx512f)),
        ),
        (
            "Konteyner",
            if r.in_container {
                "evet".into()
            } else {
                "hayır (makinede)".into()
            },
        ),
        (
            "Commit",
            r.git.commit.as_deref().map_or("–".into(), |c| {
                format!(
                    "{}{}",
                    esc(&c[..c.len().min(12)]),
                    if r.git.dirty == Some(true) {
                        " (değişiklikle)"
                    } else {
                        ""
                    }
                )
            }),
        ),
        ("Başlangıç (UTC)", esc(&r.started_utc)),
    ];
    for (k, v) in rows {
        let _ = write!(h, "<tr><td>{k}</td><td class=\"n\">{v}</td></tr>");
    }
}

/// The spending card: transactions, uploads, costs and the rates used.
fn spending_section(h: &mut String, i: &Inputs, charts: &Charts) {
    let Some(sp) = &i.spending else { return };
    let r = &sp.rates;
    let c = sp.costs(i.summary.ballots_counted);
    let _ = write!(
        h,
        "<section class=\"card\"><h2>Harcamalar</h2><p class=\"sub\">Oylamanın veritabanındaki kaydından. Kurlar: 1 ETH = {} USD ({}); 1 Turbo kredisi = {} USD ({}).{}</p>",
        num(r.eth_usd, 2),
        esc(&spending::source_tr(r.eth_source, &r.local_date)),
        num(r.credit_usd, 2),
        esc(&spending::source_tr(r.credit_source, &r.local_date)),
        if i.summary.eth == "anvil" || i.summary.arweave == "arlocal" {
            " Anvil'in gas fiyatı yapaydır, ArLocal ücret almaz: gerçek ağın maliyeti değildir."
        } else {
            ""
        }
    );
    h.push_str("<div class=\"tiles\">");
    let mut tile = |label: &str, value: String| {
        let _ = write!(
            h,
            "<div class=\"tile\"><div class=\"label\">{label}</div><div class=\"value\">{value}</div></div>"
        );
    };
    tile("Toplam USD", tables::sig(c.total.usd(), 4));
    if let Some(p) = &c.per_ballot {
        tile("Oy başına USD", tables::sig(p.usd(), 4));
        tile("Oy başına ETH", tables::sig(p.eth, 4));
        tile("Oy başına kredi", tables::sig(p.credits, 4));
    }
    h.push_str("</div>");
    let _ = write!(
        h,
        "<div class=\"grid2\"><div>{}</div><table><tr><th>#</th><th>Tür</th><th class=\"n\">Gas</th><th class=\"n\">Ücret (ETH)</th></tr>",
        charts.get("gas").map_or("", String::as_str)
    );
    for (n, t) in sp.transactions.iter().enumerate() {
        let _ = write!(
            h,
            "<tr><td>{}</td><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            n + 1,
            esc(&t.kind),
            num(t.gas_used as f64, 0),
            esc(&tables::sig(spending::eth(&t.fee_wei), 4))
        );
    }
    let _ = write!(
        h,
        "<tr><th></th><th>toplam</th><th class=\"n\">{}</th><th class=\"n\">{}</th></tr></table></div>",
        num(spending::amount(&sp.totals.gas), 0),
        esc(&tables::sig(spending::eth(&sp.totals.fee_wei), 4))
    );
    let _ = write!(
        h,
        "<div class=\"grid2\"><div>{}</div><table><tr><th>Öğe türü</th><th class=\"n\">Öğe</th><th class=\"n\">Bayt</th><th class=\"n\">Kredi</th></tr>",
        charts.get("uploads").map_or("", String::as_str)
    );
    for u in &sp.uploads {
        let _ = write!(
            h,
            "<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            esc(&u.kind),
            num(u.items as f64, 0),
            num(spending::amount(&u.bytes), 0),
            esc(&tables::sig(spending::credits(&u.winc), 4))
        );
    }
    h.push_str("</table></div></section>");
}

/// The page's styles. The colours are the reference data-visualization palette: one series hue
/// (`--series-1`), text inks that never take the series colour, a recessive grid and axis, and status
/// colours (good, critical) used only next to a ✓/✗ and a word. Dark mode has its own steps (chosen, not
/// inverted) and follows the reader's system setting. Tables use tabular figures so numbers line up.
const CSS: &str = r#"
.viz-root{color-scheme:light;--page:#f9f9f9;--surface-1:#ffffff;--text-primary:#191919;--text-secondary:#666666;
--series-1:#257de0;--grid:#e7e7e7;--axis:#c2c2c2;--border:rgba(11,11,11,.10);--good-text:#006c10;--good:#0aac23;--critical:#dc3c3d}
@media (prefers-color-scheme:dark){:root:where(:not([data-theme="light"])) .viz-root{color-scheme:dark;--page:#0b0b0b;
--surface-1:#191919;--text-primary:#efefef;--text-secondary:#9c9c9c;--series-1:#338ced;--grid:#303030;--axis:#474747;
--border:rgba(255,255,255,.10);--good-text:#53c556;--good:#0aac23;--critical:#dc3c3d}}
*{box-sizing:border-box}
body{margin:0}
.viz-root{background:var(--page);color:var(--text-primary);font:14px/1.45 system-ui,-apple-system,"Segoe UI",sans-serif;padding:24px}
main{max-width:1040px;margin:0 auto}
h1{font-size:22px;margin:0 0 4px}
h2{font-size:16px;margin:0 0 2px}
.sub{color:var(--text-secondary);margin:0 0 12px}
.card{background:var(--surface-1);border:1px solid var(--border);border-radius:8px;padding:16px 18px;margin:0 0 16px;break-inside:avoid}
.tiles{display:grid;grid-template-columns:repeat(auto-fit,minmax(180px,1fr));gap:12px;margin:0 0 16px}
.tile{background:var(--surface-1);border:1px solid var(--border);border-radius:8px;padding:12px 16px}
.tile .label{color:var(--text-secondary);font-size:13px}
.tile .value{font-size:26px;font-weight:600}
.grid2{display:grid;grid-template-columns:minmax(0,3fr) minmax(0,2fr);gap:16px;align-items:start}
@media (max-width:760px){.grid2{grid-template-columns:1fr}}
table{border-collapse:collapse;width:100%;font-variant-numeric:tabular-nums}
th,td{text-align:left;padding:4px 8px;border-bottom:1px solid var(--grid);vertical-align:top}
th{color:var(--text-secondary);font-weight:500}
td.n,th.n{text-align:right}
svg{display:block;max-width:100%;height:auto;overflow:visible}
svg text{fill:var(--text-secondary);font-size:12px}
svg .val{fill:var(--text-primary)}
.bar{fill:var(--series-1)}
.gridline{stroke:var(--grid);stroke-width:1}
.axis{stroke:var(--axis);stroke-width:1}
.ref{stroke:var(--text-secondary);stroke-width:1.5;stroke-dasharray:6 4}
.ok{color:var(--good-text)}
.bad{color:var(--critical)}
.dot{display:inline-block;width:10px;height:10px;border-radius:50%;margin-right:6px;vertical-align:-1px}
.dot.ok{background:var(--good)} .dot.bad{background:var(--critical)}
pre{white-space:pre-wrap;font-size:12px;color:var(--text-secondary);margin:0}
.hist{display:grid;grid-template-columns:repeat(auto-fit,minmax(400px,1fr));gap:16px}
@media print{.viz-root{background:#fff;padding:0}.card,.tile{border-color:#ddd}}
"#;

/// A check's status: a coloured dot, an icon and a word (never colour alone).
fn status(ok: bool) -> String {
    if ok {
        "<span class=\"dot ok\"></span><span class=\"ok\">✓ geçti</span>".into()
    } else {
        "<span class=\"dot bad\"></span><span class=\"bad\">✗ başarısız</span>".into()
    }
}

/// The report page, top to bottom: title and run line, four headline tiles, the end checks, the tally
/// (chart and expected-vs-proven table), the phase timeline, the duration histograms with their
/// percentile table, the injections and refusal codes, sizes/gas/machine, and verifier-cli's output.
pub fn html(i: &Inputs, charts: &Charts) -> String {
    let (s, timings) = (&i.summary, &i.timings);
    let passed = s.checks.iter().filter(|c| c.ok).count();
    let mut h = String::with_capacity(64 * 1024);
    let _ = write!(
        h,
        "<!DOCTYPE html><html lang=\"tr\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>devtool koşu raporu — {} seçmen</title><style>{CSS}</style></head><body class=\"viz-root\"><main>",
        s.voters
    );
    let _ = write!(
        h,
        "<h1>devtool koşu raporu</h1><p class=\"sub\">Oylama <code>{}</code> · ispat profili {} · {} sahte seçmen · Ethereum {} · Arweave {} · {} · \
         Testler ve ölçümler sahte seçmenlerle yapılır; sistem gerçek seçmenler içindir.</p>",
        esc(&s.election_id),
        // Runs from before the second profile were all BabyBear⁴ (their summary has no name).
        if s.proof_profile.is_empty() {
            "BabyBear⁴".to_owned()
        } else {
            esc(&s.proof_profile)
        },
        s.voters,
        esc(&s.eth),
        esc(&s.arweave),
        if s.direct {
            "doğrudan (aktarıcısız)"
        } else {
            "aktarıcı (OHTTP) üzerinden"
        }
    );
    let tile = |h: &mut String, label: &str, value: String| {
        let _ = write!(
            h,
            "<div class=\"tile\"><div class=\"label\">{label}</div><div class=\"value\">{value}</div></div>"
        );
    };
    h.push_str("<div class=\"tiles\">");
    tile(
        &mut h,
        "Denetimler",
        format!("{passed} / {}", s.checks.len()),
    );
    tile(&mut h, "Sayılan oy", num(s.ballots_counted as f64, 0));
    tile(
        &mut h,
        "Kabul edilen taahhüt",
        num(s.commitments_accepted as f64, 0),
    );
    tile(&mut h, "Toplam süre", format!("{} s", num(s.total_s, 0)));
    h.push_str("</div>");

    // Checks.
    h.push_str("<section class=\"card\"><h2>Son denetimler</h2><p class=\"sub\">Her biri bağımsız: ispatlar, zincir, Arweave, fişler.</p><table><tr><th>Denetim</th><th>Durum</th><th>Ayrıntı</th></tr>");
    for c in &s.checks {
        let _ = write!(
            h,
            "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
            esc(&c.name),
            status(c.ok),
            esc(&c.detail)
        );
    }
    h.push_str("</table></section>");

    // Tally.
    let _ = write!(
        h,
        "<section class=\"card\"><h2>Sayım</h2><p class=\"sub\">İspatlanan oylar, seçenek başına; tablo beklenenle karşılaştırır.</p><div class=\"grid2\"><div>{}</div><table><tr><th>Seçenek</th><th class=\"n\">Beklenen</th><th class=\"n\">İspatlanan</th><th>Eşit</th></tr>",
        charts
            .get("tally")
            .cloned()
            .unwrap_or_else(|| String::from("<p class=\"sub\">İspatlanan sonuç yok.</p>"))
    );
    for (i, name) in s.choices.iter().enumerate() {
        let e = s.expected_tally.get(i).copied();
        let p = s.proven_tally.get(i).copied();
        let _ = write!(
            h,
            "<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td>{}</td></tr>",
            esc(name),
            e.map_or("–".into(), |v| num(f64::from(v), 0)),
            p.map_or("–".into(), |v| num(f64::from(v), 0)),
            if e.is_some() && e == p { "✓" } else { "✗" }
        );
    }
    h.push_str("</table></div></section>");

    // Timeline.
    let _ = write!(
        h,
        "<section class=\"card\"><h2>Aşamalar</h2><p class=\"sub\">Koşunun başından saniye; çubuk aşamanın sürdüğü aralık.</p>{}<table><tr><th>Aşama</th><th class=\"n\">Başlangıç (s)</th><th class=\"n\">Süre (s)</th></tr>",
        charts.get("phases").map_or("", String::as_str)
    );
    for p in &s.phases {
        let _ = write!(
            h,
            "<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            esc(&p.name),
            num(p.start_s, 1),
            num(p.end_s - p.start_s, 1)
        );
    }
    h.push_str("</table></section>");

    // Histograms and percentiles.
    h.push_str("<section class=\"card\"><h2>Süre dağılımları</h2><p class=\"sub\">Milisaniye; kesikli çizgiler p50 ve p90.</p><div class=\"hist\">");
    let summaries = tables::stage_summaries(timings);
    for (stage, sum) in &summaries {
        let _ = write!(
            h,
            "<div><h2>{}</h2><p class=\"sub\">n = {}</p>{}</div>",
            stage.label_tr(),
            num(sum.count as f64, 0),
            charts.get(stage.as_str()).map_or("", String::as_str)
        );
    }
    h.push_str("</div><table><tr><th>Ölçüm</th><th class=\"n\">n</th><th class=\"n\">p50</th><th class=\"n\">p90</th><th class=\"n\">p95</th><th class=\"n\">p99</th><th class=\"n\">en büyük</th><th class=\"n\">ortalama</th></tr>");
    for (stage, x) in &summaries {
        let _ = write!(
            h,
            "<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            stage.label_tr(),
            num(x.count as f64, 0),
            num(x.p50, 1),
            num(x.p90, 1),
            num(x.p95, 1),
            num(x.p99, 1),
            num(x.max, 1),
            num(x.mean, 1)
        );
    }
    h.push_str("</table></section>");

    // Injections and refusals.
    h.push_str("<section class=\"card\"><h2>Enjeksiyonlar ve ret nedenleri</h2><div class=\"grid2\"><table><tr><th>Enjeksiyon</th><th class=\"n\">Seçmen</th></tr>");
    let names = [
        ("invalid", "Başka oy için ispat"),
        ("wrong_root", "Yanlış oylama kökü"),
        ("double", "İkinci oy (aynı N_e)"),
        ("race", "Aynı anda iki oy (aynı N_e)"),
        ("unsigned", "İmzasız taahhüt"),
    ];
    for (k, label) in names {
        let _ = write!(
            h,
            "<tr><td>{label}</td><td class=\"n\">{}</td></tr>",
            num(s.injections.get(k).copied().unwrap_or(0) as f64, 0)
        );
    }
    h.push_str("</table><table><tr><th>Gözlenen ret</th><th class=\"n\">Sayı</th></tr>");
    for (k, v) in s
        .commitment_refusals
        .iter()
        .map(|(k, v)| (format!("taahhüt: {k}"), v))
        .chain(
            s.ballot_refusals
                .iter()
                .map(|(k, v)| (format!("oy: {k}"), v)),
        )
    {
        let _ = write!(
            h,
            "<tr><td>{}</td><td class=\"n\">{}</td></tr>",
            esc(&k),
            num(*v as f64, 0)
        );
    }
    h.push_str("</table></div></section>");

    // Sizes, chain, machine.
    h.push_str("<section class=\"card\"><h2>Boyutlar, zincir ve makine</h2><table><tr><th>Ölçüm</th><th class=\"n\">Değer</th></tr>");
    let size_names = [
        ("permit_proof", "İzin ispatı (bayt)"),
        ("ballot_proof", "Oy ispatı (bayt)"),
        ("final_proof", "Son ispat, final.bin (bayt)"),
        ("aggregate_packet", "Zincirdeki paket (bayt)"),
        ("arweave_items", "Arweave mantıksal öğe sayısı"),
        ("arweave_bytes", "Arweave öğe baytları"),
    ];
    for (k, label) in size_names {
        if let Some(v) = s.sizes.get(k) {
            let _ = write!(
                h,
                "<tr><td>{label}</td><td class=\"n\">{}</td></tr>",
                esc(&group_range(v))
            );
        }
    }
    if let Some(c) = &s.chain {
        let _ = write!(
            h,
            "<tr><td>Zincir işlemleri (kurumun hesabı)</td><td class=\"n\">{}</td></tr><tr><td>Toplam gas</td><td class=\"n\">{}</td></tr>",
            num(c.transactions as f64, 0),
            num(c.gas as f64, 0)
        );
    }
    let m = &s.machine;
    let _ = write!(
        h,
        "<tr><td>Çekirdek</td><td class=\"n\">{}</td></tr><tr><td>Başlangıçta boş bellek (GB)</td><td class=\"n\">{}</td></tr>\
         <tr><td>Aynı anda ispat</td><td class=\"n\">{}</td></tr><tr><td>Aynı anda istek</td><td class=\"n\">{}</td></tr>\
         <tr><td>devtool tepe belleği (MiB)</td><td class=\"n\">{}</td></tr><tr><td>Ağaç derinliği / grup boyutu</td><td class=\"n\">{} / {}</td></tr>",
        m.cores,
        m.free_memory_gb.map_or("–".into(), |g| num(g, 1)),
        m.proof_concurrency,
        m.requests_in_flight,
        s.peak_rss_mib.map_or("–".into(), |x| num(x, 0)),
        s.tree_depth,
        // BabyBear⁸ aggregates nothing: no group size.
        if s.group_size == 0 {
            "–".to_owned()
        } else {
            s.group_size.to_string()
        }
    );

    run_rows(&mut h, i);
    h.push_str("</table></section>");
    spending_section(&mut h, i, charts);
    if let Some(v) = &i.verifier {
        let _ = write!(
            h,
            "<section class=\"card\"><h2>Bağımsız doğrulayıcı (servisler durduktan sonra)</h2><p class=\"sub\">{}</p><pre>{}</pre></section>",
            esc(tables::verifier_result(v).unwrap_or("sonuç satırı yok")),
            esc(v)
        );
    }
    if !s.verifier.is_empty() {
        let _ = write!(
            h,
            "<section class=\"card\"><h2>verifier-cli (imzadan önce)</h2><pre>{}</pre></section>",
            esc(&s.verifier.join("\n"))
        );
    }
    h.push_str("</main></body></html>\n");
    h
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::runinfo::{Git, Hardware, MemoryUse};
    use crate::scenario::{Check, PhaseSpan};

    /// An 8-voter BabyBear⁸ run with every input.
    pub(crate) fn sample() -> Inputs {
        let timings: Vec<(Stage, f64)> = (0..50)
            .map(|i| (Stage::BallotProof, 80.0 + f64::from(i % 7) * 3.0))
            .chain((0..50).map(|i| (Stage::Request, 5.0 + f64::from(i))))
            .collect();
        let mut s = RunSummary {
            format: crate::scenario::SUMMARY_FORMAT.into(),
            election_id: "ab".repeat(28),
            proof_profile: "BabyBear⁸".into(),
            voters: 8,
            eth: "anvil".into(),
            arweave: "arlocal".into(),
            choices: vec!["Aday 1".into(), "Aday, 2".into(), "Boş oy".into()],
            expected_tally: vec![3, 2, 2],
            proven_tally: vec![3, 2, 2],
            ballots_counted: 7,
            phases: vec![PhaseSpan {
                name: "oylar <&>".into(),
                start_s: 1.0,
                end_s: 9.5,
            }],
            checks: vec![Check {
                name: "sayım".into(),
                ok: true,
                detail: String::new(),
            }],
            total_s: 12.0,
            ..RunSummary::default()
        };
        s.sizes
            .insert("ballot_proof".into(), "117949–121213".into());
        s.ballot_refusals.insert("invalid_proof".into(), 1);
        s.injections.insert("invalid".into(), 1);
        let run = RunInfo {
            format: crate::runinfo::RUN_FORMAT.into(),
            started_utc: "2026-12-21T09:30:15Z".into(),
            git: Git {
                commit: Some("0123456789abcdef0123456789abcdef01234567".into()),
                dirty: Some(false),
            },
            hardware: Hardware {
                cpu_model: Some("Example CPU".into()),
                logical_cores: 16,
                memory_gb: Some(31.2),
                cpu_avx2: true,
                cpu_avx512f: true,
                build_avx2: true,
                build_avx512f: false,
                arch: "x86_64".into(),
                os: "linux".into(),
            },
            eth_profile: "anvil".into(),
            arweave_profile: "arlocal".into(),
            proof_profile: "BabyBear⁸".into(),
            voters: 8,
            randomness: crate::runinfo::RANDOMNESS.into(),
            memory: MemoryUse {
                used_at_start_gb: Some(4.0),
                peak_used_gb: Some(9.5),
            },
            ..RunInfo::default()
        };
        Inputs {
            summary: s,
            timings,
            run: Some(run),
            spending: Some(crate::spending::tests::sample()),
            verifier: Some("ok    manifest\nresult: VALID (0.4 s)\n".into()),
        }
    }

    fn file<'a>(files: &'a [(String, Vec<u8>)], name: &str) -> &'a str {
        let (_, b) = files.iter().find(|(n, _)| n == name).expect(name);
        std::str::from_utf8(b).unwrap()
    }

    /// A fresh, empty folder under the system's temporary folder.
    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("zkv-devtool-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_page_is_self_contained_and_escaped() {
        let i = sample();
        let page = html(&i, &charts(&i));
        assert!(page.starts_with("<!DOCTYPE html>"));
        assert!(
            !page.contains("<script") && !page.contains("http://") && !page.contains("https://")
        );
        assert!(page.contains("oylar &lt;&amp;&gt;"));
        assert!(page.contains("sahte seçmen"));
        assert!(page.contains("ispat profili BabyBear⁸"));
        // Every chart has its table: the tally, the phases, the percentiles, the spending.
        assert!(page.matches("<svg").count() >= 6);
        assert!(page.matches("<table").count() >= 7);
        assert!(page.contains("Example CPU") && page.contains("Harcamalar"));
        assert!(page.contains("VALID (0,4 s)") || page.contains("VALID (0.4 s)"));
    }

    #[test]
    fn every_file_of_the_report_is_there() {
        let f = files(&sample()).unwrap();
        let names: Vec<&str> = f.iter().map(|(n, _)| n.as_str()).collect();
        for want in [
            "summary.json",
            "expected.json",
            "timings.csv",
            "run.json",
            "spending.json",
            "verifier.txt",
            "summary.md",
            "report.html",
            "stages.csv",
            "phases.csv",
            "tally.csv",
            "refusals.csv",
            "injections.csv",
            "sizes.csv",
            "transactions.csv",
            "uploads.csv",
            "costs.csv",
            "rates.csv",
            "charts/tally.svg",
            "charts/phases.svg",
            "charts/ballot_proof.svg",
            "charts/request.svg",
            "charts/gas.svg",
            "charts/uploads.svg",
        ] {
            assert!(names.contains(&want), "{want}");
        }
        // No PNG (S12.1) and never the voters' secrets.
        assert!(
            !names
                .iter()
                .any(|n| n.ends_with(".png") || *n == "voters.json")
        );
        // A name with a comma is quoted; the stage table has p95.
        assert!(file(&f, "tally.csv").contains("\"Aday, 2\",2,2"));
        assert!(file(&f, "stages.csv").starts_with("stage,count,p50_ms,p90_ms,p95_ms,"));
        assert_eq!(
            file(&f, "costs.csv")
                .lines()
                .nth(1)
                .unwrap()
                .split(',')
                .next(),
            Some("total")
        );
        let md = file(&f, "summary.md");
        assert!(md.contains("| AVX2 / AVX-512 (derleme) | var / yok |"));
        assert!(md.contains("tahmin (yerel kur, 2026-12-20)"));
        assert!(md.contains("**VALID (0.4 s)**"));
        assert!(md.contains("- `charts/gas.svg`") && md.contains("- `summary.md`"));
    }

    #[test]
    fn the_same_inputs_give_the_same_bytes() {
        let i = sample();
        assert_eq!(files(&i).unwrap(), files(&i).unwrap());
        // Through the files: written, read back and built twice, byte for byte the same.
        let run = temp("run");
        write_all(&run, &i).unwrap();
        let root = temp("root");
        let a = build(&run, None, &root).unwrap();
        assert!(a.ends_with("reports/2026-12-21-anvil-arlocal-8oy-bb8"));
        let first: Vec<_> = files(&read(&a).unwrap()).unwrap();
        let again = build(&run, None, &root).unwrap();
        assert_eq!(a, again);
        for (name, bytes) in &first {
            assert_eq!(&std::fs::read(a.join(name)).unwrap(), bytes, "{name}");
        }
        // Another election's report in the way is never overwritten.
        let mut other = i.clone();
        other.summary.election_id = "cd".repeat(28);
        let run2 = temp("run2");
        write_all(&run2, &other).unwrap();
        assert!(
            build(&run2, None, &root)
                .unwrap_err()
                .contains("another run")
        );
        let _ = std::fs::remove_dir_all(&run);
        let _ = std::fs::remove_dir_all(&run2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_durations_change_between_two_runs_of_one_experiment() {
        let a = sample();
        let mut b = a.clone();
        for t in &mut b.timings {
            t.1 *= 1.7;
        }
        b.summary.total_s = 99.0;
        b.summary.phases[0].end_s = 30.0;
        let (fa, fb) = (files(&a).unwrap(), files(&b).unwrap());
        for name in [
            "tally.csv",
            "refusals.csv",
            "injections.csv",
            "sizes.csv",
            "transactions.csv",
            "uploads.csv",
            "costs.csv",
            "rates.csv",
            "expected.json",
            "charts/tally.svg",
            "charts/gas.svg",
        ] {
            assert_eq!(file(&fa, name), file(&fb, name), "{name}");
        }
        assert_ne!(file(&fa, "stages.csv"), file(&fb, "stages.csv"));
    }

    #[test]
    fn folder_names_need_the_run_day() {
        let mut i = sample();
        assert_eq!(folder_name(&i).unwrap(), "2026-12-21-anvil-arlocal-8oy-bb8");
        i.summary.proof_profile = "BabyBear⁴".into();
        i.summary.voters = 1024;
        assert_eq!(
            folder_name(&i).unwrap(),
            "2026-12-21-anvil-arlocal-1024oy-bb4"
        );
        i.summary.eth = "../x".into();
        assert!(folder_name(&i).is_err());
        i.run = None;
        assert!(folder_name(&i).unwrap_err().contains("--out"));
    }

    #[test]
    fn timings_round_trip_without_order() {
        let t = sample().timings;
        let csv = timings_csv(&t);
        assert!(csv.starts_with("stage,ms\n"));
        let back = parse_timings(&csv).unwrap();
        assert_eq!(back.len(), t.len());
        // Sorted by stage, then duration.
        assert!(
            back.windows(2)
                .all(|w| (w[0].0, w[0].1) <= (w[1].0, w[1].1))
        );
        assert!(parse_timings("stage,ms\nwho,1\n").is_err());
    }

    #[test]
    fn a_voter_value_in_a_public_file_is_found() {
        let i = sample();
        let public = files(&i).unwrap();
        let secret = "9f".repeat(32);
        assert!(leaks(&public, &[secret.clone(), "TEST-ab-1".into()]).is_empty());
        // The same value planted in a check's detail shows up, whatever its case.
        let mut planted = i.clone();
        planted.summary.checks[0].detail = secret.to_uppercase();
        let public = files(&planted).unwrap();
        assert_eq!(
            leaks(&public, &[secret]),
            vec!["report.html", "summary.json", "summary.md"]
        );
    }
}
