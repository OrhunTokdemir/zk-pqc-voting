// SPDX-License-Identifier: MIT OR Apache-2.0

//! The report's charts as SVG: horizontal bars, the phases' timeline and duration histograms.
//!
//! Each chart is drawn once and used twice: inline in `report.html`, where the page's CSS colours it
//! (light and dark), and as a file of its own under `charts/` ([`standalone`]), with the light colours
//! written into the file so it opens anywhere and goes into a written report as it is (docs/decisions.md,
//! S12.1: separate SVG files, no PNG). Colours follow the reference data-visualization palette: one hue
//! for every single-series chart, a recessive grid and axis. Every chart has a table with the same
//! numbers in the report; hovering a mark shows its value (SVG `<title>`).

use std::fmt::Write as _;

use crate::scenario::PhaseSpan;
use crate::stats;

/// Escapes text for HTML and SVG (element content and attribute values).
pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `1234.5` → `1 234,5` (Turkish grouping with a narrow space), `decimals` places.
pub fn num(x: f64, decimals: usize) -> String {
    grouped(x, decimals, '\u{202f}')
}

/// `x` with `decimals` places, a decimal comma and `sep` between groups of three digits.
pub fn grouped(x: f64, decimals: usize, sep: char) -> String {
    let text = format!("{:.*}", decimals, x.abs());
    let (int, frac) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(ch);
    }
    // A value that rounds to zero has no sign.
    let sign = if x < 0.0 && text.chars().any(|c| ('1'..='9').contains(&c)) {
        "−"
    } else {
        ""
    };
    if frac.is_empty() {
        format!("{sign}{out}")
    } else {
        format!("{sign}{out},{frac}")
    }
}

/// The styles a chart file carries ([`standalone`]): the light set of `report.html`'s colours, written out.
const FILE_CSS: &str = "text{font:12px system-ui,-apple-system,\"Segoe UI\",sans-serif;fill:#666666}\
.val{fill:#191919}.bar{fill:#257de0}.gridline{stroke:#e7e7e7;stroke-width:1}.axis{stroke:#c2c2c2;stroke-width:1}\
.ref{stroke:#666666;stroke-width:1.5;stroke-dasharray:6 4}";

