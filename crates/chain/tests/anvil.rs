// SPDX-License-Identifier: MIT OR Apache-2.0

//! The chain layer against real local nodes (`make test-chain`: builds the contracts with Foundry, then
//! runs these `#[ignore]`d tests; each starts its own Anvil on a free port). Only Anvil's public test
//! keys are used.
//!
//! - the packet goes on chain and comes back byte for byte, under Osaka and Amsterdam rules;
//! - a cut-off write resumes; a second run sends nothing;
//! - writers are kept apart: another account's record under the same election id is never read;
//! - the budget and the gas price cap stop a write before anything is sent (block number and nonce
//!   unchanged);
//! - the mainnet profile does not run without its caps, flags, a terminal and the typed word, even
//!   against a node that says it is chain 1; with all of them it signs through `cast` (keystore);
//! - nullifiers in both modes, with resume and the checks of the reader;
//! - the anvil-fork preview copies a local Anvil and sends nothing to it;
//! - a node that dropped its old events: a cut-off write still resumes from what the node has, and the plan says
//!   from which block on.

use std::path::{Path, PathBuf};

use alloy::node_bindings::{Anvil, AnvilInstance};
use alloy::primitives::{Address, Bytes};
use alloy::providers::Provider;
use alloy::signers::local::PrivateKeySigner;
use alloy::sol_types::SolCall;
use zk_pqc_voting_chain::cast::Wallet;
use zk_pqc_voting_chain::client::Spent;
use zk_pqc_voting_chain::contracts::bindings::INullifierRegistry;
use zk_pqc_voting_chain::guard::{Confirm, NoTerminal};
use zk_pqc_voting_chain::preview::{self, PreviewInput};
use zk_pqc_voting_chain::profile::{AddressOverrides, Settings};
use zk_pqc_voting_chain::secret::Secret;
use zk_pqc_voting_chain::writer::{self, election_key};
use zk_pqc_voting_chain::{
    Chain, Contracts, Error, Flags, Fork, NullifierMode, Policy, contracts, reader,
};
use zkv_core::field::Digest;
use zkv_core::profile::EthProfile;
use zkv_core::statement::{ElectionResult, Signed};
use zkv_core::{CHAIN_PACKET_VERSION, ChainPacket, ElectionId};
use zkv_pq_crypto::mldsa::{Seed, SigningKey};

/// Anvil's public test key #0 (not a secret; .env.example).
const ANVIL_KEY: &str = "0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80";
/// Anvil's public test key #1, put in a throwaway keystore for the mainnet signing path.
const ANVIL_KEY_1: &str = "0x59c6995e998f97a5a0044966f0945389dc9e86dae88c7a8412f4603b6b78690d";

fn out_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/out")
}

/// A local Anvil with today's 60 M block gas limit (mainnet and Sepolia).
fn spawn(fork: Fork, extra: &[&str]) -> AnvilInstance {
    Anvil::new()
        .args(["--hardfork", fork.as_str(), "--gas-limit", "60000000"])
        .args(extra.iter().copied())
        .try_spawn()
        .expect("anvil must be installed (scripts/install-tools foundry)")
}

async fn connect(anvil: &AnvilInstance, key: usize, fork: Fork) -> Chain {
    let signer: PrivateKeySigner = anvil.keys()[key].clone().into();
    Chain::connect_with(
        &Secret::new(anvil.endpoint()),
        anvil.chain_id(),
        fork,
        Some(signer),
    )
    .await
    .unwrap()
}

/// Deterministic bytes that look like a proof (few zeros, like field elements).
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

