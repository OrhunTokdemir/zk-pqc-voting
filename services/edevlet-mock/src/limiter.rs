// SPDX-License-Identifier: MIT OR Apache-2.0

//! Rate limits of the password-checking endpoints (docs/decisions.md, "Faz 4"). Registration is
//! sessionless, so every registration or status request runs an Argon2id verification; without limits
//! that would allow both password guessing and a memory-cost denial of service.
//!
//! - **Per network address:** a token bucket ([`IP_BURST`] attempts, refilled at [`IP_PER_MINUTE`] per
//!   minute). IPv6 addresses are grouped by /64, the block one client usually controls. The bucket
//!   itself is the shared `zkv_net::http::limiter::AddressLimiter` (the voting server uses it too).
//! - **Per identity:** after [`FREE_FAILURES`] wrong passwords in a row, each further failure blocks the
//!   identity for twice as long as the previous one (1 s, 2 s, 4 s, ... up to [`MAX_BLOCK`]). A correct
//!   password clears the count; a quiet day ([`FAILURE_MEMORY`]) forgets it.
//! - Concurrent Argon2 runs are bounded separately by a semaphore (`AppState`), not here.
//! - **Development exemption:** addresses on `EDEVLET_RATE_EXEMPT_ADDRS` skip the per-address bucket
//!   (only the bucket: the per-identity waits still apply). Tests and measurements use fake voters
//!   that all come from this one machine, so without it 1,024 registrations would take about 50
//!   minutes. [`exempt_addresses`] refuses a non-empty list outside development (`APP_ENV=dev`), where
//!   it would let one address guess passwords without a limit.
//!
//! Everything is in memory only: addresses are never written to the database or a log, and the maps
//! are pruned so they cannot grow without bound. Callers pass the current [`Instant`], so tests can
//! drive the clock.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use zkv_net::http::limiter::{AddressLimiter, Pruning, RateLimit};
use zkv_net::http::peers::PeerAllowList;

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
struct Failures {
    count: u32,
    last: Instant,
    blocked_until: Instant,
}

/// The wrong passwords per identity. A long list of them is pruned of stale ones ([`Pruning`]).
#[derive(Default)]
struct Identities {
    by_identity: HashMap<String, Failures>,
    pruning: Pruning,
}

pub struct Limiter {
    addresses: AddressLimiter,
    /// Addresses that skip the per-address bucket (development only; see [`exempt_addresses`]).
    exempt: PeerAllowList,
    identities: Mutex<Identities>,
}

impl Default for Limiter {
    fn default() -> Self {
        Self::with_exempt(PeerAllowList::default())
    }
}

/// The development-only exemption list from the `EDEVLET_RATE_EXEMPT_ADDRS` value (`None` or empty:
/// nobody is exempt). A non-empty list outside development (`dev == false`) is an error, so a
/// production profile can never start with it.
pub fn exempt_addresses(value: Option<&str>, dev: bool) -> Result<PeerAllowList, String> {
    let list = PeerAllowList::parse(value.unwrap_or(""))
        .map_err(|e| format!("EDEVLET_RATE_EXEMPT_ADDRS: {e}"))?;
    if !list.is_empty() && !dev {
        return Err(
            "EDEVLET_RATE_EXEMPT_ADDRS is for development only (APP_ENV=dev); leave it empty"
                .into(),
        );
    }
    Ok(list)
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

    /// A limiter whose per-address bucket skips `exempt` (from [`exempt_addresses`]).
    pub fn with_exempt(exempt: PeerAllowList) -> Self {
        Self {
            addresses: AddressLimiter::new(RateLimit {
                burst: IP_BURST,
                per_minute: IP_PER_MINUTE,
            }),
            exempt,
            identities: Mutex::default(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Identities> {
        // A panic while holding the lock leaves plain counters behind; they are still usable.
        self.identities.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes one attempt from `ip`'s bucket. `Err(seconds)` if the bucket is empty. An exempt address
    /// (development only) always passes and uses no bucket.
    pub fn check_address(&self, ip: IpAddr, now: Instant) -> Result<(), u64> {
        if self.exempt.contains(ip) {
            return Ok(());
        }
        self.addresses.check(ip, now)
    }

    /// Whether `identity` may try a password now. `Err(seconds)` while it is blocked.
    pub fn check_identity(&self, identity: &str, now: Instant) -> Result<(), u64> {
        let identities = self.lock();
        match identities.by_identity.get(identity) {
            Some(f) if f.blocked_until > now => Err(secs_until(now, f.blocked_until)),
            _ => Ok(()),
        }
    }

    /// Records a wrong password for `identity` (also for identities that do not exist, so that the
    /// answers for existing and unknown identities look the same).
    pub fn record_failure(&self, identity: &str, now: Instant) {
        let mut guard = self.lock();
        let Identities {
            by_identity,
            pruning,
        } = &mut *guard;
        if pruning.due(by_identity.len(), now) {
            by_identity.retain(|_, f| {
                f.blocked_until > now || now.saturating_duration_since(f.last) < FAILURE_MEMORY
            });
        }
        let f = by_identity.entry(identity.to_owned()).or_insert(Failures {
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
        self.lock().by_identity.remove(identity);
    }

    /// Forgets every counter (tests that send many requests on purpose).
    pub fn clear(&self) {
        self.addresses.clear();
        self.lock().by_identity.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_bucket_uses_the_edevlet_values() {
        // The bucket itself is tested in crates/net; here: 20 at once, then 3 s for the next (20/min).
        let l = Limiter::new();
        let ip: IpAddr = "192.0.2.1".parse().unwrap();
        let t0 = Instant::now();
        for _ in 0..IP_BURST as usize {
            assert!(l.check_address(ip, t0).is_ok());
        }
        assert_eq!(l.check_address(ip, t0), Err(3));
        l.clear();
        assert!(l.check_address(ip, t0).is_ok());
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
    fn an_exempt_address_skips_only_the_address_bucket() {
        let l = Limiter::with_exempt(exempt_addresses(Some("127.0.0.1, ::1"), true).unwrap());
        let t0 = Instant::now();
        // Far past the burst: the loopback address (also as IPv4-mapped IPv6) is never limited.
        let local: IpAddr = "127.0.0.1".parse().unwrap();
        let mapped: IpAddr = "::ffff:127.0.0.1".parse().unwrap();
        for _ in 0..(IP_BURST as usize * 10) {
            assert!(l.check_address(local, t0).is_ok());
            assert!(l.check_address(mapped, t0).is_ok());
        }
        // Any other address keeps its bucket.
        let other: IpAddr = "192.0.2.1".parse().unwrap();
        for _ in 0..IP_BURST as usize {
            assert!(l.check_address(other, t0).is_ok());
        }
        assert!(l.check_address(other, t0).is_err());
        // The per-identity waits still apply to an exempt address's requests.
        for _ in 0..=FREE_FAILURES {
            l.record_failure("TEST-0001", t0);
        }
        assert_eq!(l.check_identity("TEST-0001", t0), Err(1));
    }

    #[test]
    fn the_exemption_is_refused_outside_development() {
        assert!(exempt_addresses(Some("127.0.0.1"), true).is_ok());
        let refused = exempt_addresses(Some("127.0.0.1"), false).unwrap_err();
        assert!(refused.contains("development only"), "{refused}");
        // Empty or missing: allowed everywhere, nobody exempt.
        assert!(exempt_addresses(Some(""), false).unwrap().is_empty());
        assert!(exempt_addresses(None, false).unwrap().is_empty());
        // Only addresses, never names.
        assert!(exempt_addresses(Some("localhost"), true).is_err());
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
