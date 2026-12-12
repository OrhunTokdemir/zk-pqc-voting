// SPDX-License-Identifier: MIT OR Apache-2.0

//! Rate limits of the password-checking endpoints (docs/decisions.md, "Faz 4"). Registration is
//! sessionless, so every registration or status request runs an Argon2id verification; without limits
//! that would allow both password guessing and a memory-cost denial of service.
//!
//! - **Per network address:** a token bucket ([`IP_BURST`] attempts, refilled at [`IP_PER_MINUTE`] per
//!   minute). IPv6 addresses are grouped by /64, the block one client usually controls.
//! - **Per identity:** after [`FREE_FAILURES`] wrong passwords in a row, each further failure blocks the
//!   identity for twice as long as the previous one (1 s, 2 s, 4 s, ... up to [`MAX_BLOCK`]). A correct
//!   password clears the count; a quiet day ([`FAILURE_MEMORY`]) forgets it.
//! - Concurrent Argon2 runs are bounded separately by a semaphore (`AppState`), not here.
//!
//! Everything is in memory only: addresses are never written to the database or a log, and the maps
//! are pruned so they cannot grow without bound. Callers pass the current [`Instant`], so tests can
//! drive the clock.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Attempts an address may make at once.
pub const IP_BURST: f64 = 20.0;
/// Sustained attempts per minute per address.
pub const IP_PER_MINUTE: f64 = 20.0;
/// Wrong passwords for one identity before the waiting starts.
pub const FREE_FAILURES: u32 = 3;
/// Longest wait after repeated failures.
pub const MAX_BLOCK: Duration = Duration::from_secs(15 * 60);
/// Failure counts older than this are forgotten.
pub const FAILURE_MEMORY: Duration = Duration::from_secs(24 * 60 * 60);
/// Above this many tracked entries, stale ones are pruned.
const PRUNE_ABOVE: usize = 100_000;

/// The key an address is limited under: IPv4 as is, IPv6 by its /64 prefix.
fn address_key(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(_) => ip,
        IpAddr::V6(v6) => {
            let mut segments = v6.segments();
            segments[4..].fill(0);
            IpAddr::V6(segments.into())
        }
    }
}

struct Bucket {
    tokens: f64,
    updated: Instant,
}

struct Failures {
    count: u32,
    last: Instant,
    blocked_until: Instant,
}

#[derive(Default)]
struct State {
    addresses: HashMap<IpAddr, Bucket>,
    identities: HashMap<String, Failures>,
}

#[derive(Default)]
pub struct Limiter {
    state: Mutex<State>,
}

/// Seconds until a refused attempt may be retried (at least 1).
fn secs_until(now: Instant, then: Instant) -> u64 {
    then.saturating_duration_since(now)
        .as_secs_f64()
        .ceil()
        .max(1.0) as u64
}

