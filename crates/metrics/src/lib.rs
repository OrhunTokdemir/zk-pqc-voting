// SPDX-License-Identifier: MIT OR Apache-2.0

//! Live metrics of the services, in the Prometheus text format (docs/METRICS.md, "Canlı metrikler").
//!
//! Written by hand instead of with a metrics library: the format is a few lines of text per series, and
//! owning it lets the privacy rules of the project be enforced here, in one place
//! (docs/decisions.md, "Faz 12"):
//!
//! - **Label values are `&'static str`.** A value written into the program text cannot be a voter's N_e,
//!   C_e, K, an address or a user agent: those exist only at run time. The one run-time label, an HTTP
//!   route, is taken from the router's *template* (`/v1/elections/{election_id}`), never from the
//!   request's path, and is interned through [`intern`], which refuses anything that looks like data.
//! - **No per-request record.** Only counters, gauges and histograms with fixed buckets; nothing keeps
//!   the time or order of single requests.
//! - [`check_private`] is what the tests run on a whole scrape: no label value may hold a long hex run, an
//!   IP address or an `@`.
//!
//! The model is Prometheus's: a *family* (one metric name, one kind, fixed label names) holds *series*,
//! one per combination of label values. Families are registered once in the process-wide [`global`]
//! registry; a service usually declares them as `LazyLock` statics and forces them at start, so that
//! families without labels show their zero before anything happened. Values that already live elsewhere
//! (the services' own atomic counters, the process's memory) are read at scrape time by a [`Collector`].

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, OnceLock};

/// Upper bounds (seconds) for durations from a millisecond request to a half-hour aggregation.
pub const SECONDS: &[f64] = &[
    0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0,
    120.0, 300.0, 600.0, 1800.0, 3600.0,
];

/// Upper bounds (bytes) for sizes from a small request to a large proof or upload.
pub const BYTES: &[f64] = &[
    1_024.0,
    4_096.0,
    16_384.0,
    65_536.0,
    131_072.0,
    262_144.0,
    524_288.0,
    1_048_576.0,
    4_194_304.0,
    16_777_216.0,
    67_108_864.0,
];

/// Upper bounds for gas used by one Ethereum transaction (up to the 60 M block limit).
pub const GAS: &[f64] = &[
    50_000.0,
    100_000.0,
    250_000.0,
    500_000.0,
    1_000_000.0,
    2_500_000.0,
    5_000_000.0,
    10_000_000.0,
    20_000_000.0,
    40_000_000.0,
    60_000_000.0,
];

/// The kind of a family, as the `# TYPE` line names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Counter,
    Gauge,
    Histogram,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Counter => "counter",
            Self::Gauge => "gauge",
            Self::Histogram => "histogram",
        }
    }
}

/// One series' state. Counters and gauges keep an `f64` (Prometheus's own number type): a fee in wei can
/// pass `u64::MAX`, and exactness is the database's job, not the metrics'.
#[derive(Clone, Debug)]
enum Value {
    Number(f64),
    Histogram {
        /// Observations at or below each bound (not cumulative here; summed when written).
        counts: Vec<u64>,
        sum: f64,
        count: u64,
    },
}

/// A registered family: its description and its series by label values.
struct Family {
    name: &'static str,
    help: &'static str,
    kind: Kind,
    labels: &'static [&'static str],
    buckets: &'static [f64],
    series: Mutex<BTreeMap<Vec<&'static str>, Value>>,
}

