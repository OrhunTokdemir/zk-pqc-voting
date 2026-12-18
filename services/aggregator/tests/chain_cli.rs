// SPDX-License-Identifier: MIT OR Apache-2.0

//! `aggregator chain write|read` on a local Anvil (`make test-chain`): a result folder goes on chain and
//! comes back byte for byte; a second run sends nothing; a folder that does not hold together (another
//! institution, other contract addresses, a result signed by another key) is refused before anything is
//! sent. Only Anvil's public test keys and fixed test seeds are used; there is no network.

use std::path::{Path, PathBuf};

use alloy::node_bindings::{Anvil, AnvilInstance};
use alloy::signers::local::PrivateKeySigner;
use zk_pqc_voting_aggregator::chain_cmd::{self, Command, NULLIFIERS, Paths, SIGNED_RESULT};
use zkv_chain::guard::NoTerminal;
use zkv_chain::secret::Secret;
use zkv_chain::{Chain, Contracts, Flags, Fork, Settings, contracts};
use zkv_circuits::publish::{ELECTION, ElectionFile, FINAL, FORMAT, MANIFEST};
use zkv_core::codec::to_canonical_bytes;
use zkv_core::election::ElectionId;
use zkv_core::field::Digest;
use zkv_core::manifest::{
    ArweaveSettings, Candidate, EthAddress, EthereumSettings, FORMAT_VERSION, Manifest,
    ManifestKeys, NamedAddress, Schedule, SolanaAddress, VoterCriteria,
};
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::statement::{ElectionResult, Signed};
use zkv_pq_crypto::mldsa::{Seed, SigningKey};

use zkv_chain::alloy;

/// Anvil's public test key #0 (not a secret; .env.example).
const ANVIL_KEY: &str = "0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80";

fn key(b: u8) -> SigningKey {
    SigningKey::from_seed(&Seed::from_bytes([b; 32])).unwrap()
}

fn settings(rpc: &str) -> Settings {
    let map: std::collections::BTreeMap<&str, &str> = [
        ("ETH_PROFILE", "anvil"),
        ("ANVIL_RPC_URL", rpc),
        ("ANVIL_PRIVATE_KEY", ANVIL_KEY),
        ("ANVIL_HARDFORK", "osaka"),
        ("SEPOLIA_BUDGET_ETH", "0.1"),
        ("SEPOLIA_MAX_GAS_GWEI", "10"),
        ("MAINNET_BUDGET_ETH", "0"),
        ("MAINNET_MAX_GAS_GWEI", "0"),
        ("NULLIFIER_MODE", "batch"),
    ]
    .into_iter()
    .collect();
    Settings::from_lookup(false, |k| map.get(k).map(|v| (*v).to_owned())).unwrap()
}

fn noise(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x as u8) | 1
        })
        .collect()
}

