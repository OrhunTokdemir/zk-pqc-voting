// SPDX-License-Identifier: MIT OR Apache-2.0

//! Timings of a run: what was timed (a stage label and a duration, never who), percentiles and
//! histogram bins for the summary and the report.

use serde::{Deserialize, Serialize};

/// The measured stages. A row of `timings.csv` is `(stage, milliseconds)` and nothing else: no voter,
/// no N_e, no time of day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// e-Devlet registration of K (identified listener).
    Register,
    /// Proof 1 on the device.
    PermitProof,
    /// Proof 2 on the device.
    BallotProof,
    /// One request through the relay (or directly with `--direct`), answer included.
    Request,
    /// A request's wait for its place among devtool's requests in flight (limits.rs): this machine's limit, not
    /// a voter's. Not part of any other stage.
    RequestWait,
    /// From sending a commitment until it was accepted ([`Stage::RequestWait`] taken off).
    CommitmentDecision,
    /// From sending a ballot until its receipt arrived ([`Stage::RequestWait`] taken off).
    BallotDecision,
}

impl Stage {
    pub const ALL: [Self; 7] = [
        Self::Register,
        Self::PermitProof,
        Self::BallotProof,
        Self::Request,
        Self::RequestWait,
        Self::CommitmentDecision,
        Self::BallotDecision,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Register => "register",
            Self::PermitProof => "permit_proof",
            Self::BallotProof => "ballot_proof",
            Self::Request => "request",
            Self::RequestWait => "request_wait",
            Self::CommitmentDecision => "commitment_decision",
            Self::BallotDecision => "ballot_decision",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|x| x.as_str() == s)
    }

    /// Turkish label for the report.
    pub const fn label_tr(self) -> &'static str {
        match self {
            Self::Register => "e-Devlet kaydı",
            Self::PermitProof => "İzin ispatı (1. ispat)",
            Self::BallotProof => "Oy ispatı (2. ispat)",
            Self::Request => "İstek süresi (aktarıcı üzerinden)",
            Self::RequestWait => "devtool'un istek sırasında bekleme",
            Self::CommitmentDecision => "Taahhüt karar süresi",
            Self::BallotDecision => "Oy karar süresi",
        }
    }
}

/// Percentiles of one stage, milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub count: usize,
    pub p50: f64,
    pub p90: f64,
    /// Added in phase 12 (task 7.3 asks for p95); summaries written before it read as 0.
    #[serde(default)]
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
    pub mean: f64,
}

/// Nearest-rank percentile of sorted values (`q` in 0..=1).
fn percentile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (q * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

/// The summary of `values` (milliseconds); `None` when empty.
pub fn summarize(values: &[f64]) -> Option<Summary> {
    if values.is_empty() {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    Some(Summary {
        count: v.len(),
        p50: percentile(&v, 0.5),
        p90: percentile(&v, 0.9),
        p95: percentile(&v, 0.95),
        p99: percentile(&v, 0.99),
        max: v[v.len() - 1],
        mean: v.iter().sum::<f64>() / v.len() as f64,
    })
}

/// Histogram bins: `(lower edge, upper edge, count)`, equal widths on a rounded scale from 0 (or the
/// rounded minimum) to past the maximum.
pub fn histogram(values: &[f64], max_bins: usize) -> Vec<(f64, f64, usize)> {
    if values.is_empty() || max_bins == 0 {
        return Vec::new();
    }
    let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let width = nice_step((hi - lo).max(1e-9) / max_bins as f64);
    let start = (lo / width).floor() * width;
    let bins = (((hi - start) / width).floor() as usize + 1).min(max_bins + 1);
    let mut counts = vec![0usize; bins];
    for &x in values {
        let i = (((x - start) / width).floor() as usize).min(bins - 1);
        counts[i] += 1;
    }
    counts
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let a = start + i as f64 * width;
            (a, a + width, c)
        })
        .collect()
}

/// The smallest 1, 2 or 5 × 10^k at least `x`.
pub fn nice_step(x: f64) -> f64 {
    let exp = x.log10().floor();
    let base = 10f64.powf(exp);
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * base)
        .find(|s| *s >= x)
        .unwrap_or(10.0 * base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_by_nearest_rank() {
        let v: Vec<f64> = (1..=100).map(f64::from).collect();
        let s = summarize(&v).unwrap();
        assert_eq!(
            (s.count, s.p50, s.p90, s.p99, s.max),
            (100, 50.0, 90.0, 99.0, 100.0)
        );
        assert!((s.mean - 50.5).abs() < 1e-9);
        assert_eq!(summarize(&[7.0]).unwrap().p99, 7.0);
        assert!(summarize(&[]).is_none());
    }

    #[test]
    fn histogram_counts_every_value_once() {
        let v = [12.0, 15.0, 18.0, 31.0, 47.0, 47.5];
        let h = histogram(&v, 8);
        assert_eq!(h.iter().map(|b| b.2).sum::<usize>(), v.len());
        let width = h[0].1 - h[0].0;
        assert_eq!(width, 5.0);
        assert!(h.windows(2).all(|w| (w[0].1 - w[1].0).abs() < 1e-9));
        assert!(h[0].0 <= 12.0 && h.last().unwrap().1 > 47.5);
        // One value: one bin.
        assert_eq!(histogram(&[3.0], 10).len(), 1);
    }

    #[test]
    fn stages_round_trip() {
        for s in Stage::ALL {
            assert_eq!(Stage::from_name(s.as_str()), Some(s));
        }
        assert_eq!(nice_step(0.7), 1.0);
        assert_eq!(nice_step(13.0), 20.0);
        assert_eq!(nice_step(400.0), 500.0);
    }
}
