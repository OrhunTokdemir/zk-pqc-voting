// SPDX-License-Identifier: MIT OR Apache-2.0

//! The run's files: `summary.json`, `expected.json`, `timings.csv` and `report.html`.
//!
//! `report.html` is one self-contained file (inline CSS and SVG; no script, no font or CDN request), so
//! it can be downloaded, archived next to a measurement and printed to PDF from the browser. Every chart
//! has a table with the same numbers; hovering a mark shows its value (SVG `<title>`). Colours follow
//! the reference data-visualization palette: one hue for every single-series chart, status colours only
//! with an icon and a word, a light and a dark set chosen separately.
//!
//! Nothing in these files identifies a voter: no secret, K, N_e, C_e, identity or address; timings are
//! (stage, milliseconds) only.

use std::fmt::Write as _;
use std::path::Path;

use crate::scenario::RunSummary;
use crate::stats::{self, Stage};

/// The run folder's public files, by name: `summary.json`, `expected.json`, `timings.csv`, `report.html`
/// (`voters.json`, the fake voters' secrets, is written apart, by the scenario).
pub fn files(
    s: &RunSummary,
    timings: &[(Stage, f64)],
) -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    let expected = serde_json::json!({
        "election_id": s.election_id,
        "choices": s.choices,
        "tally": s.expected_tally,
        "valid_ballots": s.expected_tally.iter().sum::<u32>(),
        "injections": s.injections,
    });
    Ok(vec![
        (
            "summary.json",
            serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?,
        ),
        (
            "expected.json",
            serde_json::to_vec_pretty(&expected).map_err(|e| e.to_string())?,
        ),
        ("timings.csv", timings_csv(timings).into_bytes()),
        ("report.html", html(s, timings).into_bytes()),
    ])
}

