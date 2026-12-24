// SPDX-License-Identifier: MIT OR Apache-2.0

//! The aggregator's queue loop (`aggregator run`) on PostgreSQL and a local Anvil (`make test-aggregator`,
//! release build): an election of 8 fake voters with real ballot proofs is aggregated (two groups and a
//! merge), the result folder verifies with verifier-cli, the administration's signature is written to the
//! chain and read back byte for byte, and the packet is queued as the aggregate-proof Arweave item. Each
//! job run twice changes nothing; the refusals (wrong phase, a ballot not yet on Arweave, no signature, a
//! network other than anvil) leave a fixed error word on the job. An election in which nobody voted takes
//! the same way to the chain with an all-zero result and no proof. Tests and measurements use
//! fake voters; only Anvil's public test keys and fixed test seeds are used.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use alloy::node_bindings::{Anvil, AnvilInstance};
use alloy::signers::local::PrivateKeySigner;
use sqlx::PgPool;
use zk_pqc_voting_aggregator::chain_cmd::{self, Command, NULLIFIERS, Paths, SIGNED_RESULT};
use zk_pqc_voting_aggregator::worker::{self, ElectionJob, Worker};
use zk_pqc_voting_verifier_cli::{ReceiptCommitment, verify_result};

use zkv_api::publication::{BallotEntry, BallotList, Kind, LayerProofItem, Part};
use zkv_chain::guard::NoTerminal;
use zkv_chain::secret::Secret as ChainSecret;
use zkv_chain::{Chain, Contracts, Fork, Settings, contracts};
use zkv_circuits::publish::{BALLOT_LIST, group_path};
use zkv_circuits::stark::{BallotInput, prove_ballot, serialize};
use zkv_core::ChainPacket;
use zkv_core::Nullifier;
use zkv_core::codec::to_canonical_bytes;
use zkv_core::derive::Secret;
use zkv_core::election::{ElectionId, Vote};
use zkv_core::field::Digest;
use zkv_core::manifest::{
    ArweaveSettings, Candidate, EthAddress, EthereumSettings, FORMAT_VERSION, Manifest,
    ManifestKeys, NamedAddress, Schedule, SolanaAddress, VoterCriteria,
};
use zkv_core::merkle::MerkleTree;
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::statement::{ElectionResult, EligibilityRoot, Signed, VotingRoot};
use zkv_db::testing::TestDb;
use zkv_db::{Database, JobKind};
use zkv_pq_crypto::mldsa::{Seed, SigningKey};

use zkv_chain::alloy;

/// The receipt commitment of a BabyBear⁴ outcome.
fn narrow(c: ReceiptCommitment) -> Digest {
    match c {
        ReceiptCommitment::Narrow(d) => d,
        ReceiptCommitment::Wide(_) => panic!("a BabyBear⁴ election's outcome"),
    }
}

/// Anvil's public test key #0 (not a secret; .env.example).
const ANVIL_KEY: &str = "0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80";
/// Tree depth of the test elections: 8 voters at most.
const DEPTH: u8 = 3;
/// Two candidates and the blank vote.
const CHOICES: u32 = 3;

fn key(b: u8) -> SigningKey {
    SigningKey::from_seed(&Seed::from_bytes([b; 32])).unwrap()
}

/// Anvil's public test account #0, the institution in these manifests.
fn institution() -> EthAddress {
    "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266"
        .parse()
        .unwrap()
}

fn settings(rpc: &str) -> Settings {
    settings_with(rpc, &[])
}

/// [`settings`], with some keys set otherwise.
fn settings_with(rpc: &str, over: &[(&str, &str)]) -> Settings {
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
    .chain(over.iter().copied())
    .collect();
    Settings::from_lookup(false, |k| map.get(k).map(|v| (*v).to_owned())).unwrap()
}

/// A local chain with the contracts deployed, and the deployments file the chain commands read.
struct ChainEnv {
    _anvil: AnvilInstance,
    settings: Settings,
    paths: Paths,
    contracts: Contracts,
}

async fn chain_env(root: &Path) -> ChainEnv {
    chain_env_as(root, 31_337, Fork::Osaka).await
}

/// [`chain_env`] on an Anvil that says it is chain `chain_id`, under `fork`'s rules.
async fn chain_env_as(root: &Path, chain_id: u64, fork: Fork) -> ChainEnv {
    let anvil = Anvil::new()
        .chain_id(chain_id)
        .args(["--hardfork", fork.as_str(), "--gas-limit", "60000000"])
        .try_spawn()
        .expect("anvil (scripts/install-tools foundry)");
    let signer: PrivateKeySigner = anvil.keys()[0].clone().into();
    let chain = Chain::connect_with(
        &ChainSecret::new(anvil.endpoint()),
        chain_id,
        fork,
        Some(signer),
    )
    .await
    .unwrap();
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/out");
    let c = contracts::deploy_all(&chain, &out).await.unwrap();
    let deployments = root.join("deployments");
    std::fs::create_dir_all(&deployments).unwrap();
    let mut json = serde_json::json!({ "block": c.from_block, "chain_id": chain_id });
    for (name, a) in c.named() {
        json[name] = serde_json::Value::String(a.to_string());
    }
    std::fs::write(
        deployments.join(format!("{chain_id}.json")),
        json.to_string(),
    )
    .unwrap();
    ChainEnv {
        settings: settings(&anvil.endpoint()),
        paths: Paths {
            deployments,
            artifacts: out,
        },
        contracts: c,
        _anvil: anvil,
    }
}

/// One election as the voting server stores it at closing: e-Devlet's eligibility root, the
/// administration's voting root, and the voters (fake voters, fixed seeds) who committed.
struct Election {
    id: ElectionId,
    voters: Vec<Secret>,
    voting: MerkleTree,
    manifest: Vec<u8>,
    eligibility_root: Vec<u8>,
    eligibility_leaves: Vec<u8>,
    voting_root: Vec<u8>,
    admin: SigningKey,
}

impl Election {
    fn new(n: u8, group_size: u16, contracts: Option<&Contracts>) -> Self {
        Self::on(EthProfile::Anvil, n, group_size, contracts)
    }