impl Family {
    /// Runs `f` on the series of `values`, creating it at zero. A wrong number of label values is a
    /// programming error: it is reported in debug builds and the observation is dropped in release.
    fn with(&self, values: &[&'static str], f: impl FnOnce(&mut Value)) {
        if values.len() != self.labels.len() {
            debug_assert!(
                false,
                "{}: {} label values for {:?}",
                self.name,
                values.len(),
                self.labels
            );
            return;
        }
        let values: Vec<&'static str> = values.iter().map(|v| checked_value(v)).collect();
        // A panic while the lock was held leaves plain numbers behind; they are still usable.
        let mut series = self.series.lock().unwrap_or_else(|e| e.into_inner());
        let value = series.entry(values).or_insert_with(|| match self.kind {
            Kind::Histogram => Value::Histogram {
                counts: vec![0; self.buckets.len()],
                sum: 0.0,
                count: 0,
            },
            _ => Value::Number(0.0),
        });
        f(value);
    }
}

/// A counter family: a number that only goes up (requests, bytes, wei).
#[derive(Clone)]
pub struct Counter(Arc<Family>);

impl Counter {
    /// Adds 1 to the series of `labels` (one value per label name, in order).
    pub fn inc(&self, labels: &[&'static str]) {
        self.add(labels, 1.0);
    }

    /// Adds `by` (negative or not-a-number amounts are ignored: a counter never goes down).
    pub fn add(&self, labels: &[&'static str], by: f64) {
        if by.is_nan() || by < 0.0 {
            return;
        }
        self.0.with(labels, |v| {
            if let Value::Number(n) = v {
                *n += by;
            }
        });
    }
}

/// A gauge family: a number that is set (queue depth, balance, memory).
#[derive(Clone)]
pub struct Gauge(Arc<Family>);

impl Gauge {
    pub fn set(&self, labels: &[&'static str], to: f64) {
        self.0.with(labels, |v| {
            if let Value::Number(n) = v {
                *n = to;
            }
        });
    }
}

/// A histogram family with fixed bucket bounds.
#[derive(Clone)]
pub struct Histogram(Arc<Family>);

impl Histogram {
    /// Counts one observation. Not-a-number is ignored.
    pub fn observe(&self, labels: &[&'static str], x: f64) {
        if x.is_nan() {
            return;
        }
        let buckets = self.0.buckets;
        self.0.with(labels, |v| {
            if let Value::Histogram { counts, sum, count } = v {
                // The first bound at or above x; above every bound, only `+Inf` (the count) holds it.
                if let Some(i) = buckets.iter().position(|b| x <= *b) {
                    counts[i] += 1;
                }
                *sum += x;
                *count += 1;
            }
        });
    }

    /// Times `f` and observes its duration in seconds.
    pub fn time<T>(&self, labels: &[&'static str], f: impl FnOnce() -> T) -> T {
        let started = std::time::Instant::now();
        let out = f();
        self.observe(labels, started.elapsed().as_secs_f64());
        out
    }
}

/// Reads values that live elsewhere at scrape time, and writes them through the [`Encoder`].
pub type Collector = Box<dyn Fn(&mut Encoder) + Send + Sync>;

/// The metrics of one process.
#[derive(Default)]
pub struct Registry {
    families: Mutex<Vec<Arc<Family>>>,
    collectors: Mutex<Vec<Collector>>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    fn register(
        &self,
        name: &'static str,
        help: &'static str,
        kind: Kind,
        labels: &'static [&'static str],
        buckets: &'static [f64],
    ) -> Arc<Family> {
        assert!(valid_name(name), "metric name {name:?}");
        for l in labels {
            assert!(valid_name(l) && *l != "le", "label name {l:?} of {name}");
        }
        assert!(
            buckets.windows(2).all(|w| w[0] < w[1]),
            "{name}: buckets must increase"
        );
        let mut families = self.families.lock().unwrap_or_else(|e| e.into_inner());
        // Registering the same name twice returns the first family (two statics for one metric), as long
        // as it is the same metric.
        if let Some(f) = families.iter().find(|f| f.name == name) {
            assert!(
                f.kind == kind && f.labels == labels,
                "metric {name} registered twice with different shapes"
            );
            return f.clone();
        }
        let family = Arc::new(Family {
            name,
            help,
            kind,
            labels,
            buckets,
            series: Mutex::new(BTreeMap::new()),
        });
        families.push(family.clone());
        family
    }

    pub fn counter(
        &self,
        name: &'static str,
        help: &'static str,
        labels: &'static [&'static str],
    ) -> Counter {
        Counter(self.register(name, help, Kind::Counter, labels, &[]))
    }

    pub fn gauge(
        &self,
        name: &'static str,
        help: &'static str,
        labels: &'static [&'static str],
    ) -> Gauge {
        Gauge(self.register(name, help, Kind::Gauge, labels, &[]))
    }

    pub fn histogram(
        &self,
        name: &'static str,
        help: &'static str,
        labels: &'static [&'static str],
        buckets: &'static [f64],
    ) -> Histogram {
        assert!(!buckets.is_empty(), "{name}: a histogram needs buckets");
        Histogram(self.register(name, help, Kind::Histogram, labels, buckets))
    }

    /// Adds a collector, run at every scrape after the registered families.
    pub fn collect(&self, collector: Collector) {
        self.collectors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(collector);
    }

    /// The whole exposition: the registered families sorted by name, then the collectors' families.
    pub fn render(&self) -> String {
        let mut enc = Encoder::default();
        let mut families = self
            .families
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        families.sort_by_key(|f| f.name);
        for f in &families {
            let series = f.series.lock().unwrap_or_else(|e| e.into_inner()).clone();
            // A family with labels and no series yet writes nothing (an empty family is not useful).
            if series.is_empty() && !f.labels.is_empty() {
                continue;
            }
            enc.header(f.name, f.help, f.kind);
            if series.is_empty() {
                // No labels: its zero, so dashboards see the metric from the start.
                match f.kind {
                    Kind::Histogram => {
                        let zero = Value::Histogram {
                            counts: vec![0; f.buckets.len()],
                            sum: 0.0,
                            count: 0,
                        };
                        enc.value(f, &[], &zero);
                    }
                    _ => enc.value(f, &[], &Value::Number(0.0)),
                }
            }
            for (values, value) in &series {
                enc.value(f, values, value);
            }
        }
        for c in self
            .collectors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
        {
            c(&mut enc);
        }
        enc.out
    }
}

/// The registry of this process.
pub fn global() -> &'static Registry {
    static GLOBAL: OnceLock<Registry> = OnceLock::new();
    GLOBAL.get_or_init(Registry::new)
}

/// A counter family in the [`global`] registry.
pub fn counter(name: &'static str, help: &'static str, labels: &'static [&'static str]) -> Counter {
    global().counter(name, help, labels)
}