impl Limiter {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        // A panic while holding the lock leaves plain counters behind; they are still usable.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes one attempt from `ip`'s bucket. `Err(seconds)` if the bucket is empty.
    pub fn check_address(&self, ip: IpAddr, now: Instant) -> Result<(), u64> {
        let mut state = self.lock();
        if state.addresses.len() > PRUNE_ABOVE {
            // A bucket that has had time to refill completely carries no information.
            let full_after = Duration::from_secs_f64(IP_BURST / IP_PER_MINUTE * 60.0);
            state
                .addresses
                .retain(|_, b| now.saturating_duration_since(b.updated) < full_after);
        }
        let bucket = state.addresses.entry(address_key(ip)).or_insert(Bucket {
            tokens: IP_BURST,
            updated: now,
        });
        let elapsed = now.saturating_duration_since(bucket.updated).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * IP_PER_MINUTE / 60.0).min(IP_BURST);
        bucket.updated = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else {
            let wait = (1.0 - bucket.tokens) * 60.0 / IP_PER_MINUTE;
            Err(wait.ceil().max(1.0) as u64)
        }
    }

    /// Whether `identity` may try a password now. `Err(seconds)` while it is blocked.
    pub fn check_identity(&self, identity: &str, now: Instant) -> Result<(), u64> {
        let state = self.lock();
        match state.identities.get(identity) {
            Some(f) if f.blocked_until > now => Err(secs_until(now, f.blocked_until)),
            _ => Ok(()),
        }
    }

    /// Records a wrong password for `identity` (also for identities that do not exist, so that the
    /// answers for existing and unknown identities look the same).
    pub fn record_failure(&self, identity: &str, now: Instant) {
        let mut state = self.lock();
        if state.identities.len() > PRUNE_ABOVE {
            state.identities.retain(|_, f| {
                f.blocked_until > now || now.saturating_duration_since(f.last) < FAILURE_MEMORY
            });
        }
        let f = state
            .identities
            .entry(identity.to_owned())
            .or_insert(Failures {
                count: 0,
                last: now,
                blocked_until: now,
            });
        if now.saturating_duration_since(f.last) >= FAILURE_MEMORY {
            f.count = 0;
        }
        f.count += 1;
        f.last = now;
        if f.count > FREE_FAILURES {
            // 1 s after the first failure beyond the free ones, doubling each time, capped.
            let exponent = (f.count - FREE_FAILURES - 1).min(20);
            let block = Duration::from_secs(1u64 << exponent).min(MAX_BLOCK);
            f.blocked_until = now + block;
        }
    }

    /// A correct password: the identity's failure count is cleared.
    pub fn record_success(&self, identity: &str) {
        self.lock().identities.remove(identity);
    }

    /// Forgets every counter (tests that send many requests on purpose).
    pub fn clear(&self) {
        let mut state = self.lock();
        state.addresses.clear();
        state.identities.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_bucket_refills() {
        let l = Limiter::new();
        let ip: IpAddr = "192.0.2.1".parse().unwrap();
        let t0 = Instant::now();
        for _ in 0..IP_BURST as usize {
            assert!(l.check_address(ip, t0).is_ok());
        }
        let wait = l.check_address(ip, t0).unwrap_err();
        assert_eq!(wait, 3, "one token at 20/min takes 3 s");
        // Another address is not affected.
        assert!(l.check_address("192.0.2.2".parse().unwrap(), t0).is_ok());
        // After the wait one attempt is available again.
        assert!(l.check_address(ip, t0 + Duration::from_secs(3)).is_ok());
    }

    #[test]
    fn ipv6_is_grouped_by_64() {
        let l = Limiter::new();
        let t0 = Instant::now();
        for i in 0..IP_BURST as u16 {
            let ip = IpAddr::V6(std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, 1, 0, 0, 0, i + 1));
            assert!(l.check_address(ip, t0).is_ok());
        }
        let same_64 = IpAddr::V6(std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, 1, 9, 9, 9, 9));
        assert!(l.check_address(same_64, t0).is_err());
        let other_64 = IpAddr::V6(std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, 2, 0, 0, 0, 1));
        assert!(l.check_address(other_64, t0).is_ok());
    }

    #[test]
    fn identity_waits_grow_and_success_clears() {
        let l = Limiter::new();
        let id = "TEST-0001";
        let t0 = Instant::now();
        for _ in 0..FREE_FAILURES {
            assert!(l.check_identity(id, t0).is_ok());
            l.record_failure(id, t0);
        }
        assert!(
            l.check_identity(id, t0).is_ok(),
            "free failures do not block"
        );

        // Each further failure doubles the wait: 1, 2, 4, 8 s.
        let mut t = t0;
        for expected in [1, 2, 4, 8] {
            l.record_failure(id, t);
            assert_eq!(l.check_identity(id, t), Err(expected));
            t += Duration::from_secs(expected);
            assert!(l.check_identity(id, t).is_ok());
        }

        l.record_success(id);
        l.record_failure(id, t);
        assert!(
            l.check_identity(id, t).is_ok(),
            "count starts again after a success"
        );
        // Other identities are independent.
        assert!(l.check_identity("TEST-0002", t).is_ok());
    }

    #[test]
    fn wait_is_capped() {
        let l = Limiter::new();
        let t0 = Instant::now();
        for _ in 0..40 {
            l.record_failure("TEST-x", t0);
        }
        assert_eq!(l.check_identity("TEST-x", t0), Err(MAX_BLOCK.as_secs()));
    }
}
