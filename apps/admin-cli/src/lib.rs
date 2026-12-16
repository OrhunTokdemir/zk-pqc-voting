// SPDX-License-Identifier: MIT OR Apache-2.0

//! The administration's tool (docs/decisions.md, "Faz 10"). It runs on the administration's own computer
//! and makes every signature an election needs: the manifest, the early end of the preparation, the voting
//! root, the result, and the OHTTP gateway's key configuration.
//!
//! - **The key stays here.** It lives in a password-encrypted file ([`keyfile`]); nothing that is sent
//!   contains it, the password or the file (tests/network.rs records every byte sent and checks). The panel
//!   gets a one-use login link, never the key.
//! - **Nothing is signed blindly.** What the servers send is checked against this computer's own settings
//!   and recomputed where that is possible ([`sign`]), shown on the terminal ([`show`]) and signed only
//!   after the confirmation word. The result is signed after the whole result folder was downloaded and
//!   every proof in it verified here.
//! - The services check each signature themselves; this tool only sends it ([`commands`]).

pub mod args;
pub mod clients;
pub mod commands;
pub mod flow;
pub mod keyfile;
pub mod show;
pub mod sign;
pub mod terminal;
pub mod text;