/// A gauge family in the [`global`] registry.
pub fn gauge(name: &'static str, help: &'static str, labels: &'static [&'static str]) -> Gauge {
    global().gauge(name, help, labels)
}

/// A histogram family in the [`global`] registry.
pub fn histogram(
    name: &'static str,
    help: &'static str,
    labels: &'static [&'static str],
    buckets: &'static [f64],
) -> Histogram {
    global().histogram(name, help, labels, buckets)
}

/// Writes the text format. Collectors use [`Encoder::family`] for values read at scrape time.
#[derive(Default)]
pub struct Encoder {
    out: String,
}

impl Encoder {
    fn header(&mut self, name: &str, help: &str, kind: Kind) {
        // HELP text escapes only backslash and newline (the format's rule).
        let help = help.replace('\\', "\\\\").replace('\n', "\\n");
        let _ = writeln!(self.out, "# HELP {name} {help}");
        let _ = writeln!(self.out, "# TYPE {name} {}", kind.as_str());
    }

    fn line(&mut self, name: &str, labels: &[(&str, &str)], value: f64) {
        self.out.push_str(name);
        if !labels.is_empty() {
            self.out.push('{');
            for (i, (k, v)) in labels.iter().enumerate() {
                if i > 0 {
                    self.out.push(',');
                }
                let _ = write!(self.out, "{k}=\"{}\"", escape_value(v));
            }
            self.out.push('}');
        }
        let _ = writeln!(self.out, " {}", number(value));
    }

