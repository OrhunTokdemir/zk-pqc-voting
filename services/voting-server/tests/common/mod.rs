// SPDX-License-Identifier: MIT OR Apache-2.0

//! Test harness for the voting server. Every test needs the PostgreSQL of `make db-up` and is
//! `#[ignore]`d so a plain `cargo test` works without it; `make test-db` runs them.
//!
//! Each test gets its own migrated schema, fixed public test keys (1 = e-Devlet, 2 = admin, 3 = voting
//! server), a clock it controls, a log it can read, a stand-in for e-Devlet's anonymous listener (a real
//! HTTP server on loopback that serves whatever eligibility tree the test sets) and the real verifier
//! worker, either running in the background or driven one job at a time. Requests go straight into the
//! router (no sockets); the peer address is set per request, as `zkv_net::serve` would.

#![allow(dead_code)] // each test file uses a different subset

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request, StatusCode};
use tokio::task::JoinHandle;
use tower::ServiceExt as _;
use zk_pqc_voting_voting_server::guard::AllowedOrigins;
use zk_pqc_voting_voting_server::scheduler::{self, Pass};
use zk_pqc_voting_voting_server::{AppState, StateConfig, router};
use zkv_api::API_VERSION;
use zkv_api::admin::PublishElectionRequest;
use zkv_api::edevlet::EligibilityTree;
use zkv_api::voting::{VotingRootRequest, VotingTreeDraft};
use zkv_circuits::stark::{BallotInput, PermitInput, prove_ballot, prove_permit, serialize};
use zkv_core::codec::to_canonical_bytes;
use zkv_core::manifest::{
    ArweaveSettings, Candidate, EthereumSettings, FORMAT_VERSION, Manifest, ManifestKeys,
    NamedAddress, Schedule, SignedManifest, SolanaAddress, VoterCriteria,
};
use zkv_core::merkle::MerkleTree;
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::statement::{EligibilityRoot, Permit, Signed};
use zkv_core::{ElectionId, Secret, Vote};
use zkv_db::Database;
use zkv_db::testing::TestDb;
use zkv_net::client::{Client, Endpoint};
use zkv_net::http::limiter::RateLimit;
use zkv_net::http::peers::{PeerAllowList, VoterAccess};
use zkv_pq_crypto::mldsa::{Seed, SigningKey};
use zkv_verifier_worker::Worker;

pub const NEEDS_DB: &str = "PostgreSQL is not reachable: run `make db-up` (or use `make test-db`)";

/// Schedule of the test election (Unix seconds).
pub const CUTOFF: u64 = 1_800_000_000; // 2027-01-15
pub const PREP_END: u64 = CUTOFF + 86_400;
pub const VOTE_START: u64 = PREP_END + 3_600;
pub const VOTE_END: u64 = VOTE_START + 86_400;
pub const DEPTH: u8 = 3;
/// Two candidates and the blank vote.
pub const CHOICES: u32 = 3;

/// Public test keys from fixed seeds: 1 = e-Devlet, 2 = admin, 3 = voting server.
pub fn key(b: u8) -> SigningKey {
    SigningKey::from_seed(&Seed::from_bytes([b; 32])).unwrap()
}

pub fn election() -> ElectionId {
    ElectionId::from_bytes(&[5; 28]).unwrap()
}

pub fn voter(b: u8) -> Secret {
    Secret::from_bytes([b; 32])
}

/// What the stand-in e-Devlet answers to any request: status and body.
type EdevletAnswer = Arc<Mutex<(StatusCode, Vec<u8>)>>;

pub struct Harness {
    pub db: TestDb,
    pub state: Arc<AppState>,
    pub router: Router,
    pub clock: Arc<AtomicU64>,
    pub logs: Arc<Mutex<Vec<String>>>,
    pub worker: Arc<Worker>,
    worker_task: Option<JoinHandle<()>>,
    edevlet_answer: EdevletAnswer,
    edevlet_task: JoinHandle<()>,
    pub edevlet: SigningKey,
    pub admin: SigningKey,
    pub server: SigningKey,
}

impl Harness {
    /// A harness with a rate limit high enough not to matter.
    pub async fn new() -> Self {
        Self::with_rate_limit(RateLimit::new(10_000, 10_000).unwrap()).await
    }

    /// A development-like harness: direct requests allowed, each address under `rate_limit`.
    pub async fn with_rate_limit(rate_limit: RateLimit) -> Self {
        let high = RateLimit::new(10_000, 10_000).unwrap();
        Self::with_access(VoterAccess::new(
            PeerAllowList::default(),
            true,
            high,
            rate_limit,
        ))
        .await
    }