    /// An election whose manifest names `profile`'s chain.
    fn on(profile: EthProfile, n: u8, group_size: u16, contracts: Option<&Contracts>) -> Self {
        let id = ElectionId::random().unwrap();
        let admin = key(2);
        let voters: Vec<Secret> = (0..n).map(|i| Secret::from_bytes([40 + i; 32])).collect();
        let leaves: Vec<Digest> = voters
            .iter()
            .map(|s| s.registration_key().eligibility_leaf(&id).0)
            .collect();
        let eligibility = MerkleTree::build_sorted(leaves.clone(), DEPTH.into()).unwrap();
        let commitments = voters.iter().map(|s| s.commitment(&id).0).collect();
        let voting = MerkleTree::build_sorted(commitments, DEPTH.into()).unwrap();
        let mut manifest = manifest(id, &admin, group_size, contracts);
        manifest.ethereum.profile = profile;
        manifest.ethereum.chain_id = profile.allowed_chain_ids()[0];
        let eligibility_root = Signed::sign(
            EligibilityRoot {
                election_id: id,
                root: eligibility.root(),
                leaf_count: n.into(),
                tree_depth: DEPTH,
            },
            &key(1),
        )
        .unwrap();
        let voting_root = Signed::sign(
            VotingRoot {
                election_id: id,
                root: voting.root(),
                leaf_count: n.into(),
                tree_depth: DEPTH,
            },
            &admin,
        )
        .unwrap();
        Self {
            id,
            voters,
            voting,
            manifest: manifest.sign(&admin).unwrap().to_canonical_bytes().unwrap(),
            eligibility_root: to_canonical_bytes(&eligibility_root).unwrap(),
            eligibility_leaves: leaves.iter().flat_map(|d| d.to_bytes()).collect(),
            voting_root: to_canonical_bytes(&voting_root).unwrap(),
            admin,
        }
    }

    /// Voter `i`'s ballot for `vote`: (N_e bytes, proof bytes).
    fn ballot(&self, i: usize, vote: Vote) -> (Vec<u8>, Vec<u8>) {
        let s = &self.voters[i];
        let path = self
            .voting
            .path(self.voting.position(&s.commitment(&self.id).0).unwrap())
            .unwrap();
        let (proof, public) = prove_ballot(&BallotInput {
            secret: s,
            election_id: &self.id,
            path: &path,
            voting_root: self.voting.root(),
            vote,
            choices: CHOICES,
        })
        .unwrap();
        (public.nullifier.0.to_bytes().to_vec(), serialize(&proof))
    }

    fn hex(&self) -> String {
        self.id.to_hex()
    }

    fn key(&self) -> Vec<u8> {
        self.id.to_bytes().to_vec()
    }

    /// Writes the election row in `phase`.
    async fn insert(&self, pool: &PgPool, phase: &str) {
        let m = zkv_core::manifest::SignedManifest::from_canonical_bytes(&self.manifest)
            .unwrap()
            .manifest;
        let s = &m.schedule;
        sqlx::query(
            "INSERT INTO elections (election_id, manifest, phase, eligibility_root, eligibility_leaves, \
             voting_root, registration_cutoff, preparation_start, preparation_end, voting_start, \
             voting_end, arweave_profile, arweave_publisher) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'arlocal', $12)",
        )
        .bind(self.key())
        .bind(&self.manifest)
        .bind(phase)
        .bind(&self.eligibility_root)
        .bind(&self.eligibility_leaves)
        .bind(&self.voting_root)
        .bind(s.registration_cutoff as i64)
        .bind(s.preparation_start as i64)
        .bind(s.preparation_end as i64)
        .bind(s.voting_start as i64)
        .bind(s.voting_end as i64)
        .bind(m.arweave.publisher.to_base58())
        .execute(pool)
        .await
        .unwrap();
    }
}

