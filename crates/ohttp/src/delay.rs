// SPDX-License-Identifier: MIT OR Apache-2.0

//! The random wait a device applies before each anonymous request (docs/decisions.md, "Faz 6",
//! "Zamanlama").
//!
//! Without it, the moment a voter's device acts (opening the app, finishing a proof) and the moment the
//! server receives the request are almost the same; anyone who sees both could link them. A uniformly
//! random wait in `[0, max]` blurs that link. It costs no computation: the caller only sleeps, which is
//! why the function returns the duration instead of sleeping itself (the browser and the tokio services
//! sleep differently). Real devices use a few seconds (phase 9); the automated mock elections and the
//! tests use little or none.

use std::time::Duration;

use crate::{Error, Result};

/// A uniformly random duration in `[0, max]`, in whole milliseconds, from the system random number
/// generator.
pub fn random_delay(max: Duration) -> Result<Duration> {
    let mut b = [0u8; 8];
    getrandom::fill(&mut b).map_err(|_| Error::Random)?;
    Ok(delay_from(max, u64::from_le_bytes(b)))
}

/// The duration `random` selects in `[0, max]`. Reducing a 64-bit value modulo the number of
/// milliseconds is uniform up to a bias below `max_ms / 2⁶⁴`, far below anything observable.
pub fn delay_from(max: Duration, random: u64) -> Duration {
    let span = u64::try_from(max.as_millis())
        .unwrap_or(u64::MAX - 1)
        .saturating_add(1);
    Duration::from_millis(random % span)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_stay_within_bounds_and_vary() {
        let max = Duration::from_secs(10);
        assert_eq!(delay_from(max, 0), Duration::ZERO);
        assert_eq!(delay_from(max, 10_000), max, "the upper bound is reachable");
        assert_eq!(delay_from(max, 10_001), Duration::ZERO);
        assert_eq!(
            delay_from(Duration::ZERO, u64::MAX),
            Duration::ZERO,
            "no wait when max is zero"
        );

        let draws: Vec<Duration> = (0..200).map(|_| random_delay(max).unwrap()).collect();
        assert!(draws.iter().all(|d| *d <= max));
        // 200 draws over 10,001 values: all equal would mean the wait is not random.
        assert!(draws.iter().any(|d| *d != draws[0]));
        // Roughly uniform: some draws in each half (fails with probability 2⁻¹⁹⁹).
        assert!(draws.iter().any(|d| *d < max / 2) && draws.iter().any(|d| *d >= max / 2));
    }
}