    fn value(&mut self, f: &Family, values: &[&'static str], value: &Value) {
        let labels: Vec<(&str, &str)> = f
            .labels
            .iter()
            .copied()
            .zip(values.iter().copied())
            .collect();
        match value {
            Value::Number(n) => self.line(f.name, &labels, *n),
            Value::Histogram { counts, sum, count } => {
                let bucket = format!("{}_bucket", f.name);
                let mut cumulative = 0u64;
                for (bound, c) in f.buckets.iter().zip(counts) {
                    cumulative += c;
                    let le = number(*bound);
                    let mut l = labels.clone();
                    l.push(("le", &le));
                    self.line(&bucket, &l, cumulative as f64);
                }
                let mut l = labels.clone();
                l.push(("le", "+Inf"));
                self.line(&bucket, &l, *count as f64);
                self.line(&format!("{}_sum", f.name), &labels, *sum);
                self.line(&format!("{}_count", f.name), &labels, *count as f64);
            }
        }
    }

    /// Writes one counter or gauge family read at scrape time: `samples` are (label values, value), the
    /// label values in the order of `labels`. Label values go through the same check as everywhere.
    pub fn family(
        &mut self,
        name: &'static str,
        help: &'static str,
        kind: Kind,
        labels: &'static [&'static str],
        samples: &[(&[&'static str], f64)],
    ) {
        assert!(valid_name(name), "metric name {name:?}");
        assert!(
            kind != Kind::Histogram,
            "collectors write counters and gauges"
        );
        self.header(name, help, kind);
        for (values, value) in samples {
            if values.len() != labels.len() {
                debug_assert!(false, "{name}: wrong number of label values");
                continue;
            }
            let pairs: Vec<(&str, &str)> = labels
                .iter()
                .copied()
                .zip(values.iter().map(|v| checked_value(v)))
                .collect();
            self.line(name, &pairs, *value);
        }
    }
}

/// A number as the text format writes it: `+Inf`, `-Inf`, `NaN`, otherwise Rust's shortest form (which
/// Prometheus parses: `0.005`, `1`, `1e21`).
fn number(x: f64) -> String {
    if x.is_nan() {
        "NaN".into()
    } else if x == f64::INFINITY {
        "+Inf".into()
    } else if x == f64::NEG_INFINITY {
        "-Inf".into()
    } else {
        format!("{x}")
    }
}

fn escape_value(v: &str) -> String {
    v.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// Metric and label names: `[a-z_][a-z0-9_]*`, not starting with `__` (reserved by Prometheus).
fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some('a'..='z' | '_'))
        && chars.all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_'))
        && !name.starts_with("__")
}

/// The label value written, or `"invalid"` when `v` breaks [`label_value_is_private`] (and a debug build
/// stops: a program text label that looks like data is a bug to fix, not to hide).
fn checked_value(v: &'static str) -> &'static str {
    if label_value_is_private(v) {
        v
    } else {
        debug_assert!(false, "label value {v:?} looks like data");
        "invalid"
    }
}

/// Longest run of hex digits a label value may hold. Every voter value (N_e, C_e, K: 64 or 120 hex),
/// election id (56 hex) and Ethereum address (40 hex) is far longer; HTTP status codes and small numbers
/// are shorter.
pub const MAX_HEX_RUN: usize = 8;

/// Whether a label value can be shown: at most 64 characters of `[A-Za-z0-9_./{}:+-]`, no hex run longer
/// than [`MAX_HEX_RUN`], not an IP address and no `@`.
pub fn label_value_is_private(v: &str) -> bool {
    v.len() <= 64
        && v.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | '{' | '}' | ':' | '+' | '-')
        })
        && longest_hex_run(v) <= MAX_HEX_RUN
        && !looks_like_ip(v)
}

fn longest_hex_run(v: &str) -> usize {
    let (mut best, mut run) = (0, 0);
    for c in v.chars() {
        if c.is_ascii_hexdigit() {
            run += 1;
            best = best.max(run);
        } else {
            run = 0;
        }
    }
    best
}

/// Four dot-separated numbers (IPv4), or two or more colons between hex groups (IPv6).
fn looks_like_ip(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    let v4 = parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit()));
    let v6 = v.matches(':').count() >= 2
        && v.split(':')
            .all(|p| p.len() <= 4 && p.chars().all(|c| c.is_ascii_hexdigit()));
    v4 || v6
}

/// Interns an HTTP route template as a label value. Only router templates reach this (a bounded set
/// written in the program); anything else, or more than [`MAX_ROUTES`] distinct ones, becomes `"other"`.
pub fn intern(route: &str) -> &'static str {
    static ROUTES: OnceLock<Mutex<Vec<&'static str>>> = OnceLock::new();
    if !label_value_is_private(route) {
        return "other";
    }
    let mut routes = ROUTES
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(r) = routes.iter().find(|r| **r == route) {
        return r;
    }
    if routes.len() >= MAX_ROUTES {
        return "other";
    }
    // Leaked once per distinct template: the set is bounded by MAX_ROUTES.
    let r: &'static str = Box::leak(route.to_owned().into_boxed_str());
    routes.push(r);
    r
}

/// Most distinct route templates one process labels.
pub const MAX_ROUTES: usize = 128;

/// An HTTP status code as a label value (the codes the services answer with; anything else by class).
pub fn status_label(code: u16) -> &'static str {
    const KNOWN: [&str; 21] = [
        "200", "201", "202", "204", "304", "400", "401", "403", "404", "405", "409", "410", "413",
        "415", "422", "425", "429", "500", "502", "503", "504",
    ];
    if let Some(known) = KNOWN.iter().find(|k| k.parse() == Ok(code)) {
        return known;
    }
    match code {
        100..=199 => "1xx",
        200..=299 => "2xx",
        300..=399 => "3xx",
        400..=499 => "4xx",
        _ => "5xx",
    }
}