/// A signed packet with a `proof_len`-byte proof.
fn packet(election: ElectionId, proof_len: usize, seed: u64) -> Vec<u8> {
    let key = SigningKey::from_seed(&Seed::from_bytes([9; 32])).unwrap();
    let result = ElectionResult {
        election_id: election,
        tally: vec![38, 24, 2],
        eligible: 64,
        commitments: 64,
        valid_ballots: 64,
        receipt_commitment: Digest::from_bytes(&[5; 32]).unwrap(),
    };
    ChainPacket {
        version: CHAIN_PACKET_VERSION,
        result: Signed::sign(result, &key).unwrap(),
        group_depth: 5,
        groups: 2,
        statement: (0..40).collect(),
        proof: noise(proof_len, seed),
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

fn unlimited() -> Policy {
    Policy::unlimited(EthProfile::Anvil)
}

async fn write(
    chain: &Chain,
    c: &Contracts,
    id: &ElectionId,
    bytes: Vec<u8>,
    policy: &Policy,
) -> Result<Spent, Error> {
    let plan = writer::plan_packet(chain, c, id, bytes).await?;
    writer::write_packet(chain, c, plan, policy).await
}

/// Block number and the nonce of `who`: both must stay put when a guard refuses.
async fn state(chain: &Chain, who: Address) -> (u64, u64) {
    let p = chain.provider();
    (
        p.get_block_number().await.unwrap(),
        p.get_transaction_count(who).await.unwrap(),
    )
}

async fn round_trip(fork: Fork) {
    let anvil = spawn(fork, &[]);
    let chain = connect(&anvil, 0, fork).await;
    let c = contracts::deploy_all(&chain, &out_dir()).await.unwrap();
    let id = ElectionId::random().unwrap();
    let bytes = packet(id, 100_000, 1);

    let spent = write(&chain, &c, &id, bytes.clone(), &unlimited())
        .await
        .unwrap();
    let chunks = bytes.len().div_ceil(zk_pqc_voting_chain::plan::CHUNK);
    assert_eq!(spent.txs.len(), chunks.div_ceil(fork.chunks_per_tx()) + 1);

    let read = reader::read_packet(&chain, &c, chain.sender().unwrap(), &id)
        .await
        .unwrap();
    assert_eq!(read.bytes, bytes);
    assert_eq!(read.packet.election_id(), &id);

    // A second run finds the record and sends nothing.
    let again = writer::plan_packet(&chain, &c, &id, bytes).await.unwrap();
    assert_eq!(again.txs(), 0);

    // The writer's transactions are found by their events, newest first, with what they cost.
    let who = chain.sender().unwrap();
    let recent = reader::recent_transactions(&chain, &c, who, 100)
        .await
        .unwrap();
    let sent: Vec<_> = spent
        .txs
        .iter()
        .rev()
        .map(|t| (t.hash, t.fee_wei))
        .collect();
    let seen: Vec<_> = recent
        .iter()
        .map(|t| (t.hash, t.fee_wei.unwrap()))
        .collect();
    assert_eq!(seen, sent);
    assert!(recent.iter().all(|t| t.election == Some(id)));
    let newest = reader::recent_transactions(&chain, &c, who, 1)
        .await
        .unwrap();
    assert_eq!(newest, recent[..1]);
    let nobody = Address::repeat_byte(7);
    assert!(
        reader::recent_transactions(&chain, &c, nobody, 100)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
#[ignore = "needs anvil and forge build (make test-chain)"]
async fn packet_round_trip_osaka() {
    round_trip(Fork::Osaka).await;
}

#[tokio::test]
#[ignore = "needs anvil and forge build (make test-chain)"]
async fn packet_round_trip_amsterdam() {
    round_trip(Fork::Amsterdam).await;
}

#[tokio::test]
#[ignore = "needs anvil and forge build (make test-chain)"]
async fn budget_cuts_a_write_off_and_the_next_run_resumes() {
    let anvil = spawn(Fork::Osaka, &[]);
    let chain = connect(&anvil, 0, Fork::Osaka).await;
    let c = contracts::deploy_all(&chain, &out_dir()).await.unwrap();
    let id = ElectionId::random().unwrap();
    let bytes = packet(id, 150_000, 2); // 7 chunks: 4 write transactions (2+2+2+1) + register

    let plan = writer::plan_packet(&chain, &c, &id, bytes.clone())
        .await
        .unwrap();
    let first = plan.batches[0].1;
    // Exactly the first transaction's estimate at today's price, with the guard's 20 % margin: the first
    // write goes through, the second does not fit what is left (the base fee falls at most 12.5 % per
    // block, far less than what the first one spent).
    let price = chain.provider().get_gas_price().await.unwrap();
    let budget = zk_pqc_voting_chain::guard::margin(u128::from(first) * price);
    let settings = settings(&[]);
    let policy = Policy::new(
        &settings,
        EthProfile::Anvil,
        Flags {
            budget_wei: Some(budget),
            ..Flags::default()
        },
    )
    .unwrap();
    let err = writer::write_packet(&chain, &c, plan, &policy)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::OverBudget { .. }), "{err}");

    // The next run keeps the pointers already written (checked against their chunks) and finishes.
    let resumed = writer::plan_packet(&chain, &c, &id, bytes.clone())
        .await
        .unwrap();
    assert_eq!(
        resumed.found.len(),
        2,
        "one transaction of two chunks went through"
    );
    assert_eq!(resumed.batches.len(), 3);
    writer::write_packet(&chain, &c, resumed, &unlimited())
        .await
        .unwrap();
    let read = reader::read_packet(&chain, &c, chain.sender().unwrap(), &id)
        .await
        .unwrap();
    assert_eq!(read.bytes, bytes);
}

/// A JSON-RPC proxy on 127.0.0.1 in front of `upstream` that has no events of blocks before `first`, like a
/// pruned public node (EIP-4444): `eth_getLogs` from an earlier block gets error 4444, the rest passes.
async fn pruned_node(upstream: String, first: u64) -> String {
    use http_body_util::{BodyExt, Full};
    use hyper::body::{Bytes as Body, Incoming};
    use hyper::{Request, Response};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let client = alloy::transports::http::reqwest::Client::new();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (client, upstream) = (client.clone(), upstream.clone());
            let serve = hyper::service::service_fn(move |req: Request<Incoming>| {
                let (client, upstream) = (client.clone(), upstream.clone());
                async move {
                    let body = req.into_body().collect().await.unwrap().to_bytes();
                    let call: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    let from = call["params"][0]["fromBlock"]
                        .as_str()
                        .and_then(|h| u64::from_str_radix(h.trim_start_matches("0x"), 16).ok());
                    let gone = call["method"] == "eth_getLogs" && from.is_some_and(|b| b < first);
                    let answer = if gone {
                        Body::from(
                            serde_json::json!({"jsonrpc": "2.0", "id": call["id"], "error":
                                {"code": 4444, "message": "pruned history unavailable"}})
                            .to_string(),
                        )
                    } else {
                        let r = client.post(&upstream).body(body.to_vec());
                        let r = r.header("content-type", "application/json").send().await;
                        r.unwrap().bytes().await.unwrap()
                    };
                    Ok::<_, std::convert::Infallible>(Response::new(Full::new(answer)))
                }
            });
            tokio::spawn(
                hyper::server::conn::http1::Builder::new()
                    .serve_connection(hyper_util::rt::TokioIo::new(stream), serve),
            );
        }
    });
    url
}