/// A manifest for the local chain (`contracts`: the deployed addresses, or placeholders).
fn manifest(
    id: ElectionId,
    admin: &SigningKey,
    group_size: u16,
    contracts: Option<&Contracts>,
) -> Manifest {
    let contracts = contracts.map_or_else(Vec::new, |c| {
        c.named()
            .into_iter()
            .map(|(name, a)| NamedAddress {
                name: name.into(),
                address: EthAddress(a.0.0),
            })
            .collect()
    });
    Manifest {
        format_version: FORMAT_VERSION,
        election_id: id,
        name: "Birleştirici testi".into(),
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
        tree_depth: DEPTH,
        proof_profile: zkv_core::manifest::ProofProfile::BabyBear4 { group_size },
        ethereum: EthereumSettings {
            profile: EthProfile::Anvil,
            chain_id: 31_337,
            contracts,
            institution_address: institution(),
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

/// Stores a counted ballot in `state` (`verified`: not yet on Arweave; `stored`: on Arweave).
async fn insert_ballot(
    pool: &PgPool,
    e: &Election,
    nullifier: &[u8],
    vote: u32,
    proof: &[u8],
    state: &str,
) {
    sqlx::query(
        "INSERT INTO ballots (election_id, nullifier, vote, proof, state, proof_valid, receipt) \
         VALUES ($1, $2, $3, $4, $5, true, $6)",
    )
    .bind(e.key())
    .bind(nullifier)
    .bind(vote as i32)
    .bind(proof)
    .bind(state)
    .bind(b"receipt".as_slice())
    .execute(pool)
    .await
    .unwrap();
}

/// The (N_e, vote) list the voting server publishes at closing.
async fn publish_list(pool: &PgPool, e: &Election, entries: &[BallotEntry]) -> Vec<u8> {
    let bytes = BallotList::new(e.id, entries.to_vec()).unwrap().to_bytes();
    let mut conn = pool.acquire().await.unwrap();
    zkv_db::arweave::publish(&mut conn, &e.id, Kind::BallotList, Part::Only, &bytes)
        .await
        .unwrap();
    bytes
}

/// Collects the worker's log lines.
type Lines = Arc<Mutex<Vec<String>>>;

fn worker(
    pool: &PgPool,
    settings: Settings,
    paths: Paths,
    root: &Path,
    profile: EthProfile,
) -> (Worker, Lines) {
    let lines: Lines = Arc::default();
    let sink = lines.clone();
    let w = Worker {
        pool: pool.clone(),
        settings,
        eth_profile: profile,
        sepolia_approved: false,
        retry_wait: Duration::from_millis(1),
        paths,
        results_dir: root.join("results"),
        memory_budget_gb: 12.0,
        max_group_depth: 5,
        log: Arc::new(move |l: &str| sink.lock().unwrap().push(l.to_owned())),
    };
    (w, lines)
}

async fn enqueue(pool: &PgPool, kind: JobKind, e: &Election) {
    zkv_db::enqueue(
        pool,
        kind,
        &ElectionJob {
            election_id: e.hex(),
        },
    )
    .await
    .unwrap();
}

/// Runs the one queued job; returns its error word if it was put back (and removes it), or `None` if
/// it completed.
async fn run_one(w: &Worker) -> Option<String> {
    assert!(worker::process_one(w).await.unwrap(), "a job was queued");
    let left: Option<(Option<String>,)> =
        sqlx::query_as("SELECT last_error FROM jobs WHERE kind IN ('aggregate', 'chain_write')")
            .fetch_optional(&w.pool)
            .await
            .unwrap();
    sqlx::query("DELETE FROM jobs WHERE kind IN ('aggregate', 'chain_write')")
        .execute(&w.pool)
        .await
        .unwrap();
    left.map(|(e,)| e.expect("a put-back job names its error"))
}

/// What the panel's live view is told of an election, oldest first: `step event`, with `done/total` where it counts.
async fn noted(pool: &PgPool, election: &[u8]) -> Vec<String> {
    let rows: Vec<(String, String, Option<i32>, Option<i32>)> = sqlx::query_as(
        "SELECT step, event, done, total FROM progress WHERE election_id = $1 ORDER BY id",
    )
    .bind(election)
    .fetch_all(pool)
    .await
    .unwrap();
    rows.into_iter()
        .map(|(step, event, done, total)| match (done, total) {
            (Some(done), Some(total)) => format!("{step} {event} {done}/{total}"),
            _ => format!("{step} {event}"),
        })
        .collect()
}

fn scratch(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("zkv-agg-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

#[tokio::test]
#[ignore = "needs PostgreSQL (make test-aggregator)"]
async fn refusals_leave_a_fixed_word_and_change_nothing() {
    let db = TestDb::new(Database::Voting).await.unwrap();
    let root = scratch("refusals");
    let paths = Paths::in_repo(&root);
    let (w, lines) = worker(
        &db.pool,
        settings("http://127.0.0.1:9"),
        paths.clone(),
        &root,
        EthProfile::Anvil,
    );

    // Still voting: not aggregated.
    let voting = Election::new(2, 2, None);
    voting.insert(&db.pool, "voting").await;
    enqueue(&db.pool, JobKind::Aggregate, &voting).await;
    assert_eq!(run_one(&w).await.as_deref(), Some("wrong_phase"));
    assert_eq!(noted(&db.pool, &voting.key()).await, ["count retry"]);

    // Without a counted ballot the published list must be there and empty; a ballot that is neither
    // counted nor rejected holds the result back.
    let empty = Election::new(2, 2, None);
    empty.insert(&db.pool, "counting").await;
    enqueue(&db.pool, JobKind::Aggregate, &empty).await;
    assert_eq!(run_one(&w).await.as_deref(), Some("ballot_list"));
    let undecided = Election::new(2, 2, None);
    undecided.insert(&db.pool, "counting").await;
    publish_list(&db.pool, &undecided, &[]).await;
    sqlx::query("INSERT INTO ballots (election_id, nullifier, vote) VALUES ($1, $2, 0)")
        .bind(undecided.key())
        .bind([8u8; 32].as_slice())
        .execute(&db.pool)
        .await
        .unwrap();
    enqueue(&db.pool, JobKind::Aggregate, &undecided).await;
    assert_eq!(run_one(&w).await.as_deref(), Some("ballots_left"));
    // A published list with a ballot in it, while no ballot is counted.
    let differs = Election::new(2, 2, None);
    differs.insert(&db.pool, "counting").await;
    let entry = BallotEntry {
        nullifier: differs.voters[0].nullifier(&differs.id),
        vote: Vote(0),
    };
    publish_list(&db.pool, &differs, &[entry]).await;
    enqueue(&db.pool, JobKind::Aggregate, &differs).await;
    assert_eq!(run_one(&w).await.as_deref(), Some("ballot_list"));

    // A counted ballot whose proof is not on Arweave yet holds the aggregation back.
    let waiting = Election::new(2, 2, None);
    waiting.insert(&db.pool, "counting").await;
    insert_ballot(&db.pool, &waiting, &[9; 32], 0, b"proof", "verified").await;
    enqueue(&db.pool, JobKind::Aggregate, &waiting).await;
    assert_eq!(run_one(&w).await.as_deref(), Some("not_uploaded"));

    // An unknown election, and a payload that is not one.
    enqueue(&db.pool, JobKind::Aggregate, &Election::new(1, 2, None)).await;
    assert_eq!(run_one(&w).await.as_deref(), Some("no_election"));
    zkv_db::enqueue(
        &db.pool,
        JobKind::ChainWrite,
        &serde_json::json!({"election_id": "zz"}),
    )
    .await
    .unwrap();
    assert_eq!(run_one(&w).await.as_deref(), Some("bad_payload"));

    // chain_write: not aggregated, then aggregated but not signed, then signed but not on anvil.
    enqueue(&db.pool, JobKind::ChainWrite, &empty).await;
    assert_eq!(run_one(&w).await.as_deref(), Some("not_aggregated"));
    sqlx::query(
        "INSERT INTO results (election_id, tally, eligible, commitments, valid_ballots, receipt_commitment) \
         VALUES ($1, '{1,0,0}', 2, 2, 1, $2)",
    )
    .bind(empty.key())
    .bind([0u8; 32].as_slice())
    .execute(&db.pool)
    .await
    .unwrap();
    enqueue(&db.pool, JobKind::ChainWrite, &empty).await;
    assert_eq!(run_one(&w).await.as_deref(), Some("not_signed"));
    sqlx::query("UPDATE results SET signed_result = 'x' WHERE election_id = $1")
        .bind(empty.key())
        .execute(&db.pool)
        .await
        .unwrap();
    // Sepolia switched off in the configuration (no network is reached); mainnet and the fork never.
    let off = settings_with("http://127.0.0.1:9", &[("SEPOLIA_BUDGET_ETH", "0")]);
    for profile in [
        EthProfile::Sepolia,
        EthProfile::Mainnet,
        EthProfile::AnvilFork,
    ] {
        let (other, _) = worker(&db.pool, off.clone(), paths.clone(), &root, profile);
        enqueue(&db.pool, JobKind::ChainWrite, &empty).await;
        assert_eq!(
            run_one(&other).await.as_deref(),
            Some("network_not_allowed"),
            "{profile:?}"
        );
    }

    // None of this wrote a result, a folder or an Arweave item.
    let results: i64 = sqlx::query_scalar("SELECT count(*) FROM results WHERE chain_done")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    let items: i64 = sqlx::query_scalar("SELECT count(*) FROM arweave_items")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    // (The two items are the test's own lists.)
    assert_eq!((results, items), (0, 2));
    assert!(!root.join("results").exists());
    assert!(
        lines
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.contains("wrong_phase"))
    );
    std::fs::remove_dir_all(&root).unwrap();
    db.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "heavy: needs PostgreSQL, anvil and forge build (make test-aggregator)"]
async fn aggregate_sign_write_on_anvil_and_queue_the_proof() {
    let db = TestDb::new(Database::Voting).await.unwrap();
    let root = scratch("anvil");
    let chain = chain_env(&root).await;
    let (w, lines) = worker(
        &db.pool,
        chain.settings.clone(),
        chain.paths.clone(),
        &root,
        EthProfile::Anvil,
    );

    // The address the results are written from, for the admin API.
    worker::report_wallet(&db.pool, &chain.settings, EthProfile::Anvil)
        .await
        .unwrap();
    let wallets = zkv_db::wallets::reported(&db.pool, &["anvil"])
        .await
        .unwrap();
    assert_eq!(wallets.len(), 1);
    assert_eq!(
        (wallets[0].role.as_str(), wallets[0].chain.as_str()),
        (zkv_db::wallets::CHAIN_WRITER, "ethereum")
    );
    // Anvil's public test account #0.
    assert_eq!(
        wallets[0].address,
        "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266"
    );

    // 8 fake voters, groups of 4: two group proofs and a merge. Votes 0,1,2,0,1,2,0,1 → [3, 3, 2].
    let e = Election::new(8, 4, Some(&chain.contracts));
    e.insert(&db.pool, "counting").await;
    let mut nullifiers = Vec::new();
    let mut entries = Vec::new();
    for i in 0..8 {
        let vote = (i as u32) % CHOICES;
        let (n, proof) = e.ballot(i, Vote(vote));
        insert_ballot(&db.pool, &e, &n, vote, &proof, "stored").await;
        entries.push(BallotEntry {
            nullifier: Nullifier(Digest::from_bytes(&n).unwrap()),
            vote: Vote(vote),
        });
        nullifiers.push(n);
    }
    // The list the voting server published at closing; the folder's must be the same.
    publish_list(&db.pool, &e, &entries).await;
    // A rejected ballot is not counted (and has no proof any more).
    sqlx::query(
        "INSERT INTO ballots (election_id, nullifier, vote, state, reject_reason) \
         VALUES ($1, $2, 0, 'rejected', 'invalid_proof')",
    )
    .bind(e.key())
    .bind([3u8; 32].as_slice())
    .execute(&db.pool)
    .await
    .unwrap();

    // Meanwhile somebody watches: the first group is noted while the job still runs, before its own transaction
    // shows a result.
    let watched = {
        let (pool, key) = (db.pool.clone(), e.key());
        tokio::spawn(async move {
            while !noted(&pool, &key).await.contains(&"count group 1/3".into()) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM results")
                .fetch_one(&pool)
                .await
                .unwrap()
        })
    };
    // aggregate: the folder, the result row, the ballots grouped.
    enqueue(&db.pool, JobKind::Aggregate, &e).await;
    assert_eq!(run_one(&w).await, None, "{:?}", lines.lock().unwrap());
    assert_eq!(watched.await.unwrap(), 0, "noted only after the job's end");
    // Two groups and their one merge are three parts.
    let count = [
        "count started 0/3",
        "count checking 0/3",
        "count preparing 0/3",
        "count proving 0/3",
        "count group 1/3",
        "count group 2/3",
        "count merging 2/3",
        "count finished 3/3",
    ];
    assert_eq!(noted(&db.pool, &e.key()).await, count);
    let dir = root.join("results").join(e.hex());
    let report = verify_result(&dir, Some(e.admin.public_key()), &mut |_| {}).unwrap();
    assert!(report.valid(), "{:?}", report.checks);
    let outcome = report.outcome.clone().unwrap();
    assert_eq!(outcome.tally, vec![3, 3, 2]);
    let election: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("election.json")).unwrap()).unwrap();
    assert_eq!(
        (election["groups"].as_u64(), election["merged"].is_null()),
        (Some(2), false)
    );
    nullifiers.sort_by_key(|n| Digest::from_bytes(n).unwrap());
    assert_eq!(
        std::fs::read(dir.join(NULLIFIERS)).unwrap(),
        nullifiers.concat()
    );

    type Row = (Vec<i32>, i32, i32, i32, Vec<u8>);
    let (tally, eligible, commitments, valid, receipt): Row = sqlx::query_as(
        "SELECT tally, eligible, commitments, valid_ballots, receipt_commitment FROM results \
         WHERE election_id = $1",
    )
    .bind(e.key())
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(
        (tally.clone(), eligible, commitments, valid),
        (vec![3, 3, 2], 8, 8, 8)
    );
    assert_eq!(receipt, narrow(outcome.receipt_commitment).to_bytes());
    let grouped: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ballots WHERE election_id = $1 AND state = 'grouped'",
    )
    .bind(e.key())
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(grouped, 8);

    // The same job again changes nothing (the folder stays as verified).
    let before = std::fs::read(dir.join("final.bin")).unwrap();
    enqueue(&db.pool, JobKind::Aggregate, &e).await;
    assert_eq!(run_one(&w).await, None);
    assert_eq!(std::fs::read(dir.join("final.bin")).unwrap(), before);

    // The administration signs exactly this result (through the voting server in the system).
    let result = ElectionResult {
        election_id: e.id,
        tally: tally.iter().map(|&t| t as u32).collect(),
        eligible: 8,
        commitments: 8,
        valid_ballots: 8,
        receipt_commitment: Digest::from_bytes(&receipt).unwrap(),
    };
    let signed = to_canonical_bytes(&Signed::sign(result, &e.admin).unwrap()).unwrap();
    sqlx::query("UPDATE results SET signed_result = $2 WHERE election_id = $1")
        .bind(e.key())
        .bind(&signed)
        .execute(&db.pool)
        .await
        .unwrap();

    // chain_write: on Anvil, read back identical; the packet queued for Arweave; chain_done.
    enqueue(&db.pool, JobKind::ChainWrite, &e).await;
    assert_eq!(run_one(&w).await, None, "{:?}", lines.lock().unwrap());
    assert_eq!(std::fs::read(dir.join(SIGNED_RESULT)).unwrap(), signed);
    assert!(
        lines
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.contains("read back: identical")),
        "{:?}",
        lines.lock().unwrap()
    );
    let packet = chain_cmd::load_folder(&dir).unwrap().packet;
    let file = root.join("packet.bin");
    let mut out = Vec::new();
    chain_cmd::run(
        Command::Read {
            network: EthProfile::Anvil,
            writer: institution().to_hex(),
            election: e.hex(),
            out: Some(file.clone()),
        },
        &chain.settings,
        &chain.paths,
        &mut NoTerminal,
        &mut out,
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), packet);
    let items: Vec<(String, Option<String>, Vec<u8>)> = sqlx::query_as(
        "SELECT kind, layer, payload FROM arweave_items WHERE election_id = $1 \
         AND kind <> 'ballot-list' ORDER BY id",
    )
    .bind(e.key())
    .fetch_all(&db.pool)
    .await
    .unwrap();
    // The two groups' proofs, as the folder holds them, then the packet with the final one (after the ballot
    // list of the closing).
    assert_eq!(items.len(), 3);
    for (i, (kind, layer, payload)) in items[..2].iter().enumerate() {
        let place = format!("0-{i}");
        assert_eq!(
            (kind.as_str(), layer.as_deref()),
            (Kind::LayerProof.tag(), Some(place.as_str()))
        );
        let item = LayerProofItem::from_bytes(payload).unwrap();
        assert_eq!((item.election_id, item.layer.to_string()), (e.id, place));
        let saved = std::fs::read(group_path(&dir, i).with_extension("bin")).unwrap();
        assert!(item.proof.0 == saved, "group {i}: another proof");
    }
    assert_eq!(
        items[2],
        (Kind::AggregateProof.tag().to_owned(), None, packet)
    );
    let uploads: i64 =
        sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'arweave_upload'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    let done: bool = sqlx::query_scalar("SELECT chain_done FROM results WHERE election_id = $1")
        .bind(e.key())
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!((uploads, done), (4, true));

    // The election's spending: each mined transaction once, on Anvil, with its fee (docs/decisions.md,
    // "Harcamaların kaydı").
    let spent = zkv_db::spending::election_spending(&db.pool, &e.key())
        .await
        .unwrap();
    let kinds: Vec<&str> = spent.transactions.iter().map(|t| t.kind.as_str()).collect();
    for kind in [
        "sstore2_write",
        "register",
        "nullifiers_record",
        "nullifiers_close",
    ] {
        assert!(kinds.contains(&kind), "{kind} not recorded: {kinds:?}");
    }
    assert!(
        spent
            .transactions
            .iter()
            .all(|t| t.profile == "anvil" && t.fee_wei == u128::from(t.gas_used) * t.gas_price_wei)
    );
    // The panel saw each of them.
    let all = spent.transactions.len();
    let mut ethereum = vec![format!("ethereum started 0/{all}")];
    ethereum.extend((1..=all).map(|n| format!("ethereum transaction {n}/{all}")));
    ethereum.extend(["ethereum reading_back".into(), "ethereum finished".into()]);
    assert_eq!(noted(&db.pool, &e.key()).await[count.len()..], ethereum);

    // Again: nothing sent, no second item or upload job, nothing more spent.
    enqueue(&db.pool, JobKind::ChainWrite, &e).await;
    assert_eq!(run_one(&w).await, None);
    assert_eq!(
        zkv_db::spending::election_spending(&db.pool, &e.key())
            .await
            .unwrap(),
        spent
    );
    let again: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM arweave_items), (SELECT count(*) FROM jobs WHERE kind = 'arweave_upload')",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(again, (4, 4));
    let notes = noted(&db.pool, &e.key()).await;
    assert_eq!(notes.len(), count.len() + ethereum.len(), "{notes:?}");

    // The log never shows an N_e.
    let log = lines.lock().unwrap().join("\n");
    for n in &nullifiers {
        assert!(!log.contains(&hex::encode(n)), "an N_e in the log");
    }
    std::fs::remove_dir_all(&root).unwrap();
    db.cleanup().await.unwrap();
}

