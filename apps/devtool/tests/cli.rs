// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `devtool` binary's refusals, before it touches any service: an Ethereum main-network
//! profile, or Arweave's without its restrictions, is a usage error (exit code 2) whatever else is asked, and outside development (here CI's settings,
//! `APP_ENV=ci`) every scenario is refused with exit code 2, because opening `TEST-` accounts, sending
//! without the relay and not waiting between requests are development conveniences. No service runs;
//! `.env` is never opened (`CI=true` selects `.env.ci`).

use std::process::{Command, Output};

fn devtool(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_devtool"))
        .args(args)
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .env("CI", "true")
        .env_remove("ZKV_CONFIG")
        .output()
        .expect("devtool runs")
}

fn refused(out: &Output, needle: &str) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains(needle), "{stderr}");
    assert!(out.stdout.is_empty(), "nothing ran");
}

#[test]
fn there_is_no_main_network_profile() {
    refused(
        &devtool(&["scenario", "full", "--voters", "8", "--eth", "mainnet"]),
        "no mainnet profile",
    );
    refused(
        &devtool(&[
            "scenario",
            "full",
            "--voters",
            "8",
            "--arweave",
            "arweave-mainnet",
        ]),
        "permanent: it goes with --eth sepolia",
    );
    // Named properly it still stops at the services' settings, which in CI never are the live networks.
    refused(
        &devtool(&[
            "scenario",
            "full",
            "--voters",
            "8",
            "--eth",
            "sepolia",
            "--arweave",
            "arweave-mainnet",
        ]),
        "ETH_PROFILE=anvil",
    );
    // Sepolia only when the services are configured for it, which CI's settings never are.
    refused(
        &devtool(&["scenario", "full", "--voters", "8", "--eth", "sepolia"]),
        "ETH_PROFILE=anvil",
    );
    // The estimate reads a live network: not in CI either (it is no usage error).
    let out = devtool(&["estimate"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("not in CI"));
}

#[test]
fn conveniences_are_refused_outside_development() {
    refused(
        &devtool(&["scenario", "full", "--voters", "8", "--direct"]),
        "only in development",
    );
    // Through the relay and with random waits, the TEST- accounts are still a convenience.
    refused(
        &devtool(&["scenario", "full", "--voters", "8", "--jitter", "2"]),
        "TEST- accounts",
    );
}

/// The trust anchors of a real build never come from seeds on the build machine.
#[test]
fn the_voter_applications_settings_are_written_only_in_development() {
    let out = std::env::temp_dir().join(format!("zkv-voter-config-{}.json", std::process::id()));
    refused(
        &devtool(&["voter-config", "--out", out.to_str().unwrap()]),
        "only in development",
    );
    assert!(!out.exists());
}

#[test]
fn usage_errors_exit_with_2() {
    refused(&devtool(&[]), "usage:");
    refused(
        &devtool(&["scenario", "full", "--voters", "8", "--typo", "1"]),
        "unknown option",
    );
}