/// A chart as a file of its own: the SVG namespace, a title, the colours and a white background.
pub fn standalone(svg: &str, title: &str) -> String {
    let body = svg.strip_prefix("<svg").unwrap_or(svg);
    // The background rectangle goes first, behind every mark.
    let (open, rest) = body.split_once('>').unwrap_or((body, ""));
    // A file has no stylesheet to size it: its height is the view box's.
    let height = open
        .split_once("viewBox=\"")
        .and_then(|(_, v)| v.split('"').next())
        .and_then(|v| v.split(' ').nth(3))
        .map_or(String::new(), |h| format!(" height=\"{h}\""));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"{height}{open}><title>{}</title><style>{FILE_CSS}</style><rect x=\"-100%\" y=\"-100%\" width=\"300%\" height=\"300%\" fill=\"#ffffff\"/>{rest}\n",
        esc(title)
    )
}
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
pub fn bar_chart(
    labels: &[String],
    values: &[f64],
    unit: &str,
    decimals: usize,
    aria: &str,
) -> String {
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
pub fn timeline(phases: &[PhaseSpan], total_s: f64) -> String {
    let (w, left, right, row, bar) = (640.0, 230.0, 60.0, 28.0, 16.0);
    let plot = w - left - right;
    let h = row * phases.len() as f64 + 24.0;
    let (top, step) = scale(total_s.max(1.0), 5);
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
    for (i, p) in phases.iter().enumerate() {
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
pub fn histogram(values: &[f64], summary: &stats::Summary, label: &str) -> String {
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

/// A size in decimal units (docs/METRICS.md: 1 kB = 1,000 B): `512 B`, `117,9 kB`, `125,0 MB`, `1,25 GB`
/// (one decimal; two in GB), `sep` between digit groups. The exact bytes stay in the CSV files.
pub fn bytes(x: f64, sep: char) -> String {
    let (value, unit, decimals) = scale_bytes(x, x);
    format!("{} {unit}", grouped(value, decimals, sep))
}

/// The unit for sizes up to `max`, and `x` in it.
fn scale_bytes(x: f64, max: f64) -> (f64, &'static str, usize) {
    match max.abs() {
        m if m < 1e3 => (x, "B", 0),
        m if m < 1e6 => (x / 1e3, "kB", 1),
        m if m < 1e9 => (x / 1e6, "MB", 1),
        _ => (x / 1e9, "GB", 2),
    }
}

/// A size as stored in the summary (`1250464`, or `117949–121213` for smallest–largest) in decimal units,
/// one unit for both ends (`117,9–121,2 kB`); anything that is not a number is kept as it is.
pub fn bytes_range(v: &str, sep: char) -> String {
    let parts: Vec<Option<f64>> = v.split('–').map(|p| p.trim().parse().ok()).collect();
    if parts.iter().any(Option::is_none) {
        return v.to_owned();
    }
    let values: Vec<f64> = parts.into_iter().flatten().collect();
    let max = values.iter().copied().fold(0.0, f64::max);
    let unit = scale_bytes(max, max).1;
    let text: Vec<String> = values
        .iter()
        .map(|&x| {
            let (value, _, decimals) = scale_bytes(x, max);
            grouped(value, decimals, sep)
        })
        .collect();
    format!("{} {unit}", text.join("–"))
}

/// Bins for `n` values: about 2·∛n (the Rice rule), from 4 to 24. Few values get few, wide bins (8 → 4),
/// a 1,024-voter run about 20.
fn bin_count(n: usize) -> usize {
    ((2.0 * (n as f64).cbrt()).ceil() as usize).clamp(4, 24)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_grouped_the_turkish_way() {
        assert_eq!(num(1234.5, 1), "1\u{202f}234,5");
        assert_eq!(num(12.0, 0), "12");
        assert_eq!(num(-3.25, 2), "−3,25");
        assert_eq!(num(-0.0001, 2), "0,00");
        assert_eq!(grouped(80_012_345.0, 0, '.'), "80.012.345");
    }

    #[test]
    fn sizes_are_shown_in_decimal_units() {
        assert_eq!(bytes(512.0, '.'), "512 B");
        assert_eq!(bytes(117_949.0, '.'), "117,9 kB");
        assert_eq!(bytes(125_029_228.0, '.'), "125,0 MB");
        assert_eq!(bytes(1_250_000_000.0, '.'), "1,25 GB");
        assert_eq!(bytes_range("117949–121213", '.'), "117,9–121,2 kB");
        // One unit for both ends, the larger one's.
        assert_eq!(bytes_range("900–1200", '.'), "0,9–1,2 kB");
        assert_eq!(bytes_range("368612", '.'), "368,6 kB");
        assert_eq!(bytes_range("yok", '.'), "yok");
    }

    #[test]
    fn a_chart_file_stands_on_its_own() {
        let svg = bar_chart(
            &["a <b>".to_owned(), "c".to_owned()],
            &[3.0, 5.0],
            "oy",
            0,
            "test",
        );
        let file = standalone(&svg, "Sayım & sonuç");
        assert!(file.starts_with("<?xml"));
        assert!(file.contains("<svg xmlns=\"http://www.w3.org/2000/svg\" height=\"88\" width="));
        assert!(file.contains("<title>Sayım &amp; sonuç</title>"));
        // Colours written out: the page's CSS variables are not there in a file of its own.
        assert!(!file.contains("var(--"));
        assert!(file.contains("a &lt;b&gt;"));
        assert_eq!(file.matches("<svg").count(), 1);
        assert!(file.trim_end().ends_with("</svg>"));
    }
}