/// Nobody voted: the folder holds the empty ballot list and no proof, verifier-cli accepts it, the signed
/// all-zero result goes to Anvil and is read back, and no nullifier is recorded.
#[tokio::test]
#[ignore = "needs PostgreSQL, anvil and forge build (make test-aggregator)"]
async fn an_election_without_a_ballot_reaches_the_chain() {
    let db = TestDb::new(Database::Voting).await.unwrap();
    let root = scratch("empty");
    let chain = chain_env(&root).await;
    let (w, lines) = worker(
        &db.pool,
        chain.settings.clone(),
        chain.paths.clone(),
        &root,
        EthProfile::Anvil,
    );
    let e = Election::new(3, 4, Some(&chain.contracts));
    e.insert(&db.pool, "counting").await;
    let list = publish_list(&db.pool, &e, &[]).await;
    // One ballot came in and was rejected.
    sqlx::query(
        "INSERT INTO ballots (election_id, nullifier, vote, state, reject_reason) \
         VALUES ($1, $2, 0, 'rejected', 'invalid_proof')",
    )
    .bind(e.key())
    .bind([3u8; 32].as_slice())
    .execute(&db.pool)
    .await
    .unwrap();

    // Twice: the second changes nothing.
    for _ in 0..2 {
        enqueue(&db.pool, JobKind::Aggregate, &e).await;
        assert_eq!(run_one(&w).await, None, "{:?}", lines.lock().unwrap());
    }
    let dir = root.join("results").join(e.hex());
    let report = verify_result(&dir, Some(e.admin.public_key()), &mut |_| {}).unwrap();
    assert!(report.valid(), "{:?}", report.checks);
    let outcome = report.outcome.unwrap();
    assert_eq!((outcome.valid_ballots, &outcome.tally), (0, &vec![0, 0, 0]));
    assert_eq!(std::fs::read(dir.join(BALLOT_LIST)).unwrap(), list);
    type Row = (Vec<i32>, i32, i32, i32, Vec<u8>);
    let row: Row = sqlx::query_as(
        "SELECT tally, eligible, commitments, valid_ballots, receipt_commitment FROM results",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(row, (vec![0, 0, 0], 3, 3, 0, vec![0; 32]));

    // A signed result that claims votes does not go with a folder without a proof.
    let result = |tally: Vec<u32>, valid_ballots| {
        let result = ElectionResult {
            election_id: e.id,
            tally,
            eligible: 3,
            commitments: 3,
            valid_ballots,
            receipt_commitment: narrow(outcome.receipt_commitment),
        };
        to_canonical_bytes(&Signed::sign(result, &e.admin).unwrap()).unwrap()
    };
    std::fs::write(dir.join(SIGNED_RESULT), result(vec![2, 0, 0], 2)).unwrap();
    assert!(chain_cmd::load_folder(&dir).is_err());

    let signed = result(vec![0, 0, 0], 0);
    sqlx::query("UPDATE results SET signed_result = $1")
        .bind(&signed)
        .execute(&db.pool)
        .await
        .unwrap();
    enqueue(&db.pool, JobKind::ChainWrite, &e).await;
    assert_eq!(run_one(&w).await, None, "{:?}", lines.lock().unwrap());
    let folder = chain_cmd::load_folder(&dir).unwrap();
    assert!(folder.nullifiers.is_none());
    let packet = ChainPacket::from_bytes(&folder.packet).unwrap();
    assert_eq!(
        (packet.groups, packet.statement.len(), packet.proof.len()),
        (0, 0, 0)
    );
    let file = root.join("packet.bin");
    let mut out = Vec::new();
    chain_cmd::run(
        Command::Read {
            network: EthProfile::Anvil,
            writer: institution().to_hex(),
            election: e.hex(),
            out: Some(file.clone()),
        },
        &chain.settings,
        &chain.paths,
        &mut NoTerminal,
        &mut out,
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), folder.packet);
    let out = String::from_utf8(out).unwrap();
    assert!(
        out.contains("nullifiers: 0 recorded, closed: false"),
        "{out}"
    );
    let (item, done): (Vec<u8>, bool) = sqlx::query_as(
        "SELECT a.payload, r.chain_done FROM arweave_items a JOIN results r USING (election_id) \
         WHERE a.kind = 'aggregate-proof'",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!((item, done), (folder.packet, true));
    std::fs::remove_dir_all(&root).unwrap();
    db.cleanup().await.unwrap();
}

/// Answers every question with the same word and counts them.
struct Says(&'static str, u32);

impl zkv_chain::Confirm for Says {
    fn ask(&mut self, _: &str) -> Option<String> {
        self.1 += 1;
        Some(self.0.to_owned())
    }
}

/// The Sepolia limit (docs/decisions.md, "Sepolia harcama sınırı") on a local Anvil that says it is chain
/// 11155111: without an approval nothing is sent and the job waits; each approval adds one step; then the
/// write goes through and is recorded as Sepolia spending. An approved run starts with one step and ends at
/// the limit.
#[tokio::test]
#[ignore = "needs PostgreSQL, anvil and forge build (make test-aggregator)"]
async fn a_sepolia_write_waits_for_the_owner_at_its_limit() {
    use std::os::unix::fs::PermissionsExt;
    use zk_pqc_voting_aggregator::allow;
    use zkv_db::spending::{self, AT_LIMIT};
    const ETH: u128 = 1_000_000_000_000_000_000;

    let db = TestDb::new(Database::Voting).await.unwrap();
    let root = scratch("sepolia");
    let chain = chain_env_as(&root, 11_155_111, Fork::Amsterdam).await;
    // Anvil's public test key as the Sepolia wallet file.
    let key_file = root.join("wallet");
    std::fs::write(&key_file, ANVIL_KEY).unwrap();
    std::fs::set_permissions(&key_file, std::fs::Permissions::from_mode(0o600)).unwrap();
    let rpc = chain._anvil.endpoint();
    let sepolia = |budget: &str| {
        settings_with(
            "http://127.0.0.1:9",
            &[
                ("ETH_PROFILE", "sepolia"),
                ("SEPOLIA_RPC_URL", &rpc),
                ("SEPOLIA_PRIVATE_KEY_FILE", key_file.to_str().unwrap()),
                ("SEPOLIA_BUDGET_ETH", budget),
            ],
        )
    };
    let blocks = || async {
        use zkv_chain::alloy::providers::Provider;
        let url = ChainSecret::new(rpc.clone());
        Chain::connect_with(&url, 11_155_111, Fork::Amsterdam, None)
            .await
            .unwrap()
            .provider()
            .get_block_number()
            .await
            .unwrap()
    };
    // Nobody voted: a signed all-zero result, no proof to compute.
    let signed_election = || async {
        let e = Election::on(EthProfile::Sepolia, 3, 4, Some(&chain.contracts));
        e.insert(&db.pool, "counting").await;
        publish_list(&db.pool, &e, &[]).await;
        let (w, lines) = worker(
            &db.pool,
            sepolia("0.1"),
            chain.paths.clone(),
            &root,
            EthProfile::Sepolia,
        );
        enqueue(&db.pool, JobKind::Aggregate, &e).await;
        assert_eq!(run_one(&w).await, None, "{:?}", lines.lock().unwrap());
        let result = ElectionResult {
            election_id: e.id,
            tally: vec![0, 0, 0],
            eligible: 3,
            commitments: 3,
            valid_ballots: 0,
            receipt_commitment: Digest::from_bytes(&[0; 32]).unwrap(),
        };
        sqlx::query("UPDATE results SET signed_result = $2 WHERE election_id = $1")
            .bind(e.key())
            .bind(to_canonical_bytes(&Signed::sign(result, &e.admin).unwrap()).unwrap())
            .execute(&db.pool)
            .await
            .unwrap();
        enqueue(&db.pool, JobKind::ChainWrite, &e).await;
        (e, w, lines)
    };
    let job = || async {
        sqlx::query_as::<_, (bool, Option<String>)>(
            "SELECT failed, last_error FROM jobs WHERE kind = 'chain_write'",
        )
        .fetch_optional(&db.pool)
        .await
        .unwrap()
    };
    let at_limit = Some((true, Some(AT_LIMIT.to_owned())));

    // The check before the question: the wallet, the contracts and the price; it names what is missing.
    let check = |s: Settings, paths: Paths, need: u128| async move {
        let mut out = Vec::new();
        let r = zk_pqc_voting_aggregator::preflight::sepolia(&s, &paths, need, &mut out).await;
        (r, String::from_utf8(out).unwrap())
    };
    let (ok, text) = check(sepolia("0.1"), chain.paths.clone(), ETH).await;
    ok.unwrap();
    assert!(text.contains(&institution().to_checksummed()) && text.contains("SepoliaETH"));
    assert!(!text.contains(&ANVIL_KEY[2..]));
    let (poor, _) = check(sepolia("0.1"), chain.paths.clone(), 1_000_000 * ETH).await;
    assert!(poor.unwrap_err().contains("the run needs about 1000000"));
    let mut elsewhere = chain.paths.clone();
    elsewhere.deployments = root.join("none");
    let (none, _) = check(sepolia("0.1"), elsewhere, 0).await;
    assert!(none.unwrap_err().contains("make deploy-contracts"));
    let no_key = settings_with("http://127.0.0.1:9", &[("SEPOLIA_RPC_URL", &rpc)]);
    let (no_key, _) = check(no_key, chain.paths.clone(), 0).await;
    assert!(no_key.unwrap_err().contains("make setup-ui"));

    // Not approved: nothing is allowed, nothing is sent, and the job says what it needs.
    let (e, w, lines) = signed_election().await;
    let before = blocks().await;
    assert!(worker::process_one(&w).await.unwrap());
    assert_eq!(job().await, at_limit, "{:?}", lines.lock().unwrap());
    let limit = spending::limit(&db.pool, &e.key()).await.unwrap().unwrap();
    assert_eq!((limit.limit_wei, limit.spent_wei), (0, 0));
    let needed = limit.needed_wei.unwrap();
    assert!((1..ETH / 10).contains(&needed), "{needed}");
    assert_eq!(blocks().await, before);

    // The terminal question: any other word than "evet" changes nothing.
    let mut out = Vec::new();
    let mut no = Says("yes", 0);
    assert!(
        !allow::ask(&db.pool, ETH / 10, &mut no, &mut out)
            .await
            .unwrap()
    );
    assert_eq!(no.1, 1);
    assert_eq!(job().await, at_limit);
    assert_eq!(
        spending::limit(&db.pool, &e.key()).await.unwrap(),
        Some(limit)
    );
    // A step smaller than what is needed: the job runs again and waits again, still nothing sent.
    let mut yes = Says("evet", 0);
    assert!(allow::ask(&db.pool, 1, &mut yes, &mut out).await.unwrap());
    assert!(worker::process_one(&w).await.unwrap());
    assert_eq!(job().await, at_limit);
    assert_eq!(blocks().await, before);
    // Enough: written, read back, recorded as Sepolia spending within the limit.
    assert!(
        allow::ask(&db.pool, ETH / 10, &mut yes, &mut out)
            .await
            .unwrap()
    );
    assert!(worker::process_one(&w).await.unwrap());
    assert_eq!(job().await, None, "{:?}", lines.lock().unwrap());
    let done = spending::limit(&db.pool, &e.key()).await.unwrap().unwrap();
    assert_eq!((done.limit_wei, done.needed_wei), (ETH / 10 + 1, None));
    assert!(done.spent_wei > 0 && done.spent_wei <= done.limit_wei);
    let spent = spending::election_spending(&db.pool, &e.key())
        .await
        .unwrap();
    assert!(spent.transactions.iter().all(|t| t.profile == "sepolia"));
    // The panel was told of both stops, and then of the write.
    let notes = noted(&db.pool, &e.key()).await;
    let all = spent.transactions.len();
    let started = format!("ethereum started 0/{all}");
    let begin = [
        "count finished",
        "ethereum at_limit",
        "ethereum at_limit",
        &started,
    ];
    assert_eq!(notes[..4], begin);
    assert_eq!(notes.last().unwrap(), "ethereum finished");
    assert_eq!(notes.len(), 4 + all + 2, "{notes:?}");
    // Nothing waits any more: no question.
    assert!(
        !allow::ask(&db.pool, ETH / 10, &mut yes, &mut out)
            .await
            .unwrap()
    );
    assert_eq!(yes.1, 2);

    // Approved on the terminal, with a budget that is too small: the loop itself ends at the limit.
    let (e2, mut w2, _) = signed_election().await;
    w2.settings = sepolia("0.000000000000000001");
    w2.sepolia_approved = true;
    let pool = db.pool.clone();
    tokio::time::timeout(Duration::from_secs(60), worker::run(Arc::new(w2)))
        .await
        .expect("the loop ends")
        .unwrap();
    let limit = spending::limit(&pool, &e2.key()).await.unwrap().unwrap();
    assert_eq!(limit.limit_wei, 1);
    assert!(limit.needed_wei.is_some());
    sqlx::query("DELETE FROM jobs WHERE kind = 'chain_write'")
        .execute(&pool)
        .await
        .unwrap();

    // Approved with enough: written without another question.
    let (e3, mut w3, lines) = signed_election().await;
    w3.sepolia_approved = true;
    assert!(worker::process_one(&w3).await.unwrap());
    assert_eq!(job().await, None, "{:?}", lines.lock().unwrap());
    let limit = spending::limit(&pool, &e3.key()).await.unwrap().unwrap();
    assert_eq!(limit.limit_wei, ETH / 10);

    // A node that does not answer is another failure: tried again, with no change of the limit.
    let (e4, mut w4, _) = signed_election().await;
    w4.settings = settings_with(
        "http://127.0.0.1:9",
        &[
            ("ETH_PROFILE", "sepolia"),
            ("SEPOLIA_RPC_URL", "http://127.0.0.1:9"),
            ("SEPOLIA_PRIVATE_KEY_FILE", key_file.to_str().unwrap()),
        ],
    );
    assert!(worker::process_one(&w4).await.unwrap());
    // Not marked failed: it is tried again.
    assert_eq!(
        job().await,
        Some((false, Some("chain_write_failed".to_owned())))
    );
    let limit = spending::limit(&pool, &e4.key()).await.unwrap().unwrap();
    assert_eq!((limit.limit_wei, limit.needed_wei), (0, None));
    assert_eq!(
        noted(&pool, &e4.key()).await.last().unwrap(),
        "ethereum retry"
    );

    std::fs::remove_dir_all(&root).unwrap();
    db.cleanup().await.unwrap();
}

/// A BabyBear⁸ election's rows (docs/decisions.md, "Faz 11b"): wide roots and leaves, the manifest of that
/// profile. Inserted like [`Election`]'s.
struct WideElection {
    id: ElectionId,
    voters: Vec<Secret>,
    voting: MerkleTree<zkv_core::field::WideDigest>,
    manifest: Vec<u8>,
    eligibility_root: Vec<u8>,
    eligibility_leaves: Vec<u8>,
    voting_root: Vec<u8>,
    admin: SigningKey,
}

impl WideElection {
    fn new(n: u8, contracts: Option<&Contracts>) -> Self {
        use zkv_core::statement::wide;
        let id = ElectionId::random().unwrap();
        let admin = key(2);
        let voters: Vec<Secret> = (0..n).map(|i| Secret::from_bytes([60 + i; 32])).collect();
        let leaves: Vec<_> = voters
            .iter()
            .map(|s| s.registration_key_wide().eligibility_leaf(&id).0)
            .collect();
        let eligibility = MerkleTree::build_sorted(leaves.clone(), DEPTH.into()).unwrap();
        let commitments = voters.iter().map(|s| s.commitment_wide(&id).0).collect();
        let voting = MerkleTree::build_sorted(commitments, DEPTH.into()).unwrap();
        let mut m = manifest(id, &admin, 4, contracts);
        m.proof_profile = zkv_core::manifest::ProofProfile::BabyBear8;
        let eligibility_root = Signed::sign(
            wide::EligibilityRoot {
                election_id: id,
                root: eligibility.root(),
                leaf_count: n.into(),
                tree_depth: DEPTH,
            },
            &key(1),
        )
        .unwrap();
        let voting_root = Signed::sign(
            wide::VotingRoot {
                election_id: id,
                root: voting.root(),
                leaf_count: n.into(),
                tree_depth: DEPTH,
            },
            &admin,
        )
        .unwrap();
        Self {
            id,
            voters,
            voting,
            manifest: m.sign(&admin).unwrap().to_canonical_bytes().unwrap(),
            eligibility_root: to_canonical_bytes(&eligibility_root).unwrap(),
            eligibility_leaves: leaves.iter().flat_map(|d| d.to_bytes()).collect(),
            voting_root: to_canonical_bytes(&voting_root).unwrap(),
            admin,
        }
    }

    /// Voter `i`'s BabyBear⁸ ballot for `vote`: (wide N_e, proof bytes).
    fn ballot(&self, i: usize, vote: Vote) -> (zkv_core::derive::wide::Nullifier, Vec<u8>) {
        use zkv_circuits::stark_bb8;
        let s = &self.voters[i];
        let path = self
            .voting
            .path(
                self.voting
                    .position(&s.commitment_wide(&self.id).0)
                    .unwrap(),
            )
            .unwrap();
        let (proof, public) = stark_bb8::prove_ballot(&stark_bb8::BallotInput {
            secret: s,
            election_id: &self.id,
            path: &path,
            voting_root: self.voting.root(),
            vote,
            choices: CHOICES,
        })
        .unwrap();
        (public.nullifier, stark_bb8::serialize(&proof))
    }

    /// The same rows as [`Election::insert`].
    fn as_narrow_shell(&self) -> Election {
        Election {
            id: self.id,
            voters: Vec::new(),
            voting: MerkleTree::build_sorted(Vec::new(), 1).unwrap(),
            manifest: self.manifest.clone(),
            eligibility_root: self.eligibility_root.clone(),
            eligibility_leaves: self.eligibility_leaves.clone(),
            voting_root: self.voting_root.clone(),
            admin: key(2),
        }
    }
}

/// The wide ballot list the voting server publishes at closing.
async fn publish_wide_list(
    pool: &PgPool,
    id: ElectionId,
    entries: &[zkv_api::wide::BallotEntry],
) -> Vec<u8> {
    let bytes = zkv_api::wide::BallotList::new(id, entries.to_vec())
        .unwrap()
        .to_bytes();
    let mut conn = pool.acquire().await.unwrap();
    zkv_db::arweave::publish(&mut conn, &id, Kind::BallotList, Part::Only, &bytes)
        .await
        .unwrap();
    bytes
}

/// A BabyBear⁸ election: the `aggregate` job counts it by verifying every ballot proof (no aggregation), the
/// result folder holds the ballot list and the SHA-256 record of the N_e, and `chain_write` sends the
/// proofless packet with that record to Anvil and queues the packet for Arweave. A ballot whose proof does
/// not verify stops the count.
#[tokio::test]
#[ignore = "needs PostgreSQL, anvil and forge build (make test-aggregator)"]
async fn a_babybear8_election_is_counted_and_reaches_the_chain() {
    use zk_pqc_voting_aggregator::recount::nullifier_record;
    use zkv_api::wide::BallotEntry as WideEntry;
    use zkv_circuits::receipts::wide_receipt_commitment;

    let db = TestDb::new(Database::Voting).await.unwrap();
    let root = scratch("bb8");
    let chain = chain_env(&root).await;
    let (w, lines) = worker(
        &db.pool,
        chain.settings.clone(),
        chain.paths.clone(),
        &root,
        EthProfile::Anvil,
    );

    // A ballot whose proof is for another vote: the count stops, nothing is stored.
    let bad = WideElection::new(2, Some(&chain.contracts));
    bad.as_narrow_shell().insert(&db.pool, "counting").await;
    let (n, proof) = bad.ballot(0, Vote(1));
    insert_ballot(
        &db.pool,
        &bad.as_narrow_shell(),
        &n.0.to_bytes(),
        2,
        &proof,
        "stored",
    )
    .await;
    publish_wide_list(
        &db.pool,
        bad.id,
        &[WideEntry {
            nullifier: n,
            vote: Vote(2),
        }],
    )
    .await;
    enqueue(&db.pool, JobKind::Aggregate, &bad.as_narrow_shell()).await;
    assert_eq!(run_one(&w).await.as_deref(), Some("invalid_ballot"));
    // A ballot that does not verify is not noted as verified.
    let refused = noted(&db.pool, &bad.as_narrow_shell().key()).await;
    assert_eq!(refused, ["count started 0/1", "count retry"]);
    let results: i64 = sqlx::query_scalar("SELECT count(*) FROM results")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(results, 0);

    // Two ballots of three voters.
    let e = WideElection::new(3, Some(&chain.contracts));
    let shell = e.as_narrow_shell();
    shell.insert(&db.pool, "counting").await;
    let mut entries = Vec::new();
    for (i, vote) in [(0usize, Vote(1)), (1, Vote(0))] {
        let (n, proof) = e.ballot(i, vote);
        insert_ballot(&db.pool, &shell, &n.0.to_bytes(), vote.0, &proof, "stored").await;
        entries.push(WideEntry { nullifier: n, vote });
    }
    let list = publish_wide_list(&db.pool, e.id, &entries).await;
    enqueue(&db.pool, JobKind::Aggregate, &shell).await;
    assert_eq!(run_one(&w).await, None, "{:?}", lines.lock().unwrap());
    let count = [
        "count started 0/2",
        "count verified 2/2",
        "count finished 2/2",
    ];
    assert_eq!(noted(&db.pool, &shell.key()).await, count);

    // The result is the ballots': tally, counts and the receipt commitment over the list.
    entries.sort_by_key(|e| e.nullifier);
    let pairs: Vec<_> = entries.iter().map(|e| (e.nullifier, e.vote)).collect();
    let commitment = wide_receipt_commitment(&pairs);
    type Row = (Vec<i32>, i32, i32, i32, Vec<u8>);
    let row: Row = sqlx::query_as(
        "SELECT tally, eligible, commitments, valid_ballots, receipt_commitment FROM results \
         WHERE election_id = $1",
    )
    .bind(shell.key())
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(
        row,
        (vec![1, 1, 0], 3, 3, 2, commitment.to_bytes().to_vec())
    );
    let dir = root.join("results").join(e.id.to_hex());
    assert_eq!(std::fs::read(dir.join(BALLOT_LIST)).unwrap(), list);
    let nullifiers: Vec<_> = pairs.iter().map(|p| p.0).collect();
    let record = nullifier_record(&nullifiers);
    assert_eq!(
        std::fs::read(dir.join(NULLIFIERS)).unwrap(),
        record.concat()
    );

    // The administration signs it; a result that is not the list's does not go with the folder.
    let (draft, _) = zkv_db::voting::stored_result_wide(&db.pool, &e.id)
        .await
        .unwrap()
        .unwrap();
    let mut wrong = draft.clone();
    wrong.tally = vec![2, 0, 0];
    std::fs::write(
        dir.join(SIGNED_RESULT),
        to_canonical_bytes(&Signed::sign(wrong, &e.admin).unwrap()).unwrap(),
    )
    .unwrap();
    assert!(chain_cmd::load_folder(&dir).is_err());
    let signed = to_canonical_bytes(&Signed::sign(draft, &e.admin).unwrap()).unwrap();
    sqlx::query("UPDATE results SET signed_result = $1 WHERE election_id = $2")
        .bind(&signed)
        .bind(shell.key())
        .execute(&db.pool)
        .await
        .unwrap();
    enqueue(&db.pool, JobKind::ChainWrite, &shell).await;
    assert_eq!(run_one(&w).await, None, "{:?}", lines.lock().unwrap());

    // On the chain: the proofless packet and the SHA-256 record; on Arweave: the packet, no layer proof.
    let folder = chain_cmd::load_folder(&dir).unwrap();
    assert_eq!(folder.nullifiers.as_deref(), Some(&record[..]));
    let packet = zkv_core::ResultPacket::from_bytes(&folder.packet).unwrap();
    assert_eq!(to_canonical_bytes(&packet.result).unwrap(), signed);
    assert!(ChainPacket::from_bytes(&folder.packet).is_err());
    let file = root.join("bb8-packet.bin");
    let mut out = Vec::new();
    chain_cmd::run(
        Command::Read {
            network: EthProfile::Anvil,
            writer: institution().to_hex(),
            election: e.id.to_hex(),
            out: Some(file.clone()),
        },
        &chain.settings,
        &chain.paths,
        &mut NoTerminal,
        &mut out,
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), folder.packet);
    let out = String::from_utf8(out).unwrap();
    assert!(
        out.contains("nullifiers: 2 recorded, closed: true"),
        "{out}"
    );
    let items: Vec<String> =
        sqlx::query_scalar("SELECT kind FROM arweave_items WHERE election_id = $1 ORDER BY kind")
            .bind(shell.key())
            .fetch_all(&db.pool)
            .await
            .unwrap();
    assert_eq!(items, ["aggregate-proof", "ballot-list"]);
    std::fs::remove_dir_all(&root).unwrap();
    db.cleanup().await.unwrap();
}
