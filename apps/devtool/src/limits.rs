// SPDX-License-Identifier: MIT OR Apache-2.0

//! How much devtool does at once on one machine.
//!
//! - **Proofs** (permit and ballot proofs, CPU-bound, one core each): at most one per core, and at most
//!   what fits in half of the memory that is free when the run starts, at [`PROOF_PEAK_GB`] each. The
//!   services (verifier, aggregator, database) share the machine; the other half is theirs.
//! - **Requests in flight** are bounded separately ([`MAX_IN_FLIGHT`]): below the relay's own limit of
//!   concurrent forwarded requests, so a run never measures the relay refusing devtool itself.

/// Upper estimate of one voter proof's memory peak (a 256-row trace; the measured peak is lower).
pub const PROOF_PEAK_GB: f64 = 0.25;

/// Share of the free memory devtool's proofs may use.
pub const MEMORY_SHARE: f64 = 0.5;

/// Requests in flight at once (the relay forwards at most 64 at a time).
pub const MAX_IN_FLIGHT: usize = 32;

/// Free memory now (`MemAvailable`, Linux), in GB.
pub fn available_memory_gb() -> Option<f64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kib: f64 = info
        .lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    Some(kib / (1024.0 * 1024.0))
}

/// Peak resident memory of this process so far (`VmHWM`), in MiB.
pub fn peak_rss_mib() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kib: f64 = status
        .lines()
        .find_map(|l| l.strip_prefix("VmHWM:"))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    Some(kib / 1024.0)
}

/// Proofs at once: min(cores, free memory × share / peak), at least 1; a requested number is capped
/// by the same bound.
pub fn proof_concurrency(cores: usize, free_gb: Option<f64>, requested: Option<usize>) -> usize {
    let by_memory = free_gb.map_or(cores, |gb| {
        ((gb * MEMORY_SHARE / PROOF_PEAK_GB).floor() as usize).max(1)
    });
    let bound = cores.max(1).min(by_memory).max(1);
    requested.map_or(bound, |r| r.clamp(1, bound))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proofs_follow_cores_and_free_memory() {
        // Plenty of memory: one proof per core.
        assert_eq!(proof_concurrency(8, Some(32.0), None), 8);
        // 1 GB free: 1 × 0.5 / 0.25 = 2.
        assert_eq!(proof_concurrency(8, Some(1.0), None), 2);
        // Almost nothing free: still one.
        assert_eq!(proof_concurrency(8, Some(0.01), None), 1);
        // Unknown memory: cores.
        assert_eq!(proof_concurrency(4, None, None), 4);
        // A request is capped by the bound, never raised past it.
        assert_eq!(proof_concurrency(8, Some(32.0), Some(3)), 3);
        assert_eq!(proof_concurrency(8, Some(1.0), Some(16)), 2);
        assert_eq!(proof_concurrency(0, None, Some(0)), 1);
    }

    #[test]
    fn requests_stay_below_the_relay_limit() {
        const { assert!(MAX_IN_FLIGHT < 64) };
    }
}