    pub async fn with_access(access: VoterAccess) -> Self {
        let db = TestDb::new(Database::Voting).await.expect(NEEDS_DB);
        let clock = Arc::new(AtomicU64::new(CUTOFF - 3_600));
        let clock_reader = clock.clone();
        let logs: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = |logs: &Arc<Mutex<Vec<String>>>| {
            let logs = logs.clone();
            Arc::new(move |line: &str| logs.lock().unwrap().push(line.to_owned()))
        };

        // Stand-in for e-Devlet's anonymous listener.
        let edevlet_answer: EdevletAnswer =
            Arc::new(Mutex::new((StatusCode::NOT_FOUND, Vec::new())));
        let answer = edevlet_answer.clone();
        let app = Router::new().fallback(move || {
            let answer = answer.clone();
            async move {
                let (status, body) = answer.lock().unwrap().clone();
                (status, body)
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let edevlet_task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let client = Client::new(
            Endpoint::parse(&format!("http://127.0.0.1:{port}")).unwrap(),
            None,
            Duration::from_secs(5),
            4 << 20,
        )
        .unwrap();

        let (edevlet, admin, server) = (key(1), key(2), key(3));
        let state = AppState::new(
            db.pool.clone(),
            StateConfig {
                server_key: server.public_key().clone(),
                admin_key: admin.public_key().clone(),
                origins: AllowedOrigins::parse("http://127.0.0.1:3000").unwrap(),
                access,
                edevlet: client,
                clock: Arc::new(move || clock_reader.load(Ordering::SeqCst)),
                log: sink(&logs),
            },
        )
        .await
        .unwrap();
        let worker = Arc::new(Worker {
            pool: db.pool.clone(),
            signer: key(3),
            log: sink(&logs),
        });
        Self {
            router: router(state.clone()),
            db,
            state,
            clock,
            logs,
            worker,
            worker_task: None,
            edevlet_answer,
            edevlet_task,
            edevlet,
            admin,
            server,
        }
    }

    pub fn set_time(&self, t: u64) {
        self.clock.store(t, Ordering::SeqCst);
    }

    /// Runs the verifier worker in the background (two jobs at once), as in production.
    pub fn start_worker(&mut self) {
        let worker = self.worker.clone();
        self.worker_task = Some(tokio::spawn(async move {
            zkv_verifier_worker::run(worker, 2).await.unwrap();
        }));
    }

    /// Finishes every queued verification job, one at a time.
    pub async fn process_all(&self) {
        while zkv_verifier_worker::process_one(&self.worker)
            .await
            .unwrap()
        {}
    }

    pub async fn tick(&self) -> Pass {
        scheduler::tick(&self.state).await.unwrap()
    }

    /// What the stand-in e-Devlet answers from now on.
    pub fn edevlet_answers(&self, status: StatusCode, body: Vec<u8>) {
        *self.edevlet_answer.lock().unwrap() = (status, body);
    }

    pub async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&self.db.pool)
            .await
            .unwrap()
    }

    pub async fn phase(&self) -> String {
        sqlx::query_scalar("SELECT phase FROM elections WHERE election_id = $1")
            .bind(election().to_bytes().as_slice())
            .fetch_one(&self.db.pool)
            .await
            .unwrap()
    }

    /// The kind of every queued Arweave upload (the `arweave_items` row each job names), in queue order.
    pub async fn arweave_items(&self) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT a.kind FROM jobs j JOIN arweave_items a ON a.id = (j.payload->>'item')::bigint \
             WHERE j.kind = 'arweave_upload' ORDER BY j.id",
        )
        .fetch_all(&self.db.pool)
        .await
        .unwrap()
    }

    /// `(proof_id, payload)` of every queued Arweave item of `kind`, in queue order.
    pub async fn arweave_payloads(&self, kind: &str) -> Vec<(Option<Vec<u8>>, Vec<u8>)> {
        sqlx::query_as(
            "SELECT a.proof_id, a.payload FROM jobs j \
             JOIN arweave_items a ON a.id = (j.payload->>'item')::bigint \
             WHERE j.kind = 'arweave_upload' AND a.kind = $1 ORDER BY j.id",
        )
        .bind(kind)
        .fetch_all(&self.db.pool)
        .await
        .unwrap()
    }

    pub fn logs(&self) -> Vec<String> {
        self.logs.lock().unwrap().clone()
    }

    /// Fails if any log line contains one of `values` (hex or standard base64 of the bytes).
    pub fn assert_logs_do_not_contain(&self, values: &[Vec<u8>]) {
        use base64::Engine as _;
        let logs = self.logs().join("\n");
        for v in values {
            let hex: String = v.iter().map(|b| format!("{b:02x}")).collect();
            let b64 = base64::engine::general_purpose::STANDARD.encode(v);
            assert!(
                !logs.contains(&hex),
                "a log line contains a voter value (hex)"
            );
            assert!(
                !logs.contains(&b64),
                "a log line contains a voter value (base64)"
            );
        }
    }

    pub async fn cleanup(mut self) {
        if let Some(task) = self.worker_task.take() {
            task.abort();
            let _ = task.await;
        }
        self.edevlet_task.abort();
        let Self {
            db,
            state,
            router,
            worker,
            ..
        } = self;
        drop(router);
        drop(worker);
        drop(state);
        db.cleanup().await.unwrap();
    }
}

