// SPDX-License-Identifier: MIT OR Apache-2.0

//! Who may send a voter's anonymous requests, and how fast (docs/decisions.md, "Faz 6", "Ağ geçidi ve
//! kimliksiz uçlar"; "Dolgu, hız sınırı, zamanlama").
//!
//! Outside development the voter's `POST`s (permit, commitment, ballot and their status queries) are
//! accepted only from the OHTTP gateway's addresses. A device that connected directly would show its own
//! IP address to the service, which is exactly what the relay is there to prevent; refusing such requests
//! means a misconfigured client fails loudly instead of quietly losing its anonymity.
//!
//! Two limits apply ([`VoterAccess`]):
//!
//! - **gateway addresses** share one high ceiling: they carry every voter's traffic, and the relay has
//!   already limited each voter's own address. The ceiling only protects the service from a runaway
//!   gateway.
//! - **every other address** (direct connections, allowed in development only) gets the strict
//!   per-address limit, the same one the relay applies to each voter.

use std::net::IpAddr;
use std::time::Instant;

use super::limiter::{AddressLimiter, RateLimit};

/// A set of exact IP addresses, from a comma-separated list such as `127.0.0.1, ::1`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PeerAllowList(Vec<IpAddr>);

impl PeerAllowList {
    /// Parses the list. Only addresses: no host names (they would be resolved once and then go stale) and
    /// no ranges (a gateway is a handful of known machines). An empty list allows nobody.
    pub fn parse(list: &str) -> Result<Self, String> {
        let mut addrs = Vec::new();
        for entry in list.split(',').map(str::trim).filter(|e| !e.is_empty()) {
            let ip: IpAddr = entry
                .parse()
                .map_err(|_| format!("address list: {entry:?} is not an IP address"))?;
            addrs.push(ip.to_canonical());
        }
        Ok(Self(addrs))
    }

    /// Whether `ip` is on the list. An IPv4 address that arrives as IPv4-mapped IPv6 (`::ffff:a.b.c.d`,
    /// as on a dual-stack socket) matches its IPv4 form.
    pub fn contains(&self, ip: IpAddr) -> bool {
        self.0.contains(&ip.to_canonical())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Why a voter request was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Not from a gateway address, and direct requests are not accepted (outside development).
    NotFromGateway,
    /// Over the limit; retry after this many seconds.
    RateLimited(u64),
}

/// The access rule of a service's voter endpoints.
pub struct VoterAccess {
    gateways: PeerAllowList,
    /// Whether addresses outside `gateways` may send voter requests at all (development only).
    allow_direct: bool,
    gateway_limit: AddressLimiter,
    direct_limit: AddressLimiter,
}

impl VoterAccess {
    /// `allow_direct` must be `false` outside development; the services derive it from `APP_ENV`.
    pub fn new(
        gateways: PeerAllowList,
        allow_direct: bool,
        gateway_limit: RateLimit,
        direct_limit: RateLimit,
    ) -> Self {
        Self {
            gateways,
            allow_direct,
            gateway_limit: AddressLimiter::new(gateway_limit),
            direct_limit: AddressLimiter::new(direct_limit),
        }
    }

    /// Admits one request from `peer` at `now`, or says why not.
    pub fn check(&self, peer: IpAddr, now: Instant) -> Result<(), Refusal> {
        if self.gateways.contains(peer) {
            self.gateway_limit
                .check(peer, now)
                .map_err(Refusal::RateLimited)
        } else if self.allow_direct {
            self.direct_limit
                .check(peer, now)
                .map_err(Refusal::RateLimited)
        } else {
            Err(Refusal::NotFromGateway)
        }
    }

    /// Admits one request that is not a voter request (the administration's `POST`s) from `peer`: the
    /// strict per-address limit, whatever the address. `Err(seconds)` if over it.
    pub fn check_direct(&self, peer: IpAddr, now: Instant) -> Result<(), u64> {
        self.direct_limit.check(peer, now)
    }

    /// Reads the rule from configuration keys with the service's `prefix` (`VOTING`, `EDEVLET`):
    /// `{prefix}_GATEWAY_ADDRS`, `{prefix}_GATEWAY_RATE_BURST`, `{prefix}_GATEWAY_RATE_PER_MINUTE`,
    /// `{prefix}_RATE_BURST` and `{prefix}_RATE_PER_MINUTE`. `dev` (from `APP_ENV`) allows direct
    /// requests; outside development an empty gateway list is refused, as it would refuse every voter.
    pub fn from_settings(
        get: impl Fn(&str) -> Option<String>,
        prefix: &str,
        dev: bool,
    ) -> Result<Self, String> {
        let number = |suffix: &str| -> Result<u32, String> {
            let key = format!("{prefix}_{suffix}");
            get(&key)
                .ok_or_else(|| format!("{key}: not set"))?
                .trim()
                .parse()
                .map_err(|_| format!("{key}: not a number"))
        };
        let gateways =
            PeerAllowList::parse(&get(&format!("{prefix}_GATEWAY_ADDRS")).unwrap_or_default())
                .map_err(|e| format!("{prefix}_GATEWAY_ADDRS: {e}"))?;
        if gateways.is_empty() && !dev {
            return Err(format!(
                "{prefix}_GATEWAY_ADDRS: empty; outside development voter requests come only from the OHTTP gateway"
            ));
        }
        let gateway_limit = RateLimit::new(
            number("GATEWAY_RATE_BURST")?,
            number("GATEWAY_RATE_PER_MINUTE")?,
        )?;
        let direct_limit = RateLimit::new(number("RATE_BURST")?, number("RATE_PER_MINUTE")?)?;
        Ok(Self::new(gateways, dev, gateway_limit, direct_limit))
    }

