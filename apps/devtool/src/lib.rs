// SPDX-License-Identifier: MIT OR Apache-2.0

//! devtool: whole elections with fake voters on one machine, for tests and measurements.
//!
//! The system is for real voters; tests and measurements use devtool's fake voters (8, 64, 1,024). A
//! fake voter's device sends the same requests, proofs and checks as the voter application, through the
//! relay by default. Single-machine conveniences work only in development ([`args`]), and devtool has no
//! main-network profile at all.
//!
//! - [`args`]: the command line, the network rules and the development-only conveniences.
//! - [`scenario`]: `scenario full`, from the accounts to the end checks.
//! - [`device`]: one fake voter's requests and checks; [`admin`]: the administration's part; [`survey`]: the
//!   survey after the result.
//!   [`panel`]: the same part done by a person in the panel.
//! - [`profile`]: what a run does differently in the BabyBear⁴ and BabyBear⁸ proof profiles.
//! - [`net`]: relay (OHTTP) and direct clients; [`arweave`]: reading the items back from ArLocal.
//! - [`limits`], [`stats`], [`store`]: concurrency, timings, private files.
//! - [`report`] with [`charts`], [`tables`], [`runinfo`], [`spending`]: the run's public files and the
//!   experiment report (`run.json`, `spending.json`, `summary.md`, CSV files, SVG charts, `report.html`);
//!   [`paper`]: Markdown tables over several reports for the written report.
//! - [`voter_config`]: the public keys and addresses for a development build of the voter application.

pub mod admin;
pub mod args;
pub mod arweave;
pub mod charts;
pub mod device;
pub mod estimate;
pub mod guest;
pub mod limits;
pub mod net;
pub mod panel;
pub mod paper;
pub mod profile;
pub mod report;
pub mod runinfo;
pub mod scenario;
pub mod spending;
pub mod stats;
pub mod store;
pub mod survey;
pub mod tables;
pub mod voter_config;
