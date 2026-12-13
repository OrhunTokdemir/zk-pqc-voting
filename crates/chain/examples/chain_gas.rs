// SPDX-License-Identifier: MIT OR Apache-2.0

//! Gas of publishing one election on chain, measured on local Anvils under Osaka (mainnet today) and
//! Amsterdam (Sepolia since 2026-10-06) rules, for the sizes of the mock elections (docs/METRICS.md,
//! "Zincir"; docs/decisions.md, "Faz 7", S7.2).
//!
//! - result packet: the measured aggregate proofs (361,446 B merged, 428,950 B single group) with the
//!   signed result and statement around them;
//! - nullifiers: 64 and 1,024, recorded three ways: one slot each (`recordEach`), ascending batches with a
//!   SHA-256 chain and events (`recordBatch`), and events only (a measurement contract with no checks and
//!   no storage, the floor any method could reach).
//!
//! Run: `cd contracts && forge build`, then `cargo run --release -p zk-pqc-voting-chain --example chain_gas`.
//! Prints a Markdown table; costs are at 1 gwei (multiply by the gas price in gwei).
//!
//! Other proof sizes (e.g. the aggregate proof of a measured 1,024-vote election, phase 8) are given as
//! `name=bytes` arguments; they replace the phase 2 sizes:
//! `cargo run --release -p zk-pqc-voting-chain --example chain_gas -- "1024 votes, 32 groups merged=412345"`.

use std::path::{Path, PathBuf};

use alloy::node_bindings::{Anvil, AnvilInstance};
use alloy::primitives::Bytes;
use alloy::signers::local::PrivateKeySigner;
use alloy::sol_types::SolCall;
use zk_pqc_voting_chain::client::Spent;
use zk_pqc_voting_chain::secret::Secret;
use zk_pqc_voting_chain::writer::{self, election_key};
use zk_pqc_voting_chain::{Chain, Contracts, Fork, NullifierMode, Policy, contracts};
use zkv_core::field::Digest;
use zkv_core::profile::EthProfile;
use zkv_core::statement::{ElectionResult, Signed};
use zkv_core::{CHAIN_PACKET_VERSION, ChainPacket, ElectionId};
use zkv_pq_crypto::mldsa::{Seed, SigningKey};

alloy::sol! {
    /// contracts/test/bench/EventOnlyNullifiers.sol: emits the batch, checks and stores nothing.
    function recordBatch(bytes28 electionId, uint32 firstIndex, bytes32[] nullifiers) external;
}

/// The aggregate proofs measured in phase 2 (docs/METRICS.md).
const PROOFS: [(&str, usize); 2] = [("merged (2 groups)", 361_446), ("single group", 428_950)];
const VOTERS: [usize; 2] = [64, 1_024];

/// The proof sizes to write: the `name=bytes` arguments, or [`PROOFS`] when there are none. A malformed
/// argument stops the example with exit code 2 before any Anvil starts.
fn proof_sizes() -> Vec<(String, usize)> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return PROOFS.iter().map(|&(n, l)| (n.to_owned(), l)).collect();
    }
    args.iter()
        .map(|a| {
            a.split_once('=')
                .and_then(|(name, bytes)| Some((name.to_owned(), bytes.trim().parse().ok()?)))
                .unwrap_or_else(|| {
                    eprintln!("chain_gas: {a:?}: expected name=bytes");
                    std::process::exit(2);
                })
        })
        .collect()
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

fn packet(id: ElectionId, proof_len: usize) -> Vec<u8> {
    let key = SigningKey::from_seed(&Seed::from_bytes([9; 32])).unwrap();
    let result = ElectionResult {
        election_id: id,
        tally: vec![600, 380, 44],
        eligible: 1024,
        commitments: 1024,
        valid_ballots: 1024,
        receipt_commitment: Digest::from_bytes(&[5; 32]).unwrap(),
    };
    ChainPacket {
        version: CHAIN_PACKET_VERSION,
        result: Signed::sign(result, &key).unwrap(),
        group_depth: 5,
        groups: 2,
        statement: (0..40).collect(),
        proof: noise(proof_len, proof_len as u64),
    }
    .to_bytes()
    .unwrap()
}

