// SPDX-License-Identifier: MIT OR Apache-2.0

//! The administration's tool (docs/decisions.md, "Faz 10"). It runs on the administration's own computer
//! and makes every signature an election needs: the manifest, the early end of the preparation, the voting
//! root, the result, and the OHTTP gateway's key configuration.
//!
//! - **The key stays here.** It lives in a password-encrypted file ([`keyfile`]); nothing that is sent
//!   contains it, the password or the file (tests/network.rs and tests/panel.rs record every byte sent and
//!   check). The panel ([`panel`]) runs in this program and gets neither.
//! - **Nothing is signed blindly.** What the servers send is checked against this computer's own settings
//!   and recomputed where that is possible ([`sign`]), shown ([`show`]) and signed only after the
//!   confirmation: a word on the terminal ([`commands`]), or a button in the panel. The result is signed after the whole result folder was downloaded and
//!   every proof in it verified here.
//! - The services check each signature themselves; this tool only sends it ([`flow`]).

pub mod args;
pub mod clients;
pub mod commands;
pub mod flow;
pub mod keyfile;
pub mod panel;
pub mod show;
pub mod sign;
pub mod terminal;
pub mod text;