#[tokio::test]
#[ignore = "needs anvil and forge build (make test-chain)"]
async fn a_write_resumes_on_a_node_without_old_events() {
    let anvil = spawn(Fork::Osaka, &[]);
    let direct = connect(&anvil, 0, Fork::Osaka).await;
    let c = contracts::deploy_all(&direct, &out_dir()).await.unwrap();
    // The deployment is far behind what the node keeps, as on Sepolia after a day and a half.
    let mine = |n: u64| {
        let p = direct.provider().clone();
        async move {
            p.raw_request::<_, ()>("anvil_mine".into(), [n])
                .await
                .unwrap()
        }
    };
    mine(25_000).await;
    let id = ElectionId::random().unwrap();
    let bytes = packet(id, 150_000, 2); // 7 chunks
    let whole = writer::plan_packet(&direct, &c, &id, bytes.clone())
        .await
        .unwrap();
    assert_eq!(whole.history_from, None, "this node has every event");

    let kept_from = direct.provider().get_block_number().await.unwrap() - 3_000;
    let url = pruned_node(anvil.endpoint(), kept_from).await;
    let key: PrivateKeySigner = anvil.keys()[0].clone().into();
    let pruned = Chain::connect_with(&Secret::new(url), 31_337, Fork::Osaka, Some(key))
        .await
        .unwrap();
    // The first transaction goes through, the budget stops the second.
    let plan = writer::plan_packet(&pruned, &c, &id, bytes.clone())
        .await
        .unwrap();
    let from = plan.history_from.expect("the node said its history is cut");
    assert!((kept_from..kept_from + 500).contains(&from), "{from}");
    let price = pruned.gas_price().await.unwrap();
    let first = u128::from(plan.batches[0].1) * price;
    let mut policy = unlimited();
    policy.budget_wei = Some(zk_pqc_voting_chain::guard::margin(first));
    let err = writer::write_packet(&pruned, &c, plan, &policy).await;
    assert!(matches!(err, Err(Error::OverBudget { .. })), "{err:?}");
    // Its two chunks are recent, so they are found: nothing is paid twice.
    let resumed = writer::plan_packet(&pruned, &c, &id, bytes.clone())
        .await
        .unwrap();
    assert_eq!((resumed.found.len(), resumed.batches.len()), (2, 3));
    writer::write_packet(&pruned, &c, resumed, &unlimited())
        .await
        .unwrap();
    let read = reader::read_packet(&pruned, &c, pruned.sender().unwrap(), &id)
        .await
        .unwrap();
    assert_eq!(read.bytes, bytes);
    // The wallet page's list shows what the node still has instead of failing.
    let recent = reader::recent_transactions(&pruned, &c, pruned.sender().unwrap(), 50)
        .await
        .unwrap();
    assert_eq!(recent.len(), 5);
}

