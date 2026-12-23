// SPDX-License-Identifier: MIT OR Apache-2.0

//! Per network address rate limit (docs/decisions.md, "Faz 4"; shared since phase 5): a token bucket per
//! address, `burst` attempts at once, refilled at `per_minute` per minute. IPv6 addresses are grouped by
//! /64, the block one client usually controls.
//!
//! Everything is in memory only: addresses are never written to a database or a log, and the map is
//! pruned so it cannot grow without bound. Callers pass the current [`Instant`], so tests can drive the
//! clock.
//!
//! Behind the OHTTP relay (phase 6) every request comes from the gateway's address, so a per-address
//! limit only means something for direct connections; the relay limits per client address itself.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Above this many tracked addresses, buckets that have refilled completely are pruned.
const PRUNE_ABOVE: usize = 100_000;
/// At most this often: pruning reads the whole map while every request waits for its lock. A flood from more
/// addresses than [`PRUNE_ABOVE`] would otherwise make each request pay for it.
const PRUNE_EVERY: Duration = Duration::from_secs(10);

/// When a map of counters is pruned: above `above` entries, and not again within [`PRUNE_EVERY`]. Shared by the
/// address buckets here and e-Devlet's per-identity counters.
#[derive(Debug, Default)]
pub struct Pruning {
    last: Option<Instant>,
}

impl Pruning {
    /// Whether a map of `len` entries is to be pruned now. A `true` counts as done.
    pub fn due(&mut self, len: usize, now: Instant) -> bool {
        let due = len > PRUNE_ABOVE
            && self
                .last
                .is_none_or(|t| now.saturating_duration_since(t) >= PRUNE_EVERY);
        if due {
            self.last = Some(now);
        }
        due
    }
}

/// Size and refill rate of each address's bucket.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RateLimit {
    /// Attempts an address may make at once.
    pub burst: f64,
    /// Sustained attempts per minute.
    pub per_minute: f64,
}

impl RateLimit {
    /// A limit with at least one attempt of burst and a positive refill rate.
    pub fn new(burst: u32, per_minute: u32) -> Result<Self, String> {
        if burst == 0 || per_minute == 0 {
            return Err("rate limit: burst and per-minute rate must be at least 1".into());
        }
        Ok(Self {
            burst: f64::from(burst),
            per_minute: f64::from(per_minute),
        })
    }

    /// How long an untouched bucket takes to fill up completely.
    fn full_after(self) -> Duration {
        Duration::from_secs_f64(self.burst / self.per_minute * 60.0)
    }
}

