// SPDX-License-Identifier: MIT OR Apache-2.0

//! Load measurement of the OHTTP path for an automated mock election on one machine (docs/decisions.md,
//! "Faz 6"; results in docs/METRICS.md).
//!
//! ```text
//! cargo run --release -p zk-pqc-voting-relay-mock --example relay_load -- [voters] [concurrency]
//! ```
//!
//! Defaults: 1,024 voters, 16 at a time. Each voter sends the five requests of a device (permit,
//! commitment, its status, ballot, its status) through the real relay and gateway, padded and
//! encrypted, to stub targets that answer at once: the measurement is the cost of the OHTTP path
//! itself, not of proof verification. All voters come from 127.0.0.1, with the relay's development
//! exemption (`RELAY_RATE_EXEMPT_ADDRS`) and, for comparison, a short run without it.

#[path = "../tests/common/mod.rs"]
mod common;

use std::sync::Arc;

use common::*;
use zkv_net::http::limiter::RateLimit;

/// Peak resident memory of this process (Linux `VmHWM`), in MiB; relay, gateway, stubs and the
/// simulated devices all run in it.
fn peak_rss_mib() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    let kib: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib / 1024.0)
}

fn print(label: &str, r: &LoadReport) {
    println!(
        "{label}: {} voters, {} requests in {:.1} s ({:.1} requests/s); ok {}, rate limited {}, errors {}",
        r.voters,
        r.requests,
        r.seconds,
        r.requests as f64 / r.seconds,
        r.ok,
        r.rate_limited,
        r.errors
    );
}

#[tokio::main]
async fn main() {
    let args: Vec<usize> = std::env::args()
        .skip(1)
        .map(|a| a.parse().expect("usage: relay_load [voters] [concurrency]"))
        .collect();
    let voters = args.first().copied().unwrap_or(1024);
    let concurrency = args.get(1).copied().unwrap_or(16);
    let limit = RateLimit::new(20, 60).unwrap();
    println!(
        "relay_load: {voters} voters, {concurrency} at a time, {} logical CPUs",
        std::thread::available_parallelism().map_or(0, |n| n.get())
    );

    let exempt = Arc::new(
        Net::start(Options {
            relay_limit: limit,
            exempt: "127.0.0.1",
            keep_bodies: false,
            ..Options::default()
        })
        .await,
    );
    let r = simulate(&exempt, device(1), voters, concurrency).await;
    print("with the development exemption", &r);
    if let Some(mib) = peak_rss_mib() {
        println!("peak memory (whole process): {mib:.0} MiB");
    }

    let limited = Arc::new(
        Net::start(Options {
            relay_limit: limit,
            keep_bodies: false,
            ..Options::default()
        })
        .await,
    );
    let r = simulate(&limited, device(1), 16.min(voters), concurrency).await;
    print("without it (production limit 20/60 per address)", &r);
}
