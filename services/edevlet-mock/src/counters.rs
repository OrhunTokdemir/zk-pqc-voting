// SPDX-License-Identifier: MIT OR Apache-2.0

//! Aggregate counters, the only record the service keeps of its traffic (docs/decisions.md, "Faz 4"):
//! no per-request log, no address, user agent or time. Exported as metrics in phase 12.

use std::sync::atomic::{AtomicU64, Ordering};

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