/// An answer: status, headers, body.
pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Answer {
    pub fn json<T: serde::de::DeserializeOwned>(&self) -> T {
        serde_json::from_slice(&self.body).unwrap_or_else(|e| {
            panic!(
                "{}: {e}: {}",
                self.status,
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    /// The `code` of an error body.
    pub fn code(&self) -> String {
        let v: serde_json::Value = serde_json::from_slice(&self.body).unwrap_or_default();
        v["code"].as_str().unwrap_or("").to_owned()
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub fn peer(last: u8) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, last], 40_000))
}

/// Sends `request` (with the peer address attached) to the router.
pub async fn send(h: &Harness, request: Request<Body>) -> Answer {
    send_from(h, request, peer(1)).await
}

/// Sends `request` from the address `from`.
pub async fn send_from(h: &Harness, mut request: Request<Body>, from: SocketAddr) -> Answer {
    request.extensions_mut().insert(ConnectInfo(from));
    let response = h.router.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status,
        headers: parts.headers,
        body: axum::body::to_bytes(body, 64 << 20).await.unwrap(),
    }
}

/// A JSON POST as the relay would send it (no Origin, no cookies).
pub fn post(path: &str, body: impl Into<Body>) -> Request<Body> {
    Request::post(path)
        .header("content-type", "application/json")
        .body(body.into())
        .unwrap()
}

pub fn get(path: &str) -> Request<Body> {
    Request::get(path).body(Body::empty()).unwrap()
}

pub async fn post_json(h: &Harness, path: &str, body: &impl serde::Serialize) -> Answer {
    send(h, post(path, serde_json::to_vec(body).unwrap())).await
}

/// The test election: two candidates and the blank vote, depth 3, keys 1/2/3.
pub fn manifest(id: ElectionId) -> Manifest {
    Manifest {
        format_version: FORMAT_VERSION,
        election_id: id,
        name: "Oylama sunucusu testi".into(),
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
                description: "İkinci aday".into(),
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
            registration_cutoff: CUTOFF,
            preparation_start: CUTOFF,
            preparation_end: PREP_END,
            voting_start: VOTE_START,
            voting_end: VOTE_END,
        },
        tree_depth: DEPTH,
        proof_profile: zkv_core::manifest::ProofProfile::BabyBear4 { group_size: 2 },
        ethereum: EthereumSettings {
            profile: EthProfile::Anvil,
            chain_id: 31_337,
            contracts: vec![NamedAddress {
                name: "proof-registry".into(),
                address: zkv_core::manifest::EthAddress([2; 20]),
            }],
            // Anvil's public test account #0.
            institution_address: "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266"
                .parse()
                .unwrap(),
        },
        arweave: ArweaveSettings {
            profile: ArweaveProfile::Arlocal,
            publisher: SolanaAddress([7; 32]),
        },
        keys: ManifestKeys {
            e_devlet: key(1).public_key().clone(),
            admin: key(2).public_key().clone(),
            server: key(3).public_key().clone(),
        },
    }
}

pub fn signed_manifest(m: Manifest) -> SignedManifest {
    m.sign(&key(2)).unwrap()
}

pub fn publish_body(m: &SignedManifest) -> PublishElectionRequest {
    PublishElectionRequest {
        v: API_VERSION,
        manifest: m.clone(),
        images: Vec::new(),
    }
}

/// Publishes the test election.
pub async fn publish(h: &Harness) {
    let a = post_json(
        h,
        "/v1/elections",
        &publish_body(&signed_manifest(manifest(election()))),
    )
    .await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
}

/// The eligibility tree e-Devlet would build for `voters` (by their K), signed with `signer`.
pub fn eligibility_tree(voters: &[u8], signer: &SigningKey) -> (EligibilityTree, MerkleTree) {
    let e = election();
    let leaves = voters
        .iter()
        .map(|&b| *voter(b).registration_key().eligibility_leaf(&e).digest())
        .collect::<Vec<_>>();
    let count = leaves.len();
    let tree = MerkleTree::build_sorted(leaves, usize::from(DEPTH)).unwrap();
    let published = EligibilityTree {
        v: API_VERSION,
        root: Signed::sign(
            EligibilityRoot {
                election_id: e,
                root: tree.root(),
                leaf_count: count as u32,
                tree_depth: DEPTH,
            },
            signer,
        )
        .unwrap(),
        leaves: tree.leaves()[..count]
            .iter()
            .map(|d| zkv_core::EligibilityLeaf(*d))
            .collect(),
    };
    (published, tree)
}