/// Writes every public file of the run folder.
pub fn write_all(dir: &Path, s: &RunSummary, timings: &[(Stage, f64)]) -> Result<(), String> {
    for (name, bytes) in files(s, timings)? {
        std::fs::write(dir.join(name), bytes).map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(())
}

/// The public files (by name) that contain any of `needles`, compared case-insensitively. The scenario
/// passes every fake voter's s, K, N_e and C_e (hex), identity and password, and the loopback address:
/// none may appear in a file that leaves the machine.
pub fn leaks<'a>(files: &'a [(&'static str, Vec<u8>)], needles: &[String]) -> Vec<&'a str> {
    files
        .iter()
        .filter(|(_, bytes)| {
            let text = String::from_utf8_lossy(bytes).to_lowercase();
            needles
                .iter()
                .any(|n| !n.is_empty() && text.contains(&n.to_lowercase()))
        })
        .map(|(name, _)| *name)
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

/// `devtool report <dir>`: rebuilds `report.html` from the folder's summary and timings.
pub fn rebuild(dir: &Path) -> Result<(), String> {
    let s: RunSummary = serde_json::from_slice(
        &std::fs::read(dir.join("summary.json")).map_err(|e| format!("summary.json: {e}"))?,
    )
    .map_err(|e| format!("summary.json: {e}"))?;
    let t = parse_timings(
        &std::fs::read_to_string(dir.join("timings.csv"))
            .map_err(|e| format!("timings.csv: {e}"))?,
    )?;
    std::fs::write(dir.join("report.html"), html(&s, &t)).map_err(|e| format!("report.html: {e}"))
}

/// Escapes text for HTML (element content and attribute values).
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `1234.5` → `1 234,5` (Turkish grouping), `decimals` places.
fn num(x: f64, decimals: usize) -> String {
    let text = format!("{:.*}", decimals, x.abs());
    let (int, frac) = text.split_once('.').unwrap_or((&text, ""));
    let mut grouped = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push('\u{202f}');
        }
        grouped.push(ch);
    }
    let sign = if x < 0.0 { "−" } else { "" };
    if frac.is_empty() {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped},{frac}")
    }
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

/// A horizontal bar: square at the baseline (`x`), 4px rounded at the data end.
///
/// An SVG path: right along the top, a quarter-circle arc down the rounded end, back along the bottom.
/// A zero-width bar draws nothing (the value label still shows 0).
fn hbar(x: f64, y: f64, w: f64, h: f64) -> String {
    if w <= 0.0 {
        return String::new();
    }
    let r = 4f64.min(w).min(h / 2.0);
    format!(
        "M{x:.1},{y:.1}h{:.1}a{r},{r} 0 0 1 {r},{r}v{:.1}a{r},{r} 0 0 1 -{r},{r}h-{:.1}z",
        w - r,
        h - 2.0 * r,
        w - r
    )
}

/// A column: square at the baseline (`base`), 4px rounded at the top.
fn column(x: f64, base: f64, w: f64, h: f64) -> String {
    if h <= 0.0 || w <= 0.0 {
        return String::new();
    }
    let r = 4f64.min(h).min(w / 2.0);
    format!(
        "M{x:.1},{base:.1}v-{:.1}a{r},{r} 0 0 1 {r},-{r}h{:.1}a{r},{r} 0 0 1 {r},{r}v{:.1}z",
        h - r,
        w - 2.0 * r,
        h - r
    )
}

/// Rounded axis maximum and tick step for values up to `max`.
/// The step is a "nice" number (1, 2 or 5 × 10^k, stats.rs) so the gridlines fall on round values.
fn scale(max: f64, ticks: usize) -> (f64, f64) {
    let step = stats::nice_step((max.max(1e-9)) / ticks as f64);
    ((max / step).ceil().max(1.0) * step, step)
}

/// Horizontal bars with the value at the tip (one series).
fn bar_chart(labels: &[String], values: &[f64], unit: &str, decimals: usize, aria: &str) -> String {
    // Layout in SVG units, drawn at this width so the text keeps its size (it shrinks only on a narrower
    // screen): label column on the left, room for the value at the bar's tip on the right, 32 per row
    // with 18-high bars (thin marks).
    let (w, left, right, row, bar) = (640.0, 150.0, 70.0, 32.0, 18.0);
    let plot = w - left - right;
    let h = row * labels.len() as f64 + 24.0;
    // Vertical gridlines at round values, labelled below the plot.
    let max = values.iter().copied().fold(0.0, f64::max);
    let (top, step) = scale(max, 4);
    let mut svg = format!(
        "<svg width=\"{w}\" viewBox=\"0 0 {w} {h}\" role=\"img\" aria-label=\"{}\">",
        esc(aria)
    );
    let mut t = 0.0;
    while t <= top + 1e-9 {
        let x = left + plot * t / top;
        let _ = write!(
            svg,
            "<line class=\"gridline\" x1=\"{x:.1}\" x2=\"{x:.1}\" y1=\"0\" y2=\"{:.1}\"/><text x=\"{x:.1}\" y=\"{:.1}\" text-anchor=\"middle\">{}</text>",
            h - 20.0,
            h - 6.0,
            num(t, 0)
        );
        t += step;
    }
    for (i, (label, &v)) in labels.iter().zip(values).enumerate() {
        let y = i as f64 * row + (row - bar) / 2.0;
        let bw = plot * v / top;
        let _ = write!(
            svg,
            "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\" class=\"val\">{}</text><path class=\"bar\" d=\"{}\"><title>{}: {} {unit}</title></path><text x=\"{:.1}\" y=\"{:.1}\" class=\"val\">{}</text>",
            left - 8.0,
            y + bar / 2.0 + 4.0,
            esc(label),
            hbar(left, y, bw, bar),
            esc(label),
            num(v, decimals),
            left + bw + 6.0,
            y + bar / 2.0 + 4.0,
            num(v, decimals)
        );
    }
    let _ = write!(
        svg,
        "<line class=\"axis\" x1=\"{left}\" x2=\"{left}\" y1=\"0\" y2=\"{:.1}\"/></svg>",
        h - 20.0
    );
    svg
}

/// The run's phases on one time axis: each bar starts when its phase started.
fn timeline(s: &RunSummary) -> String {
    let (w, left, right, row, bar) = (640.0, 230.0, 60.0, 28.0, 16.0);
    let plot = w - left - right;
    let h = row * s.phases.len() as f64 + 24.0;
    let (top, step) = scale(s.total_s.max(1.0), 5);
    let mut svg = format!(
        "<svg width=\"{w}\" viewBox=\"0 0 {w} {h}\" role=\"img\" aria-label=\"Aşamaların zaman çizelgesi, saniye\">"
    );
    let mut t = 0.0;
    while t <= top + 1e-9 {
        let x = left + plot * t / top;
        let _ = write!(
            svg,
            "<line class=\"gridline\" x1=\"{x:.1}\" x2=\"{x:.1}\" y1=\"0\" y2=\"{:.1}\"/><text x=\"{x:.1}\" y=\"{:.1}\" text-anchor=\"middle\">{} s</text>",
            h - 20.0,
            h - 6.0,
            num(t, 0)
        );
        t += step;
    }
    for (i, p) in s.phases.iter().enumerate() {
        let y = i as f64 * row + (row - bar) / 2.0;
        let x0 = left + plot * p.start_s / top;
        let bw = (plot * (p.end_s - p.start_s) / top).max(2.0);
        let d = p.end_s - p.start_s;
        let _ = write!(
            svg,
            "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\" class=\"val\">{}</text><path class=\"bar\" d=\"{}\"><title>{}: {} s</title></path><text x=\"{:.1}\" y=\"{:.1}\" class=\"val\">{} s</text>",
            left - 8.0,
            y + bar / 2.0 + 4.0,
            esc(&p.name),
            hbar(x0, y, bw, bar),
            esc(&p.name),
            num(d, 1),
            x0 + bw + 6.0,
            y + bar / 2.0 + 4.0,
            num(d, 1)
        );
    }
    svg.push_str("</svg>");
    svg
}

/// Histogram of one stage (milliseconds) with p50 and p90 reference lines.
///
/// At most 24 bins of equal width (stats.rs); each column's tooltip gives its range and count. The
/// dashed lines mark the median and the 90th percentile, labelled on two rows so close values do not
/// overlap.
fn histogram(values: &[f64], summary: &stats::Summary, label: &str) -> String {
    let bins = stats::histogram(values, bin_count(values.len()));
    let (w, h, left, bottom, top_pad) = (420.0, 190.0, 40.0, 24.0, 16.0);
    let plot_w = w - left - 10.0;
    let plot_h = h - bottom - top_pad;
    let (lo, hi) = (bins[0].0, bins[bins.len() - 1].1);
    let max_count = bins.iter().map(|b| b.2).max().unwrap_or(1) as f64;
    let (ymax, ystep) = scale(max_count, 3);
    let x_of = |ms: f64| left + plot_w * (ms - lo) / (hi - lo);
    let base = top_pad + plot_h;
    let mut svg = format!(
        "<svg width=\"{w}\" viewBox=\"0 0 {w} {h}\" role=\"img\" aria-label=\"{}: histogram, milisaniye\">",
        esc(label)
    );
    let mut t = 0.0;
    while t <= ymax + 1e-9 {
        let y = base - plot_h * t / ymax;
        let _ = write!(
            svg,
            "<line class=\"gridline\" x1=\"{left}\" x2=\"{:.1}\" y1=\"{y:.1}\" y2=\"{y:.1}\"/><text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\">{}</text>",
            w - 10.0,
            left - 6.0,
            y + 4.0,
            num(t, 0)
        );
        t += ystep;
    }
    let slot = plot_w / bins.len() as f64;
    for (a, b, c) in &bins {
        let x = x_of(*a) + 1.0;
        let bh = plot_h * *c as f64 / ymax;
        let _ = write!(
            svg,
            "<path class=\"bar\" d=\"{}\"><title>{}–{} ms: {c}</title></path>",
            column(x, base, (slot - 2.0).clamp(1.0, 24.0), bh),
            num(*a, 1),
            num(*b, 1)
        );
    }
    let _ = write!(
        svg,
        "<line class=\"axis\" x1=\"{left}\" x2=\"{:.1}\" y1=\"{base:.1}\" y2=\"{base:.1}\"/>",
        w - 10.0
    );
    for (name, v) in [("p50", summary.p50), ("p90", summary.p90)] {
        let x = x_of(v);
        let _ = write!(
            svg,
            "<line class=\"ref\" x1=\"{x:.1}\" x2=\"{x:.1}\" y1=\"{top_pad}\" y2=\"{base:.1}\"><title>{name}: {} ms</title></line><text x=\"{:.1}\" y=\"{:.1}\">{name} {}</text>",
            num(v, 1),
            x + 3.0,
            // The two labels on separate lines, so close percentiles do not overlap.
            if name == "p50" {
                top_pad - 4.0
            } else {
                top_pad + 10.0
            },
            num(v, 0)
        );
    }
    for (x, v) in [(left, lo), (w - 10.0, hi)] {
        let _ = write!(
            svg,
            "<text x=\"{x:.1}\" y=\"{:.1}\" text-anchor=\"{}\">{} ms</text>",
            h - 6.0,
            if x == left { "start" } else { "end" },
            num(v, 0)
        );
    }
    svg.push_str("</svg>");
    svg
}

/// A size as stored in the summary ("1250464" or "117949–121213"), with grouped digits; anything that
/// is not a number is kept as it is.
fn group_range(v: &str) -> String {
    v.split('–')
        .map(|part| part.parse::<f64>().map_or(part.to_owned(), |x| num(x, 0)))
        .collect::<Vec<_>>()
        .join("–")
}

/// Bins for `n` values: about 2·∛n (the Rice rule), from 4 to 24. Few values get few, wide bins (8 → 4),
/// a 1,024-voter run about 20.
fn bin_count(n: usize) -> usize {
    ((2.0 * (n as f64).cbrt()).ceil() as usize).clamp(4, 24)
}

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
pub fn html(s: &RunSummary, timings: &[(Stage, f64)]) -> String {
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
    let proven: Vec<f64> = s.proven_tally.iter().map(|&v| f64::from(v)).collect();
    let _ = write!(
        h,
        "<section class=\"card\"><h2>Sayım</h2><p class=\"sub\">İspatlanan oylar, seçenek başına; tablo beklenenle karşılaştırır.</p><div class=\"grid2\"><div>{}</div><table><tr><th>Seçenek</th><th class=\"n\">Beklenen</th><th class=\"n\">İspatlanan</th><th>Eşit</th></tr>",
        if proven.is_empty() {
            String::from("<p class=\"sub\">İspatlanan sonuç yok.</p>")
        } else {
            bar_chart(
                &s.choices,
                &proven,
                "oy",
                0,
                "İspatlanan oylar, seçenek başına",
            )
        }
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
        timeline(s)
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
    for stage in Stage::ALL {
        let values: Vec<f64> = timings
            .iter()
            .filter(|t| t.0 == stage)
            .map(|t| t.1)
            .collect();
        if let Some(sum) = stats::summarize(&values) {
            let _ = write!(
                h,
                "<div><h2>{}</h2><p class=\"sub\">n = {}</p>{}</div>",
                stage.label_tr(),
                num(sum.count as f64, 0),
                histogram(&values, &sum, stage.label_tr())
            );
        }
    }
    h.push_str("</div><table><tr><th>Ölçüm</th><th class=\"n\">n</th><th class=\"n\">p50</th><th class=\"n\">p90</th><th class=\"n\">p99</th><th class=\"n\">en büyük</th><th class=\"n\">ortalama</th></tr>");
    for stage in Stage::ALL {
        if let Some(x) = s.stages.get(stage.as_str()) {
            let _ = write!(
                h,
                "<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
                stage.label_tr(),
                num(x.count as f64, 0),
                num(x.p50, 1),
                num(x.p90, 1),
                num(x.p99, 1),
                num(x.max, 1),
                num(x.mean, 1)
            );
        }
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
         <tr><td>devtool tepe belleği (MiB)</td><td class=\"n\">{}</td></tr><tr><td>Ağaç derinliği / grup boyutu</td><td class=\"n\">{} / {}</td></tr></table></section>",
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
mod tests {
    use super::*;
    use crate::scenario::{Check, PhaseSpan};

    fn sample() -> (RunSummary, Vec<(Stage, f64)>) {
        let timings: Vec<(Stage, f64)> = (0..50)
            .map(|i| (Stage::BallotProof, 80.0 + f64::from(i % 7) * 3.0))
            .chain((0..50).map(|i| (Stage::Request, 5.0 + f64::from(i))))
            .collect();
        let mut s = RunSummary {
            election_id: "ab".repeat(28),
            proof_profile: "BabyBear⁸".into(),
            voters: 8,
            choices: vec!["Aday 1".into(), "Aday 2".into(), "Boş oy".into()],
            expected_tally: vec![3, 2, 2],
            proven_tally: vec![3, 2, 2],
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
        for stage in Stage::ALL {
            let v: Vec<f64> = timings
                .iter()
                .filter(|t| t.0 == stage)
                .map(|t| t.1)
                .collect();
            if let Some(x) = stats::summarize(&v) {
                s.stages.insert(stage.as_str().into(), x);
            }
        }
        (s, timings)
    }

    #[test]
    fn the_page_is_self_contained_and_escaped() {
        let (s, t) = sample();
        let page = html(&s, &t);
        assert!(page.starts_with("<!DOCTYPE html>"));
        assert!(
            !page.contains("<script") && !page.contains("http://") && !page.contains("https://")
        );
        assert!(page.contains("oylar &lt;&amp;&gt;"));
        assert!(page.contains("sahte seçmen"));
        assert!(page.contains("ispat profili BabyBear⁸"));
        // Every chart has its table: the tally, the phases, the percentiles.
        assert!(page.matches("<svg").count() >= 4);
        assert!(page.matches("<table").count() >= 5);
    }

    #[test]
    fn timings_round_trip_without_order() {
        let (_, t) = sample();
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
        let (s, t) = sample();
        let public = files(&s, &t).unwrap();
        assert_eq!(public.len(), 4);
        let secret = "9f".repeat(32);
        assert!(leaks(&public, &[secret.clone(), "TEST-ab-1".into()]).is_empty());
        // The same value planted in a check's detail shows up, whatever its case.
        let mut planted = s.clone();
        planted.checks[0].detail = secret.to_uppercase();
        let public = files(&planted, &t).unwrap();
        assert_eq!(
            leaks(&public, &[secret]),
            vec!["summary.json", "report.html"]
        );
    }

    #[test]
    fn numbers_are_grouped_the_turkish_way() {
        assert_eq!(num(1234.5, 1), "1\u{202f}234,5");
        assert_eq!(num(12.0, 0), "12");
        assert_eq!(num(-3.25, 2), "−3,25");
        assert_eq!(
            group_range("117949–121213"),
            "117\u{202f}949–121\u{202f}213"
        );
        assert_eq!(group_range("12"), "12");
    }
}
