// SPDX-License-Identifier: MIT OR Apache-2.0

//! Aggregate counters, the only record the service keeps of its traffic (docs/decisions.md, "Faz 4"):
//! no per-request log, no address, user agent or time. Exported on the metrics listener by
//! [`register_metrics`] (docs/METRICS.md).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use zkv_metrics::Kind;

#[derive(Debug, Default)]
pub struct Counters {
    pub registrations: AtomicU64,
    pub status_queries: AtomicU64,
    pub wrong_passwords: AtomicU64,
    pub rate_limited: AtomicU64,
    pub rejected_requests: AtomicU64,
    pub eligibility_requests: AtomicU64,
    pub trees_built: AtomicU64,
    pub trees_served: AtomicU64,
    pub permits_issued: AtomicU64,
    pub permits_repeated: AtomicU64,
    pub permits_refused: AtomicU64,
}

impl Counters {
    pub fn bump(counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }

    pub fn get(counter: &AtomicU64) -> u64 {
        counter.load(Ordering::Relaxed)
    }
}

/// Exports the counters as metrics, read at every scrape (they stay the service's only record).
pub fn register_metrics(counters: Arc<Counters>) {
    zkv_metrics::global().collect(Box::new(move |enc| {
        let c = &counters;
        let get = |a: &AtomicU64| Counters::get(a) as f64;
        // (name, help, value) of the counters without labels.
        let plain: [(&'static str, &'static str, f64); 8] = [
            (
                "edevlet_registrations_total",
                "Registrations recorded (new accounts' K).",
                get(&c.registrations),
            ),
            (
                "edevlet_status_queries_total",
                "Registration status queries answered.",
                get(&c.status_queries),
            ),
            (
                "edevlet_wrong_passwords_total",
                "Requests refused for a wrong password.",
                get(&c.wrong_passwords),
            ),
            (
                "edevlet_rate_limited_total",
                "Requests refused by a rate limit.",
                get(&c.rate_limited),
            ),
            (
                "edevlet_rejected_requests_total",
                "Requests refused by the gate or a check before anything was recorded.",
                get(&c.rejected_requests),
            ),
            (
                "edevlet_eligibility_requests_total",
                "Eligibility tree requests of the voting server.",
                get(&c.eligibility_requests),
            ),
            (
                "edevlet_trees_built_total",
                "Eligibility trees built.",
                get(&c.trees_built),
            ),
            (
                "edevlet_trees_served_total",
                "Eligibility trees served.",
                get(&c.trees_served),
            ),
        ];
        for (name, help, value) in plain {
            enc.family(name, help, Kind::Counter, &[], &[(&[], value)]);
        }
        enc.family(
            "edevlet_approvals_total",
            "Permit (approval) requests, by result: issued, repeated (the same permit again) or refused.",
            Kind::Counter,
            &["result"],
            &[
                (&["issued"], get(&c.permits_issued)),
                (&["repeated"], get(&c.permits_repeated)),
                (&["refused"], get(&c.permits_refused)),
            ],
        );
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_are_exported_at_scrape_time() {
        let counters = Arc::new(Counters::default());
        register_metrics(counters.clone());
        // Bumped after registering: the scrape reads the live value.
        Counters::bump(&counters.registrations);
        Counters::bump(&counters.permits_refused);
        let text = zkv_metrics::global().render();
        assert!(text.contains("edevlet_registrations_total 1\n"));
        assert!(text.contains("edevlet_approvals_total{result=\"refused\"} 1\n"));
        zkv_metrics::check_private(&text).unwrap();
    }
}
