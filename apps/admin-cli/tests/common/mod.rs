// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the CLI's tests share: public test keys, a test election, a terminal with prepared answers and a
//! scratch folder.

#![allow(dead_code)] // each test file uses a different subset

pub mod world;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use zeroize::Zeroizing;
use zk_pqc_voting_admin_cli::sign::Trust;
use zk_pqc_voting_admin_cli::terminal::{Terminal, not_confirmed};
use zk_pqc_voting_admin_cli::text::Lang;
use zkv_core::manifest::{
    ArweaveSettings, Candidate, EthAddress, EthereumSettings, FORMAT_VERSION, ImageDigest,
    Manifest, ManifestKeys, NamedAddress, Schedule, SolanaAddress, VoterCriteria, contract,
};
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::{ElectionId, Secret};
use zkv_pq_crypto::mldsa::{Seed, SigningKey};

pub const START: u64 = 1_800_000_000; // 2027-01-15
/// The administration's seed and password in these tests (public test values). The test that records what
/// is sent looks for both.
pub const ADMIN_SEED: [u8; 32] = [
    0x9C, 0x41, 0xE7, 0x1B, 0x5A, 0xD3, 0x08, 0x76, 0xF2, 0x2D, 0xB8, 0x63, 0x94, 0x0F, 0xCA, 0x35,
    0x7E, 0xA1, 0x56, 0xEB, 0x10, 0x8D, 0x49, 0xB4, 0x23, 0xDC, 0x6F, 0x92, 0x05, 0xF8, 0x3A, 0xC7,
];
pub const PASSWORD: &str = "test only: Parola-9c41";
/// Anvil's public test account #0.
pub const INSTITUTION: &str = "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266";
/// The voters' shared picture-less candidate 2, and candidate 1's picture (the project's test fixture).
pub const PICTURE: &[u8] = include_bytes!("../../../../crates/api/fixtures/cat-orange.jpg");

/// Public test keys from fixed seeds: 1 = e-Devlet, 3 = voting server.
pub fn key(b: u8) -> SigningKey {
    SigningKey::from_seed(&Seed::from_bytes([b; 32])).unwrap()
}

pub fn admin() -> SigningKey {
    SigningKey::from_seed(&Seed::from_bytes(ADMIN_SEED)).unwrap()
}

pub fn voter(b: u8) -> Secret {
    Secret::from_bytes([b; 32])
}

pub fn trust() -> Trust {
    Trust {
        admin: admin().public_key().clone(),
        e_devlet: key(1).public_key().clone(),
        server: key(3).public_key().clone(),
        eth_profile: EthProfile::Anvil,
        arweave_profile: ArweaveProfile::Arlocal,
    }
}

pub fn schedule() -> Schedule {
    Schedule {
        registration_cutoff: START + 3_600,
        preparation_start: START + 7_200,
        preparation_end: START + 10_800,
        voting_start: START + 14_400,
        voting_end: START + 18_000,
    }
}

pub fn manifest() -> Manifest {
    Manifest {
        format_version: FORMAT_VERSION,
        election_id: ElectionId::from_bytes(&[5; 28]).unwrap(),
        name: "İmza aracı testi".into(),
        candidates: vec![
            Candidate {
                number: 1,
                name: "Aday A".into(),
                description: "Birinci aday".into(),
                image: Some(ImageDigest::of(PICTURE)),
            },
            Candidate {
                number: 2,
                name: "Aday B".into(),
                description: String::new(),
                image: None,
            },
        ],
        blank_vote: true,
        voter_criteria: VoterCriteria {
            min_age: 18,
            max_age: None,
            provinces: vec![],
        },
        schedule: schedule(),
        tree_depth: 3,
        proof_profile: zkv_core::manifest::ProofProfile::BabyBear4 { group_size: 4 },
        ethereum: EthereumSettings {
            profile: EthProfile::Anvil,
            chain_id: 31_337,
            contracts: vec![NamedAddress {
                name: contract::PROOF_REGISTRY.into(),
                address: EthAddress([0x22; 20]),
            }],
            institution_address: INSTITUTION.parse().unwrap(),
        },
        arweave: ArweaveSettings {
            profile: ArweaveProfile::Arlocal,
            publisher: SolanaAddress([7; 32]),
        },
        keys: ManifestKeys {
            e_devlet: key(1).public_key().clone(),
            admin: admin().public_key().clone(),
            server: key(3).public_key().clone(),
        },
    }
}

/// A terminal that answers by itself and remembers what it was shown.
pub struct Scripted {
    pub lines: Vec<String>,
    pub password: &'static str,
    /// Whether the confirmation word is typed.
    pub confirms: bool,
    /// The words asked for.
    pub asked: Vec<String>,
}

impl Scripted {
    pub fn new() -> Self {
        Self {
            lines: Vec::new(),
            password: PASSWORD,
            confirms: true,
            asked: Vec::new(),
        }
    }

    pub fn refusing() -> Self {
        Self {
            confirms: false,
            ..Self::new()
        }
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    #[track_caller]
    pub fn shows(&self, text: &str) {
        assert!(self.text().contains(text), "{text:?} in:\n{}", self.text());
    }
}

impl Terminal for Scripted {
    fn say(&mut self, line: &str) {
        self.lines.push(line.to_owned());
    }

    fn password(&mut self, _: &str) -> Result<Zeroizing<String>, String> {
        Ok(Zeroizing::new(self.password.to_owned()))
    }

    fn confirm(&mut self, lang: Lang, word: &str) -> Result<(), String> {
        self.asked.push(word.to_owned());
        if self.confirms {
            Ok(())
        } else {
            Err(not_confirmed(lang))
        }
    }

    fn wait_for_enter(&mut self) -> Result<(), String> {
        Err("nobody is at the terminal".into())
    }
}

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A folder of one test, removed at its end.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "zkv-admin-cli-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