/// Publishes the election, lets the scheduler fetch the eligibility tree of `voters` at the cutoff,
/// and returns that tree. The election is then in `preparation`.
pub async fn to_preparation(h: &Harness, voters: &[u8]) -> MerkleTree {
    publish(h).await;
    let (published, tree) = eligibility_tree(voters, &h.edevlet);
    h.edevlet_answers(StatusCode::OK, serde_json::to_vec(&published).unwrap());
    h.set_time(CUTOFF);
    assert_eq!(h.tick().await.fetched, 1);
    assert_eq!(h.phase().await, "preparation");
    tree
}

/// e-Devlet's permit for `b`'s C_e.
pub fn permit(b: u8) -> Signed<Permit> {
    Signed::sign(
        Permit {
            election_id: election(),
            commitment: voter(b).commitment(&election()),
        },
        &key(1),
    )
    .unwrap()
}

/// Proof 1 of voter `b` against the eligibility tree.
pub fn permit_proof(b: u8, tree: &MerkleTree) -> Vec<u8> {
    let e = election();
    let s = voter(b);
    let leaf = *s.registration_key().eligibility_leaf(&e).digest();
    let path = tree.path(tree.position(&leaf).unwrap()).unwrap();
    let (proof, _) = prove_permit(&PermitInput {
        secret: &s,
        election_id: &e,
        path: &path,
        eligibility_root: tree.root(),
    })
    .unwrap();
    serialize(&proof)
}

pub fn commitment_body(b: u8, proof: &[u8]) -> serde_json::Value {
    use base64::Engine as _;
    serde_json::json!({
        "v": API_VERSION,
        "permit": permit(b),
        "proof": base64::engine::general_purpose::STANDARD.encode(proof),
    })
}

/// Records the commitments of `voters` as accepted, without proofs (the ballot tests need a voting
/// tree, not proof 1).
pub async fn accept_directly(h: &Harness, voters: &[u8]) {
    for &b in voters {
        sqlx::query(
            "INSERT INTO commitments (election_id, commitment, permit, state) \
             VALUES ($1, $2, $3, 'accepted')",
        )
        .bind(election().to_bytes().as_slice())
        .bind(
            voter(b)
                .commitment(&election())
                .digest()
                .to_bytes()
                .as_slice(),
        )
        .bind(to_canonical_bytes(&permit(b)).unwrap())
        .execute(&h.db.pool)
        .await
        .unwrap();
    }
}

/// From preparation to voting: freeze at the end of preparation, sign the draft root as the
/// administration, open at the voting start. Returns the voting tree.
pub async fn to_voting(h: &Harness) -> MerkleTree {
    h.set_time(PREP_END);
    assert_eq!(h.tick().await.frozen, 1);
    let draft: VotingTreeDraft = send(
        h,
        get(&format!(
            "/v1/elections/{}/voting-tree/draft",
            election().to_hex()
        )),
    )
    .await
    .json();
    let root = Signed::sign(draft.root.clone(), &h.admin).unwrap();
    let a = post_json(
        h,
        &format!("/v1/elections/{}/voting-root", election().to_hex()),
        &VotingRootRequest {
            v: API_VERSION,
            root,
        },
    )
    .await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    h.set_time(VOTE_START);
    assert_eq!(h.tick().await.opened, 1);
    assert_eq!(h.phase().await, "voting");
    let leaves = draft
        .leaves
        .iter()
        .map(|l| *l.commitment.digest())
        .collect();
    MerkleTree::build_sorted(leaves, usize::from(DEPTH)).unwrap()
}

/// Proof 2 of voter `b` for `vote` against the voting tree.
pub fn ballot_proof(b: u8, tree: &MerkleTree, vote: u32) -> Vec<u8> {
    let e = election();
    let s = voter(b);
    let c = *s.commitment(&e).digest();
    let path = tree.path(tree.position(&c).unwrap()).unwrap();
    let (proof, _) = prove_ballot(&BallotInput {
        secret: &s,
        election_id: &e,
        path: &path,
        voting_root: tree.root(),
        vote: Vote(vote),
        choices: CHOICES,
    })
    .unwrap();
    serialize(&proof)
}

/// A ballot request of voter `b` with `vote` and `proof` (which may be for another vote).
pub fn ballot_body(b: u8, vote: u32, proof: &[u8]) -> serde_json::Value {
    use base64::Engine as _;
    serde_json::json!({
        "v": API_VERSION,
        "election_id": election(),
        "nullifier": voter(b).nullifier(&election()),
        "vote": vote,
        "proof": base64::engine::general_purpose::STANDARD.encode(proof),
    })
}