/// Checks a whole scrape against the privacy rules: every label value of every sample line passes
/// [`label_value_is_private`]. Returns the first offending line. Sample values (numbers) are not label
/// values and are not checked.
pub fn check_private(scrape: &str) -> Result<(), String> {
    for line in scrape.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let Some(open) = line.find('{') else {
            continue;
        };
        let Some(close) = line.rfind('}') else {
            return Err(format!("malformed line: {line}"));
        };
        for value in label_values(&line[open + 1..close]) {
            if value != "+Inf" && !label_value_is_private(&value) {
                return Err(format!("label value {value:?} in: {line}"));
            }
        }
    }
    Ok(())
}

/// The values of a label section `a="x",b="y"` (with the format's escapes undone).
fn label_values(section: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = section.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut v = String::new();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    if let Some(n) = chars.next() {
                        v.push(if n == 'n' { '\n' } else { n });
                    }
                }
                '"' => break,
                c => v.push(c),
            }
        }
        out.push(v);
    }
    out
}

/// Registers the process metrics shared by every service: resident memory now and at its peak, and the
/// start time (Linux `/proc/self/status`; elsewhere the memory gauges are left out).
pub fn register_process_metrics() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let start = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64());
        global().collect(Box::new(move |enc| {
            enc.family(
                "process_start_time_seconds",
                "Start time of the process since the Unix epoch, in seconds.",
                Kind::Gauge,
                &[],
                &[(&[], start.floor())],
            );
            if let Some((rss, peak)) = memory() {
                enc.family(
                    "process_resident_memory_bytes",
                    "Resident memory of the process, in bytes.",
                    Kind::Gauge,
                    &[],
                    &[(&[], rss)],
                );
                enc.family(
                    "process_peak_resident_memory_bytes",
                    "Largest resident memory of the process since it started, in bytes.",
                    Kind::Gauge,
                    &[],
                    &[(&[], peak)],
                );
            }
        }));
    });
}