#[tokio::test]
#[ignore = "needs anvil and forge build (make test-chain)"]
async fn budget_and_price_cap_refuse_before_anything_is_sent() {
    let anvil = spawn(Fork::Osaka, &[]);
    let chain = connect(&anvil, 0, Fork::Osaka).await;
    let c = contracts::deploy_all(&chain, &out_dir()).await.unwrap();
    let id = ElectionId::random().unwrap();
    let me = chain.sender().unwrap();
    let before = state(&chain, me).await;

    let settings = settings(&[]);
    let tiny_budget = Policy::new(
        &settings,
        EthProfile::Anvil,
        Flags {
            budget_wei: Some(1),
            ..Flags::default()
        },
    )
    .unwrap();
    let err = write(&chain, &c, &id, packet(id, 30_000, 3), &tiny_budget)
        .await
        .unwrap_err();
    assert!(
        matches!(&err, Error::OverBudget { message, .. } if message.contains("budget")),
        "{err}"
    );
    assert_eq!(state(&chain, me).await, before);

    let low_cap = Policy::new(
        &settings,
        EthProfile::Anvil,
        Flags {
            max_fee_wei: Some(1),
            ..Flags::default()
        },
    )
    .unwrap();
    let err = write(&chain, &c, &id, packet(id, 30_000, 3), &low_cap)
        .await
        .unwrap_err();
    assert!(
        matches!(&err, Error::Refused(m) if m.contains("cap")),
        "{err}"
    );
    assert_eq!(state(&chain, me).await, before);
}

#[tokio::test]
#[ignore = "needs anvil and forge build (make test-chain)"]
async fn writers_are_kept_apart() {
    let anvil = spawn(Fork::Osaka, &[]);
    let institution = connect(&anvil, 0, Fork::Osaka).await;
    let stranger = connect(&anvil, 1, Fork::Osaka).await;
    let c = contracts::deploy_all(&institution, &out_dir())
        .await
        .unwrap();
    let id = ElectionId::random().unwrap();

    // The stranger writes first, under the same (public) election id.
    let fake = packet(id, 20_000, 66);
    write(&stranger, &c, &id, fake.clone(), &unlimited())
        .await
        .unwrap();
    let theirs = institution.sender().unwrap();
    assert!(matches!(
        reader::read_packet(&institution, &c, theirs, &id).await,
        Err(Error::NotFound(_))
    ));

    let real = packet(id, 20_000, 1);
    write(&institution, &c, &id, real.clone(), &unlimited())
        .await
        .unwrap();
    assert_eq!(
        reader::read_packet(&institution, &c, theirs, &id)
            .await
            .unwrap()
            .bytes,
        real
    );
    let stranger_address = stranger.sender().unwrap();
    assert_eq!(
        reader::read_packet(&institution, &c, stranger_address, &id)
            .await
            .unwrap()
            .bytes,
        fake
    );
    // A different packet under the same writer and election is refused.
    assert!(matches!(
        writer::plan_packet(&institution, &c, &id, fake).await,
        Err(Error::Mismatch(_))
    ));
}