fn nullifiers(n: usize, seed: u64) -> Vec<[u8; 32]> {
    noise(32 * n, seed)
        .chunks(32)
        .map(|c| c.try_into().unwrap())
        .collect()
}

struct Row {
    fork: Fork,
    what: String,
    bytes: Option<usize>,
    spent: Spent,
}

fn max_tx(s: &Spent) -> u64 {
    s.txs.iter().map(|t| t.gas_used).max().unwrap_or(0)
}

async fn node(fork: Fork) -> (AnvilInstance, Chain, Contracts) {
    let anvil = Anvil::new()
        .args(["--hardfork", fork.as_str(), "--gas-limit", "60000000"])
        .try_spawn()
        .expect("anvil (scripts/install-tools foundry)");
    let key: PrivateKeySigner = anvil.keys()[0].clone().into();
    let chain = Chain::connect_with(
        &Secret::new(anvil.endpoint()),
        anvil.chain_id(),
        fork,
        Some(key),
    )
    .await
    .unwrap();
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/out");
    let c = contracts::deploy_all(&chain, &out).await.unwrap();
    (anvil, chain, c)
}

async fn event_only(chain: &Chain, out: &Path, list: &[[u8; 32]], policy: &Policy) -> Spent {
    let bench = contracts::deploy_code(
        chain,
        contracts::artifact_bytecode(out, "EventOnlyNullifiers").unwrap(),
    )
    .await
    .unwrap();
    let id = ElectionId::random().unwrap();
    let sorted = writer::sort_nullifiers(list).unwrap();
    let mut spent = Spent::default();
    for (i, batch) in sorted.chunks(4096).enumerate() {
        let call: Bytes = recordBatchCall {
            electionId: election_key(&id),
            firstIndex: u32::try_from(i * 4096).unwrap(),
            nullifiers: batch.to_vec(),
        }
        .abi_encode()
        .into();
        let gas = chain.estimate(bench, call.clone()).await.unwrap();
        chain
            .send("event only", bench, call, gas, policy, &mut spent)
            .await
            .unwrap();
    }
    spent
}

#[tokio::main]
async fn main() {
    let out: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/out");
    let policy = Policy::unlimited(EthProfile::Anvil);
    let proofs = proof_sizes();
    let mut rows = Vec::new();
    for fork in [Fork::Osaka, Fork::Amsterdam] {
        let (_anvil, chain, c) = node(fork).await;
        for (name, len) in &proofs {
            let id = ElectionId::random().unwrap();
            let bytes = packet(id, *len);
            let n = bytes.len();
            let plan = writer::plan_packet(&chain, &c, &id, bytes).await.unwrap();
            let spent = writer::write_packet(&chain, &c, plan, &policy)
                .await
                .unwrap();
            rows.push(Row {
                fork,
                what: format!("packet, proof {name}"),
                bytes: Some(n),
                spent,
            });
        }
        for voters in VOTERS {
            let list = nullifiers(voters, voters as u64);
            for mode in [NullifierMode::Slots, NullifierMode::Batch] {
                let id = ElectionId::random().unwrap();
                let plan = writer::plan_nullifiers(&chain, &c, &id, &list, mode)
                    .await
                    .unwrap();
                let spent = writer::write_nullifiers(&chain, &c, &plan, &policy)
                    .await
                    .unwrap();
                rows.push(Row {
                    fork,
                    what: format!("{voters} N_e, {}", mode.as_str()),
                    bytes: None,
                    spent,
                });
            }
            let spent = event_only(&chain, &out, &list, &policy).await;
            rows.push(Row {
                fork,
                what: format!("{voters} N_e, event only"),
                bytes: None,
                spent,
            });
        }
    }

    println!("| rules | what | bytes | txs | gas | largest tx | ETH at 1 gwei |");
    println!("|---|---|---:|---:|---:|---:|---:|");
    for r in &rows {
        let gas = r.spent.gas();
        println!(
            "| {} | {} | {} | {} | {} | {} | {:.6} |",
            r.fork.as_str(),
            r.what,
            r.bytes.map_or("".into(), |b| b.to_string()),
            r.spent.txs.len(),
            gas,
            max_tx(&r.spent),
            gas as f64 * 1e-9
        );
    }
}