/// (resident, peak resident) memory of this process in bytes, from `/proc/self/status` (`VmRSS`,
/// `VmHWM`, in kB).
pub fn memory() -> Option<(f64, f64)> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb = |key: &str| -> Option<f64> {
        let line = status.lines().find(|l| l.starts_with(key))?;
        let n: f64 = line[key.len()..]
            .trim()
            .trim_end_matches("kB")
            .trim()
            .parse()
            .ok()?;
        Some(n * 1024.0)
    };
    Some((kb("VmRSS:")?, kb("VmHWM:")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_render_in_the_text_format() {
        let r = Registry::new();
        let c = r.counter("ballots_received_total", "Ballots recorded.", &[]);
        let g = r.gauge("queue_depth", "Jobs waiting.", &["job"]);
        let h = r.histogram(
            "verify_seconds",
            "Verification time.",
            &["profile"],
            &[0.1, 1.0],
        );
        c.inc(&[]);
        c.add(&[], 2.0);
        c.add(&[], -5.0); // ignored: a counter never goes down
        g.set(&["verify_ballot"], 7.0);
        h.observe(&["babybear4"], 0.05);
        h.observe(&["babybear4"], 0.5);
        h.observe(&["babybear4"], 9.0); // above every bound: only +Inf
        let text = r.render();
        let expected = "\
# HELP ballots_received_total Ballots recorded.
# TYPE ballots_received_total counter
ballots_received_total 3
# HELP queue_depth Jobs waiting.
# TYPE queue_depth gauge
queue_depth{job=\"verify_ballot\"} 7
# HELP verify_seconds Verification time.
# TYPE verify_seconds histogram
verify_seconds_bucket{profile=\"babybear4\",le=\"0.1\"} 1
verify_seconds_bucket{profile=\"babybear4\",le=\"1\"} 2
verify_seconds_bucket{profile=\"babybear4\",le=\"+Inf\"} 3
verify_seconds_sum{profile=\"babybear4\"} 9.55
verify_seconds_count{profile=\"babybear4\"} 3
";
        assert_eq!(text, expected);
        check_private(&text).unwrap();
    }

    #[test]
    fn unlabelled_families_show_zero_and_labelled_ones_wait() {
        let r = Registry::new();
        r.counter("a_total", "A.", &[]);
        r.counter("b_total", "B.", &["reason"]);
        r.histogram("c_seconds", "C.", &[], &[1.0]);
        let text = r.render();
        assert!(text.contains("a_total 0\n"));
        assert!(!text.contains("b_total"));
        assert!(text.contains("c_seconds_bucket{le=\"+Inf\"} 0\n"));
        assert!(text.contains("c_seconds_count 0\n"));
    }

    #[test]
    fn registering_twice_returns_the_same_family() {
        let r = Registry::new();
        let a = r.counter("x_total", "X.", &["k"]);
        let b = r.counter("x_total", "X.", &["k"]);
        a.inc(&["v"]);
        b.inc(&["v"]);
        assert!(r.render().contains("x_total{k=\"v\"} 2\n"));
    }

    #[test]
    #[should_panic(expected = "registered twice")]
    fn a_name_with_another_shape_is_refused() {
        let r = Registry::new();
        r.counter("y_total", "Y.", &[]);
        r.gauge("y_total", "Y.", &[]);
    }

    #[test]
    fn collectors_write_after_the_families() {
        let r = Registry::new();
        r.counter("first_total", "F.", &[]);
        r.collect(Box::new(|enc| {
            enc.family(
                "relay_rejected_total",
                "Refused.",
                Kind::Counter,
                &["reason"],
                &[(&["size"], 2.0), (&["rate_limited"], 1.0)],
            );
        }));
        let text = r.render();
        let at = |s: &str| text.find(s).unwrap();
        assert!(at("first_total") < at("relay_rejected_total"));
        assert!(text.contains("relay_rejected_total{reason=\"rate_limited\"} 1\n"));
    }

    #[test]
    fn numbers_use_the_formats_spelling() {
        assert_eq!(number(f64::INFINITY), "+Inf");
        assert_eq!(number(f64::NEG_INFINITY), "-Inf");
        assert_eq!(number(f64::NAN), "NaN");
        assert_eq!(number(0.005), "0.005");
        assert_eq!(number(1e18), "1000000000000000000");
    }

    #[test]
    fn voter_values_addresses_and_ips_are_not_label_values() {
        // 64 hex (N_e, C_e, K), 56 hex (election id), 40 hex (Ethereum address), base64-ish ids.
        assert!(!label_value_is_private(&"ab".repeat(32)));
        assert!(!label_value_is_private(&"0f".repeat(28)));
        assert!(!label_value_is_private(
            "0x52908400098527886E0F7030069857D2E4169EE7"
        ));
        assert!(!label_value_is_private("127.0.0.1"));
        assert!(!label_value_is_private("::1"));
        assert!(!label_value_is_private("fe80::1:2"));
        assert!(!label_value_is_private("voter@example.org"));
        assert!(!label_value_is_private("Mozilla/5.0 (X11; Linux x86_64)"));
        // What the services do write.
        for ok in [
            "/v1/elections/{election_id}",
            "/v1/ballots",
            "verify_ballot",
            "babybear8",
            "404",
            "4xx",
            "anvil",
            "turbo-dev",
            "deadbeef", // 8 hex: still allowed (short words, codes)
        ] {
            assert!(label_value_is_private(ok), "{ok}");
        }
    }

    #[test]
    fn a_scrape_with_a_voter_value_is_refused() {
        let leak = format!("ballots_total{{nullifier=\"{}\"}} 1\n", "a1".repeat(32));
        assert!(check_private(&leak).is_err());
        let ip = "http_requests_total{peer=\"192.168.1.10\"} 1\n";
        assert!(check_private(ip).is_err());
        // Large sample values are numbers, not labels: allowed.
        check_private("chain_tx_cost_wei_total{profile=\"anvil\"} 123456789012345678901\n")
            .unwrap();
        // Escapes are undone before the check.
        let escaped = format!("x{{a=\"\\\"{}\"}} 1\n", "c".repeat(20));
        assert!(check_private(&escaped).is_err());
    }

    #[test]
    fn routes_are_interned_and_bounded() {
        let a = intern("/v1/ballots");
        let b = intern("/v1/ballots");
        assert!(std::ptr::eq(a, b));
        assert_eq!(intern(&format!("/v1/x/{}", "ab".repeat(32))), "other");
    }

    #[test]
    fn status_codes_map_to_fixed_words() {
        assert_eq!(status_label(200), "200");
        assert_eq!(status_label(418), "4xx");
        assert_eq!(status_label(599), "5xx");
    }

    #[test]
    fn process_memory_is_read_on_linux() {
        if cfg!(target_os = "linux") {
            let (rss, peak) = memory().unwrap();
            assert!(rss > 0.0 && peak >= rss);
        }
    }
}