/// The configuration, with Anvil's defaults (as `.env.example`) and overrides.
fn settings(over: &[(&str, &str)]) -> Settings {
    let base = [
        ("ETH_PROFILE", "anvil"),
        ("ANVIL_RPC_URL", "http://127.0.0.1:8545"),
        ("ANVIL_PRIVATE_KEY", ANVIL_KEY),
        ("ANVIL_HARDFORK", "osaka"),
        ("SEPOLIA_BUDGET_ETH", "0.1"),
        ("SEPOLIA_MAX_GAS_GWEI", "10"),
        ("MAINNET_SIGNER", "keystore"),
        ("MAINNET_KEYSTORE_PATH", "/nonexistent/key"),
        ("MAINNET_BUDGET_ETH", "0"),
        ("MAINNET_MAX_GAS_GWEI", "0"),
    ];
    let map: std::collections::BTreeMap<String, String> = base
        .iter()
        .chain(over.iter())
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    Settings::from_lookup(false, |k| map.get(k).cloned()).unwrap()
}

struct Says(&'static str);
impl Confirm for Says {
    fn ask(&mut self, _: &str) -> Option<String> {
        Some(self.0.to_owned())
    }
}

#[tokio::test]
#[ignore = "needs anvil and forge build (make test-chain)"]
async fn mainnet_does_not_run_without_its_guards() {
    // A local node that says it is mainnet.
    let anvil = spawn(Fork::Osaka, &["--chain-id", "1"]);
    let url = anvil.endpoint();
    let watcher = Chain::connect_with(&Secret::new(url.clone()), 1, Fork::Osaka, None)
        .await
        .unwrap();
    let accounts: Vec<Address> = anvil.addresses().to_vec();
    let snapshot = async || {
        let p = watcher.provider();
        let mut nonces = Vec::new();
        for a in &accounts {
            nonces.push(p.get_transaction_count(*a).await.unwrap());
        }
        (p.get_block_number().await.unwrap(), nonces)
    };
    let before = snapshot().await;
    let gwei = |g: u128| g * 1_000_000_000;
    let eth = |milli: u128| milli * 1_000_000_000_000_000;

    // Off while the caps are 0, whatever the flags say.
    let off = settings(&[("MAINNET_RPC_URL", &url)]);
    let full = Flags {
        budget_wei: Some(eth(45)),
        max_fee_wei: Some(gwei(5)),
        yes: true,
    };
    assert!(Policy::new(&off, EthProfile::Mainnet, full).is_err());

    let on = settings(&[
        ("MAINNET_RPC_URL", &url),
        ("MAINNET_BUDGET_ETH", "0.05"),
        ("MAINNET_MAX_GAS_GWEI", "20"),
    ]);
    for flags in [
        Flags::default(),
        Flags {
            budget_wei: Some(eth(10)),
            ..Flags::default()
        },
        Flags {
            max_fee_wei: Some(gwei(5)),
            ..Flags::default()
        },
        Flags {
            budget_wei: Some(eth(100)),
            max_fee_wei: Some(gwei(5)),
            yes: true,
        },
        Flags {
            budget_wei: Some(eth(10)),
            max_fee_wei: Some(gwei(50)),
            yes: true,
        },
    ] {
        assert!(
            Policy::new(&on, EthProfile::Mainnet, flags).is_err(),
            "{flags:?}"
        );
    }
    let policy = Policy::new(&on, EthProfile::Mainnet, full).unwrap();
    assert!(
        policy.confirm("plan", &mut NoTerminal).is_err(),
        "no terminal"
    );
    assert!(
        policy.confirm("plan", &mut Says("yes")).is_err(),
        "--yes and 'yes' do not count"
    );
    assert!(policy.confirm("plan", &mut Says("mainnet")).is_ok());

    // Mainnet signs only through cast with a keystore or a Ledger: a missing keystore stops it.
    let target = on.target(EthProfile::Mainnet).unwrap();
    assert!(Chain::connect(&target).await.is_err());
    // The anvil profile must not reach a node that reports chain 1.
    let wrong = settings(&[("ANVIL_RPC_URL", &url)]);
    let t = wrong.target(EthProfile::Anvil).unwrap();
    assert!(matches!(Chain::connect(&t).await, Err(Error::Refused(_))));

    assert_eq!(snapshot().await, before, "nothing was sent");

    // With everything in place (caps, flags, the typed word, a keystore), the mainnet path writes and
    // reads back, here on the local node. The keystore holds Anvil's public key #1; its password is a
    // throwaway test value.
    let dir = std::env::temp_dir().join(format!("zkv-cast-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let made = std::process::Command::new("cast")
        .args(["wallet", "import", "anvil-1", "--keystore-dir"])
        .arg(&dir)
        .args([
            "--private-key",
            ANVIL_KEY_1,
            "--unsafe-password",
            "test-only",
        ])
        .output()
        .unwrap();
    assert!(made.status.success());
    let password = dir.join("password");
    std::fs::write(&password, "test-only").unwrap();
    let chain = Chain::connect_cast(
        &Secret::new(url.clone()),
        1,
        Fork::Osaka,
        Wallet::Keystore(dir.join("anvil-1")),
        Some(password),
    )
    .await
    .unwrap();
    assert_eq!(chain.sender().unwrap(), accounts[1]);
    let key0: PrivateKeySigner = anvil.keys()[0].clone().into();
    let deployer = Chain::connect_with(&Secret::new(url.clone()), 1, Fork::Osaka, Some(key0))
        .await
        .unwrap();
    let c = contracts::deploy_all(&deployer, &out_dir()).await.unwrap();
    let id = ElectionId::random().unwrap();
    let bytes = packet(id, 30_000, 5);
    let spent = write(&chain, &c, &id, bytes.clone(), &policy)
        .await
        .unwrap();
    assert_eq!(
        spent.txs.len(),
        2,
        "two chunks in one transaction, then the registration"
    );
    let read = reader::read_packet(&chain, &c, accounts[1], &id)
        .await
        .unwrap();
    assert_eq!(read.bytes, bytes);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
#[ignore = "needs anvil and forge build (make test-chain)"]
async fn nullifiers_in_both_modes_with_resume() {
    let anvil = spawn(Fork::Osaka, &[]);
    let chain = connect(&anvil, 0, Fork::Osaka).await;
    let c = contracts::deploy_all(&chain, &out_dir()).await.unwrap();
    let me = chain.sender().unwrap();

    for mode in [NullifierMode::Batch, NullifierMode::Slots] {
        let id = ElectionId::random().unwrap();
        let list = nullifiers(64, mode as u64 + 10);
        let sorted = writer::sort_nullifiers(&list).unwrap();

        // An earlier run recorded the first 20 (ascending), then stopped.
        let first: Bytes = match mode {
            NullifierMode::Batch => INullifierRegistry::recordBatchCall {
                electionId: election_key(&id),
                nullifiers: sorted[..20].to_vec(),
            }
            .abi_encode(),
            NullifierMode::Slots => INullifierRegistry::recordEachCall {
                electionId: election_key(&id),
                nullifiers: sorted[..20].to_vec(),
            }
            .abi_encode(),
        }
        .into();
        let gas = chain
            .estimate(c.nullifier_registry, first.clone())
            .await
            .unwrap();
        chain
            .send(
                "first part",
                c.nullifier_registry,
                first,
                gas,
                &unlimited(),
                &mut Spent::default(),
            )
            .await
            .unwrap();

        // Another list whose start differs is refused; the other mode is refused.
        let other = nullifiers(64, 99);
        assert!(matches!(
            writer::plan_nullifiers(&chain, &c, &id, &other, mode).await,
            Err(Error::Mismatch(_))
        ));
        let other_mode = match mode {
            NullifierMode::Batch => NullifierMode::Slots,
            NullifierMode::Slots => NullifierMode::Batch,
        };
        assert!(matches!(
            writer::plan_nullifiers(&chain, &c, &id, &list, other_mode).await,
            Err(Error::Mismatch(_))
        ));

        let plan = writer::plan_nullifiers(&chain, &c, &id, &list, mode)
            .await
            .unwrap();
        assert_eq!(plan.recorded, 20);
        writer::write_nullifiers(&chain, &c, &plan, &unlimited())
            .await
            .unwrap();
        reader::verify_nullifiers(&chain, &c, me, &id, &list)
            .await
            .unwrap();
        let mut short = list.clone();
        short.pop();
        assert!(
            reader::verify_nullifiers(&chain, &c, me, &id, &short)
                .await
                .is_err()
        );
        if mode == NullifierMode::Batch {
            assert_eq!(
                reader::read_nullifier_batches(&chain, &c, me, &id)
                    .await
                    .unwrap(),
                sorted
            );
        } else {
            let e = reader::nullifier_state(&chain, &c, me, &id).await.unwrap();
            assert_eq!(e.count, 64);
        }
        // Done: a second plan has nothing to send.
        assert_eq!(
            writer::plan_nullifiers(&chain, &c, &id, &list, mode)
                .await
                .unwrap()
                .txs(),
            0
        );
    }
}

#[tokio::test]
#[ignore = "needs anvil and forge build (make test-chain)"]
async fn fork_preview_sends_nothing_to_the_source() {
    let source = spawn(Fork::Osaka, &[]);
    let watcher = Chain::connect_with(
        &Secret::new(source.endpoint()),
        source.chain_id(),
        Fork::Osaka,
        None,
    )
    .await
    .unwrap();
    let before = watcher.provider().get_block_number().await.unwrap();

    let id = ElectionId::random().unwrap();
    let list = nullifiers(64, 7);
    let empty = std::env::temp_dir().join(format!("zkv-preview-{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    let report = preview::run(
        &Secret::new(source.endpoint()),
        Some(Fork::Osaka),
        PreviewInput {
            election: &id,
            packet: packet(id, 50_000, 4),
            nullifiers: Some((&list, NullifierMode::Batch)),
            artifacts: &out_dir(),
            deployments: &empty,
            overrides: AddressOverrides::default(),
        },
    )
    .await
    .unwrap();
    std::fs::remove_dir_all(&empty).unwrap();
    assert!(report.deployed_fresh);
    // The same writes on an empty chain under the same rules take about the same gas: the figures for a network
    // that is not copied (mainnet's rules) come from there. The packet's bytes are the same; the difference is
    // the election id's zero bytes in the calldata.
    let empty_chain = preview::Preview::empty(Fork::Osaka, &out_dir())
        .await
        .unwrap();
    assert_eq!(empty_chain.deployment.as_ref().unwrap().txs.len(), 3);
    assert!(
        empty_chain
            .deployment
            .as_ref()
            .unwrap()
            .txs
            .iter()
            .all(|t| t.kind == "deploy")
    );
    let same = empty_chain
        .write_packet(&id, packet(id, 50_000, 4))
        .await
        .unwrap();
    assert!(same.gas().abs_diff(report.packet.gas()) < 5_000);
    assert_eq!(report.chain_id, 31_337);
    assert!(report.packet.gas() > 0 && report.nullifiers.gas() > 0);
    assert!(report.cost_wei() > 0);
    assert_eq!(watcher.provider().get_block_number().await.unwrap(), before);

    // A source that is not loopback must be Sepolia or mainnet: a local node without rules is refused.
    let err = preview::run(
        &Secret::new(source.endpoint()),
        None,
        PreviewInput {
            election: &id,
            packet: packet(id, 1_000, 4),
            nullifiers: None,
            artifacts: &out_dir(),
            deployments: Path::new("/nonexistent"),
            overrides: AddressOverrides::default(),
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(err, Error::Refused(_)), "{err}");
}