    /// Whether addresses outside the gateway list are accepted.
    pub fn allows_direct(&self) -> bool {
        self.allow_direct
    }

    /// Forgets every bucket (tests that send many requests on purpose).
    pub fn clear(&self) {
        self.gateway_limit.clear();
        self.direct_limit.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn allow_lists_parse_exact_addresses() {
        let l = PeerAllowList::parse(" 127.0.0.1, ::1 ,192.0.2.7").unwrap();
        assert!(l.contains(ip("127.0.0.1")));
        assert!(l.contains(ip("::1")));
        assert!(
            l.contains(ip("::ffff:192.0.2.7")),
            "IPv4-mapped IPv6 matches"
        );
        assert!(!l.contains(ip("127.0.0.2")));
        assert!(PeerAllowList::parse("").unwrap().is_empty());
        for bad in ["localhost", "10.0.0.0/8", "1.2.3", "127.0.0.1:80"] {
            assert!(PeerAllowList::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn gateways_share_a_high_ceiling_and_direct_peers_a_strict_limit() {
        let gateways = PeerAllowList::parse("192.0.2.1").unwrap();
        let high = RateLimit::new(100, 100).unwrap();
        let strict = RateLimit::new(2, 2).unwrap();
        let t0 = Instant::now();

        // Outside development: only the gateway.
        let prod = VoterAccess::new(gateways.clone(), false, high, strict);
        assert!(!prod.allows_direct());
        for _ in 0..100 {
            assert_eq!(prod.check(ip("192.0.2.1"), t0), Ok(()));
        }
        assert!(matches!(
            prod.check(ip("192.0.2.1"), t0),
            Err(Refusal::RateLimited(_))
        ));
        assert_eq!(
            prod.check(ip("198.51.100.4"), t0),
            Err(Refusal::NotFromGateway)
        );

        // Development: direct peers too, each under the strict limit.
        let dev = VoterAccess::new(gateways, true, high, strict);
        assert_eq!(dev.check(ip("198.51.100.4"), t0), Ok(()));
        assert_eq!(dev.check(ip("198.51.100.4"), t0), Ok(()));
        assert_eq!(
            dev.check(ip("198.51.100.4"), t0),
            Err(Refusal::RateLimited(30))
        );
        assert_eq!(dev.check(ip("198.51.100.5"), t0), Ok(()));
        // The gateway's ceiling is separate from the direct buckets.
        assert_eq!(dev.check(ip("192.0.2.1"), t0), Ok(()));
        dev.clear();
        assert_eq!(dev.check(ip("198.51.100.4"), t0), Ok(()));
        // The administration's requests: the strict limit, even outside development.
        assert_eq!(prod.check_direct(ip("198.51.100.4"), t0), Ok(()));
        assert_eq!(prod.check_direct(ip("198.51.100.4"), t0), Ok(()));
        assert_eq!(prod.check_direct(ip("198.51.100.4"), t0), Err(30));
    }

    #[test]
    fn settings_are_read_and_checked() {
        let settings = |addrs: &'static str| {
            move |key: &str| -> Option<String> {
                match key {
                    "VOTING_GATEWAY_ADDRS" => Some(addrs.into()),
                    "VOTING_GATEWAY_RATE_BURST" => Some("600".into()),
                    "VOTING_GATEWAY_RATE_PER_MINUTE" => Some("6000".into()),
                    "VOTING_RATE_BURST" => Some("20".into()),
                    "VOTING_RATE_PER_MINUTE" => Some("60".into()),
                    _ => None,
                }
            }
        };
        let a = VoterAccess::from_settings(settings("127.0.0.1"), "VOTING", false).unwrap();
        assert!(!a.allows_direct());
        assert!(
            VoterAccess::from_settings(settings("127.0.0.1"), "VOTING", true)
                .unwrap()
                .allows_direct()
        );
        // Outside development an empty list would refuse every voter.
        let e = VoterAccess::from_settings(settings(""), "VOTING", false)
            .err()
            .unwrap();
        assert!(e.starts_with("VOTING_GATEWAY_ADDRS"), "{e}");
        assert!(VoterAccess::from_settings(settings(""), "VOTING", true).is_ok());
        assert!(VoterAccess::from_settings(settings("gateway.local"), "VOTING", true).is_err());
        assert!(
            VoterAccess::from_settings(settings("127.0.0.1"), "EDEVLET", true).is_err(),
            "missing keys"
        );
    }
}