/// A manifest for the local chain, naming `contracts` and `institution`.
fn manifest(
    id: ElectionId,
    admin: &SigningKey,
    contracts: &Contracts,
    institution: EthAddress,
) -> Manifest {
    Manifest {
        format_version: FORMAT_VERSION,
        election_id: id,
        name: "Zincir testi".into(),
        candidates: vec![
            Candidate {
                number: 1,
                name: "Aday A".into(),
                description: String::new(),
                image: None,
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
            provinces: vec![6],
        },
        schedule: Schedule {
            registration_cutoff: 1_800_000_000,
            preparation_start: 1_800_000_000,
            preparation_end: 1_800_086_400,
            voting_start: 1_800_086_400,
            voting_end: 1_800_172_800,
        },
        tree_depth: 6,
        proof_profile: zkv_core::manifest::ProofProfile::BabyBear4 { group_size: 32 },
        ethereum: EthereumSettings {
            profile: EthProfile::Anvil,
            chain_id: 31_337,
            contracts: contracts
                .named()
                .into_iter()
                .map(|(name, a)| NamedAddress {
                    name: name.into(),
                    address: EthAddress(a.0.0),
                })
                .collect(),
            institution_address: institution,
        },
        arweave: ArweaveSettings {
            profile: ArweaveProfile::Arlocal,
            publisher: SolanaAddress([7; 32]),
        },
        keys: ManifestKeys {
            e_devlet: key(1).public_key().clone(),
            admin: admin.public_key().clone(),
            server: key(3).public_key().clone(),
        },
    }
}

/// Writes a result folder: signed manifest and result, election.json, final.bin/json, nullifiers.
fn folder(dir: &Path, m: Manifest, admin: &SigningKey, result_key: &SigningKey) {
    std::fs::create_dir_all(dir).unwrap();
    let id = m.election_id;
    std::fs::write(
        dir.join(MANIFEST),
        m.sign(admin).unwrap().to_canonical_bytes().unwrap(),
    )
    .unwrap();
    let result = ElectionResult {
        election_id: id,
        tally: vec![38, 24, 2],
        eligible: 64,
        commitments: 64,
        valid_ballots: 64,
        receipt_commitment: Digest::from_bytes(&[5; 32]).unwrap(),
    };
    let signed = Signed::sign(result, result_key).unwrap();
    std::fs::write(
        dir.join(SIGNED_RESULT),
        to_canonical_bytes(&signed).unwrap(),
    )
    .unwrap();
    let statement: Vec<u32> = (0..40).collect();
    let e = ElectionFile {
        format: FORMAT.into(),
        group_depth: 5,
        groups: 2,
        merged: Some(1),
        statement: statement.clone(),
        group_roots: vec!["00".repeat(32); 2],
    };
    std::fs::write(dir.join(ELECTION), serde_json::to_vec(&e).unwrap()).unwrap();
    std::fs::write(
        dir.join(format!("{FINAL}.json")),
        serde_json::to_vec(&statement).unwrap(),
    )
    .unwrap();
    std::fs::write(dir.join(format!("{FINAL}.bin")), noise(60_000, 1)).unwrap();
    std::fs::write(dir.join(NULLIFIERS), noise(64 * 32, 2)).unwrap();
}

struct Env {
    _anvil: AnvilInstance,
    root: PathBuf,
    settings: Settings,
    paths: Paths,
    contracts: Contracts,
}

async fn env() -> Env {
    let anvil = Anvil::new()
        .args(["--hardfork", "osaka", "--gas-limit", "60000000"])
        .try_spawn()
        .expect("anvil (scripts/install-tools foundry)");
    let signer: PrivateKeySigner = anvil.keys()[0].clone().into();
    let chain = Chain::connect_with(
        &Secret::new(anvil.endpoint()),
        31_337,
        Fork::Osaka,
        Some(signer),
    )
    .await
    .unwrap();
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/out");
    let c = contracts::deploy_all(&chain, &out).await.unwrap();
    let root = std::env::temp_dir().join(format!(
        "zkv-chain-cli-{}-{}",
        std::process::id(),
        anvil.port()
    ));
    let deployments = root.join("deployments");
    std::fs::create_dir_all(&deployments).unwrap();
    let mut json = serde_json::json!({ "block": c.from_block, "chain_id": 31_337 });
    for (name, a) in c.named() {
        json[name] = serde_json::Value::String(a.to_string());
    }
    std::fs::write(deployments.join("31337.json"), json.to_string()).unwrap();
    Env {
        settings: settings(&anvil.endpoint()),
        paths: Paths {
            deployments,
            artifacts: out,
        },
        contracts: c,
        root,
        _anvil: anvil,
    }
}

async fn run(env: &Env, cmd: Command) -> Result<String, String> {
    let mut out = Vec::new();
    chain_cmd::run(cmd, &env.settings, &env.paths, &mut NoTerminal, &mut out).await?;
    Ok(String::from_utf8(out).unwrap())
}

fn write(dir: &Path) -> Command {
    Command::Write {
        network: EthProfile::Anvil,
        flags: Flags::default(),
        dir: dir.to_path_buf(),
    }
}

/// Anvil's public test account #0, the institution in these manifests.
fn institution() -> EthAddress {
    "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266"
        .parse()
        .unwrap()
}

#[tokio::test]
#[ignore = "needs anvil and forge build (make test-chain)"]
async fn write_read_back_and_run_again() {
    let env = env().await;
    let admin = key(2);
    let id = ElectionId::random().unwrap();
    let dir = env.root.join("result");
    folder(
        &dir,
        manifest(id, &admin, &env.contracts, institution()),
        &admin,
        &admin,
    );

    let out = run(&env, write(&dir)).await.unwrap();
    assert!(out.contains("read back: identical"), "{out}");
    let again = run(&env, write(&dir)).await.unwrap();
    assert!(again.contains("nothing to send"), "{again}");

    let file = env.root.join("packet.bin");
    let out = run(
        &env,
        Command::Read {
            network: EthProfile::Anvil,
            writer: institution().to_hex(),
            election: id.to_hex(),
            out: Some(file.clone()),
        },
    )
    .await
    .unwrap();
    assert!(
        out.contains("nullifiers: 64 recorded, closed: true"),
        "{out}"
    );
    let expected = chain_cmd::load_folder(&dir).unwrap().packet;
    assert_eq!(std::fs::read(&file).unwrap(), expected);
    std::fs::remove_dir_all(&env.root).unwrap();
}

#[tokio::test]
#[ignore = "needs anvil and forge build (make test-chain)"]
async fn folders_that_do_not_hold_together_are_refused() {
    let env = env().await;
    let admin = key(2);

    // Another institution than the signer.
    let dir = env.root.join("other-institution");
    let m = manifest(
        ElectionId::random().unwrap(),
        &admin,
        &env.contracts,
        EthAddress([9; 20]),
    );
    folder(&dir, m, &admin, &admin);
    let e = run(&env, write(&dir)).await.unwrap_err();
    assert!(e.contains("institution address"), "{e}");

    // Other contract addresses than the deployment.
    let dir = env.root.join("other-contracts");
    let mut fake = env.contracts;
    fake.proof_registry = alloy::primitives::Address::repeat_byte(0x42);
    let m = manifest(ElectionId::random().unwrap(), &admin, &fake, institution());
    folder(&dir, m, &admin, &admin);
    let e = run(&env, write(&dir)).await.unwrap_err();
    assert!(e.contains("not the deployed contract"), "{e}");

    // A result signed by another key than the manifest's admin.
    let dir = env.root.join("other-signer");
    let m = manifest(
        ElectionId::random().unwrap(),
        &admin,
        &env.contracts,
        institution(),
    );
    folder(&dir, m, &admin, &key(4));
    let e = run(&env, write(&dir)).await.unwrap_err();
    assert!(e.contains("admin key"), "{e}");

    std::fs::remove_dir_all(&env.root).unwrap();
}