/// The key an address is limited under: IPv4 as is, IPv6 by its /64 prefix.
pub fn address_key(ip: IpAddr) -> IpAddr {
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

/// What the lock of an [`AddressLimiter`] protects.
#[derive(Default)]
struct Buckets {
    by_address: HashMap<IpAddr, Bucket>,
    pruning: Pruning,
}

/// Token buckets keyed by [`address_key`].
pub struct AddressLimiter {
    limit: RateLimit,
    buckets: Mutex<Buckets>,
}

impl AddressLimiter {
    pub fn new(limit: RateLimit) -> Self {
        Self {
            limit,
            buckets: Mutex::default(),
        }
    }

    pub fn limit(&self) -> RateLimit {
        self.limit
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Buckets> {
        // A panic while holding the lock leaves plain counters behind; they are still usable.
        self.buckets.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes one attempt from `ip`'s bucket. `Err(seconds)` (at least 1) if the bucket is empty.
    pub fn check(&self, ip: IpAddr, now: Instant) -> Result<(), u64> {
        let RateLimit { burst, per_minute } = self.limit;
        let mut guard = self.lock();
        let Buckets {
            by_address,
            pruning,
        } = &mut *guard;
        if pruning.due(by_address.len(), now) {
            // A bucket that has had time to refill completely carries no information.
            let full_after = self.limit.full_after();
            by_address.retain(|_, b| now.saturating_duration_since(b.updated) < full_after);
        }
        let bucket = by_address.entry(address_key(ip)).or_insert(Bucket {
            tokens: burst,
            updated: now,
        });
        let elapsed = now.saturating_duration_since(bucket.updated).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * per_minute / 60.0).min(burst);
        bucket.updated = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else {
            let wait = (1.0 - bucket.tokens) * 60.0 / per_minute;
            Err(wait.ceil().max(1.0) as u64)
        }
    }

    /// Forgets every bucket (tests that send many requests on purpose).
    pub fn clear(&self) {
        self.lock().by_address.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn twenty() -> AddressLimiter {
        AddressLimiter::new(RateLimit::new(20, 20).unwrap())
    }

    #[test]
    fn address_bucket_refills() {
        let l = twenty();
        let ip: IpAddr = "192.0.2.1".parse().unwrap();
        let t0 = Instant::now();
        for _ in 0..20 {
            assert!(l.check(ip, t0).is_ok());
        }
        let wait = l.check(ip, t0).unwrap_err();
        assert_eq!(wait, 3, "one token at 20/min takes 3 s");
        // Another address is not affected.
        assert!(l.check("192.0.2.2".parse().unwrap(), t0).is_ok());
        // After the wait one attempt is available again.
        assert!(l.check(ip, t0 + Duration::from_secs(3)).is_ok());
    }

    #[test]
    fn ipv6_is_grouped_by_64() {
        let l = twenty();
        let t0 = Instant::now();
        for i in 0..20u16 {
            let ip = IpAddr::V6(std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, 1, 0, 0, 0, i + 1));
            assert!(l.check(ip, t0).is_ok());
        }
        let same_64 = IpAddr::V6(std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, 1, 9, 9, 9, 9));
        assert!(l.check(same_64, t0).is_err());
        let other_64 = IpAddr::V6(std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, 2, 0, 0, 0, 1));
        assert!(l.check(other_64, t0).is_ok());
    }

    #[test]
    fn a_full_map_is_pruned_but_not_at_every_request() {
        let l = twenty(); // a bucket is full again after 60 s
        let t0 = Instant::now();
        let ip = |i: u32| IpAddr::V4(std::net::Ipv4Addr::from_bits(i));
        let tracked = |l: &AddressLimiter| l.lock().by_address.len();
        for i in 0..=PRUNE_ABOVE as u32 {
            l.check(ip(i), t0).unwrap();
        }
        assert_eq!(tracked(&l), PRUNE_ABOVE + 1);

        // Over the threshold: the first request looks through the map (nothing is old enough to go) ...
        l.check(ip(u32::MAX), t0).unwrap();
        assert_eq!(tracked(&l), PRUNE_ABOVE + 2);
        assert_eq!(l.lock().pruning.last, Some(t0));
        // ... and the next one, within PRUNE_EVERY, does not.
        let soon = t0 + PRUNE_EVERY / 2;
        l.check(ip(u32::MAX), soon).unwrap();
        assert_eq!(l.lock().pruning.last, Some(t0));

        // Later the refilled buckets go; the one used last stays.
        let later = t0 + Duration::from_secs(60);
        l.check(ip(u32::MAX), later).unwrap();
        assert_eq!(tracked(&l), 1);
        assert_eq!(l.lock().pruning.last, Some(later));
    }

    #[test]
    fn limits_must_be_positive_and_clear_forgets() {
        assert!(RateLimit::new(0, 10).is_err());
        assert!(RateLimit::new(10, 0).is_err());
        let l = AddressLimiter::new(RateLimit::new(1, 1).unwrap());
        let ip: IpAddr = "192.0.2.9".parse().unwrap();
        let t0 = Instant::now();
        assert!(l.check(ip, t0).is_ok());
        assert_eq!(l.check(ip, t0), Err(60), "one token per minute");
        l.clear();
        assert!(l.check(ip, t0).is_ok());
    }
}
