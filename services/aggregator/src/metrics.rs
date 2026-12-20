// SPDX-License-Identifier: MIT OR Apache-2.0

//! The aggregator's metrics (docs/METRICS.md, "Canlı metrikler"): how long its jobs take, the
//! aggregation's groups and merges and its memory, and the BabyBear⁸ count's proof verification. The
//! Ethereum transactions are measured where they are sent (crates/chain, `Chain::send`).

use std::sync::LazyLock;

use zkv_metrics::{Counter, Gauge, Histogram, SECONDS};

pub(crate) static JOB_DURATION: LazyLock<Histogram> = LazyLock::new(|| {
    zkv_metrics::histogram(
        "job_duration_seconds",
        "Time from taking a job to finishing it (work, database, locks, commit), by job kind, in seconds.",
        &["job"],
        SECONDS,
    )
});

pub(crate) static JOB_RETRIES: LazyLock<Counter> = LazyLock::new(|| {
    zkv_metrics::counter(
        "job_retries_total",
        "Jobs put back into the queue after a failed attempt, by job kind.",
        &["job"],
    )
});

pub(crate) static AGGREGATION: LazyLock<Histogram> = LazyLock::new(|| {
    zkv_metrics::histogram(
        "aggregation_seconds",
        "Time to aggregate one election (checks, groups and merges), by group size, in seconds.",
        &["group_size"],
        SECONDS,
    )
});

pub(crate) static AGGREGATION_GROUP: LazyLock<Histogram> = LazyLock::new(|| {
    zkv_metrics::histogram(
        "aggregation_group_seconds",
        "Time to prove one group of ballots, by group size, in seconds.",
        &["group_size"],
        SECONDS,
    )
});

pub(crate) static AGGREGATION_MERGE: LazyLock<Histogram> = LazyLock::new(|| {
    zkv_metrics::histogram(
        "aggregation_merge_seconds",
        "Time from the first merge of an election to the final proof, by group size, in seconds.",
        &["group_size"],
        SECONDS,
    )
});

pub(crate) static AGGREGATION_PEAK_RSS: LazyLock<Gauge> = LazyLock::new(|| {
    zkv_metrics::gauge(
        "aggregation_peak_rss_bytes",
        "Largest resident memory of the aggregator process after its last aggregation, by group size, in bytes.",
        &["group_size"],
    )
});

pub(crate) static COUNT_VERIFY: LazyLock<Histogram> = LazyLock::new(|| {
    zkv_metrics::histogram(
        "count_verify_seconds",
        "Time to verify every ballot proof of an election counted without aggregation (BabyBear⁸), by \
         profile, in seconds.",
        &["profile"],
        SECONDS,
    )
});

/// A group size as a label value: the powers of two the plans use, anything else `other`.
pub(crate) fn group_size_label(slots: usize) -> &'static str {
    match slots {
        2 => "2",
        4 => "4",
        8 => "8",
        16 => "16",
        32 => "32",
        64 => "64",
        128 => "128",
        256 => "256",
        512 => "512",
        1024 => "1024",
        _ => "other",
    }
}

/// Registers the families, so the dashboards find them before the first job.
pub fn register() {
    LazyLock::force(&JOB_DURATION);
    LazyLock::force(&JOB_RETRIES);
}
