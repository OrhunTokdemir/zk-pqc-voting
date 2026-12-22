// SPDX-License-Identifier: MIT OR Apache-2.0

//! Test harness for the admin API. Every test needs the PostgreSQL of `make db-up` and is `#[ignore]`d so a
//! plain `cargo test` works without it; `make test-db` runs them.
//!
//! Each test gets its own migrated schema, fixed public test keys (1 = e-Devlet, 2 = admin, 3 = voting
//! server), a clock it controls, a folder for the aggregator's results and the contracts' addresses, and a
//! stand-in node (a real HTTP server on loopback) that answers the Ethereum, Solana and OHTTP gateway
//! questions. Requests go straight into the router (no sockets).

#![allow(dead_code)] // each test file uses a different subset

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request, StatusCode, header};
use tokio::task::JoinHandle;
use tower::ServiceExt as _;
use zk_pqc_voting_admin_api::auth::SessionLimits;
use zk_pqc_voting_admin_api::drafts::Template;
use zk_pqc_voting_admin_api::keys::OhttpKeys;
use zk_pqc_voting_admin_api::wallets::{Nodes, Wallets, Warnings};
use zk_pqc_voting_admin_api::{AppState, StateConfig, router};
use zkv_api::API_VERSION;
use zkv_api::admin::{
    AdminLoginRequest, AdminLoginResponse, ChallengeResponse, EmptyRequest, SessionRequest,
};
use zkv_chain::profile::{AddressOverrides, Fork, Target};
use zkv_chain::secret::Secret;
use zkv_core::manifest::{
    ArweaveSettings, Candidate, EthAddress, EthereumSettings, FORMAT_VERSION, Manifest,
    ManifestKeys, NamedAddress, Schedule, SolanaAddress, VoterCriteria, contract,
};
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::{ElectionId, domains};
use zkv_db::Database;
use zkv_db::testing::TestDb;
use zkv_net::client::{Client, Endpoint};
use zkv_net::http::guard::AllowedOrigins;
use zkv_pq_crypto::mldsa::{Seed, SigningKey};

pub const NEEDS_DB: &str = "PostgreSQL is not reachable: run `make db-up` (or use `make test-db`)";
pub const ORIGIN: &str = "http://127.0.0.1:3001";
pub const START: u64 = 1_800_000_000; // 2027-01-15
/// `SESSION_TTL_SECONDS` and `SESSION_IDLE_SECONDS` of the tests.
pub const TTL: u64 = 28_800;
pub const IDLE: u64 = 1_800;
/// Part of the stand-in node's addresses, as a provider's API key would be. Never in an answer.
pub const NODE_KEY: &str = "v2/Not-A-Real-Api-Key-0123456789";

/// `SEPOLIA_BUDGET_ETH` of the tests: 0.1 SepoliaETH.
pub const STEP_WEI: u128 = 100_000_000_000_000_000;

/// Public test keys from fixed seeds: 1 = e-Devlet, 2 = admin, 3 = voting server.
pub fn key(b: u8) -> SigningKey {
    SigningKey::from_seed(&Seed::from_bytes([b; 32])).unwrap()
}

/// What the stand-in node answers: path → status and body, set by the test. JSON-RPC calls arrive as
/// `<path> <method>`.
pub type NodeAnswers = Arc<Mutex<std::collections::BTreeMap<String, (StatusCode, String)>>>;

pub struct Harness {
    pub db: TestDb,
    pub state: Arc<AppState>,
    pub router: Router,
    pub clock: Arc<AtomicU64>,
    pub admin: SigningKey,
    /// A scratch folder: `results/` and `deployments/`.
    pub folder: PathBuf,
    pub node: NodeAnswers,
    /// Every question the node was asked.
    pub asked: Arc<Mutex<Vec<String>>>,
    node_url: String,
    node_task: JoinHandle<()>,
}

/// What a harness can choose.
pub struct Options {
    pub eth_profile: EthProfile,
    pub arweave_profile: ArweaveProfile,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            eth_profile: EthProfile::Anvil,
            arweave_profile: ArweaveProfile::Arlocal,
        }
    }
}

static NEXT: AtomicU64 = AtomicU64::new(0);

impl Harness {
    pub async fn new() -> Self {
        Self::with(Options::default()).await
    }

    pub async fn with(options: Options) -> Self {
        let db = TestDb::new(Database::Voting).await.expect(NEEDS_DB);
        let folder = std::env::temp_dir().join(format!(
            "zkv-admin-api-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("results")).unwrap();
        std::fs::create_dir_all(folder.join("deployments")).unwrap();

        let node = NodeAnswers::default();
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let (node_url, node_task) = start_node(node.clone(), asked.clone()).await;

        let clock = Arc::new(AtomicU64::new(START));
        let reader = clock.clone();
        let admin = key(2);
        let chain_id = match options.eth_profile {
            EthProfile::Sepolia => 11_155_111,
            _ => 31_337,
        };
        let node_secret = || Secret::new(format!("{node_url}/{NODE_KEY}"));
        let config = StateConfig {
            admin_key: admin.public_key().clone(),
            origins: AllowedOrigins::parse(ORIGIN).unwrap(),
            session: SessionLimits {
                ttl: TTL,
                idle: IDLE,
            },
            template: Template {
                eth_profile: options.eth_profile,
                chain_id,
                deployments: folder.join("deployments"),
                overrides: AddressOverrides::default(),
                arweave_profile: options.arweave_profile,
                group_size: 4,
                e_devlet: key(1).public_key().clone(),
                server: key(3).public_key().clone(),
            },
            sepolia_step_wei: STEP_WEI,
            // Never a request to a price service from a test.
            prices: zk_pqc_voting_admin_api::prices::Prices::off(),
            wallets: Wallets::new(
                Nodes {
                    ethereum: Target {
                        profile: options.eth_profile,
                        rpc_url: node_secret(),
                        chain_id,
                        fork: Fork::Osaka,
                        signer: None,
                    },
                    solana: (options.arweave_profile == ArweaveProfile::TurboDev).then(node_secret),
                    arweave: Some(node_url.clone()),
                },
                Warnings {
                    sepolia_wei: 1_000_000_000_000_000_000,
                    lamports: 500_000_000,
                    winc: 2_000_000_000_000,
                },
            )
            .unwrap(),
            ohttp_keys: OhttpKeys::Gateway(
                Client::new(
                    Endpoint::parse(&node_url).unwrap(),
                    None,
                    Duration::from_secs(5),
                    1 << 20,
                )
                .unwrap(),
            ),
            results_dir: folder.join("results"),
            clock: Arc::new(move || reader.load(Ordering::SeqCst)),
        };
        let state = AppState::new(db.pool.clone(), config).unwrap();
        Self {
            router: router(state.clone()),
            db,
            state,
            clock,
            admin,
            folder,
            node,
            asked,
            node_url,
            node_task,
        }
    }

    pub fn set_time(&self, t: u64) {
        self.clock.store(t, Ordering::SeqCst);
    }

    /// What the node answers to `question` (a path, or `<path> <JSON-RPC method>`) from now on.
    pub fn node_answers(&self, question: &str, status: StatusCode, body: impl Into<String>) {
        self.node
            .lock()
            .unwrap()
            .insert(question.into(), (status, body.into()));
    }

    /// A JSON-RPC result of the node.
    pub fn rpc_answers(&self, method: &str, result: serde_json::Value) {
        self.node_answers(
            &format!("/{NODE_KEY} {method}"),
            StatusCode::OK,
            result.to_string(),
        );
    }

    /// The node's own address: nothing an answer may hold.
    pub fn node_address(&self) -> &str {
        self.node_url.trim_start_matches("http://")
    }

    pub async fn send(&self, mut request: Request<Body>) -> Answer {
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40_000))));
        let response = self.router.clone().oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        Answer {
            status: parts.status,
            headers: parts.headers,
            body: axum::body::to_bytes(body, 64 << 20).await.unwrap(),
        }
    }

    /// A `POST` as the panel sends it, with the session cookie if there is one.
    pub async fn post(
        &self,
        path: &str,
        session: Option<&str>,
        body: &impl serde::Serialize,
    ) -> Answer {
        let mut request = Request::post(path)
            .header("content-type", "application/json")
            .header("origin", ORIGIN);
        if let Some(cookie) = session {
            request = request.header("cookie", cookie);
        }
        self.send(
            request
                .body(serde_json::to_vec(body).unwrap().into())
                .unwrap(),
        )
        .await
    }

    pub async fn get(&self, path: &str, session: Option<&str>) -> Answer {
        let mut request = Request::get(path);
        if let Some(cookie) = session {
            request = request.header("cookie", cookie);
        }
        self.send(request.body(Body::empty()).unwrap()).await
    }

    pub async fn challenge(&self) -> String {
        let a = self
            .post("/v1/admin/challenge", None, &EmptyRequest::default())
            .await;
        assert_eq!(a.status, StatusCode::OK, "{}", a.text());
        a.json::<ChallengeResponse>().challenge
    }

    /// The one-use token of a login with `signer`'s key.
    pub async fn login(&self, signer: &SigningKey) -> Answer {
        let challenge = self.challenge().await;
        self.post("/v1/admin/login", None, &login_body(signer, &challenge))
            .await
    }

    pub async fn open(&self, token: &str) -> Answer {
        self.post(
            "/v1/admin/session",
            None,
            &SessionRequest {
                v: API_VERSION,
                token: token.into(),
            },
        )
        .await
    }

    /// A new session; returns the `Cookie` header's value.
    pub async fn session(&self) -> String {
        let a = self.login(&self.admin).await;
        assert_eq!(a.status, StatusCode::OK, "{}", a.text());
        let a = self.open(&a.json::<AdminLoginResponse>().token).await;
        assert_eq!(a.status, StatusCode::OK, "{}", a.text());
        a.cookie()
    }

    /// `(action, has an actor, election)` of the whole audit log, oldest first.
    pub async fn audit(&self) -> Vec<(String, bool, Option<Vec<u8>>)> {
        sqlx::query_as("SELECT action, actor IS NOT NULL, election_id FROM audit_log ORDER BY id")
            .fetch_all(&self.db.pool)
            .await
            .unwrap()
    }

    /// The addresses the writers report, and the contracts' file of this network.
    pub async fn prepare_network(&self) {
        let t = &self.state.template;
        for (role, chain, profile, address) in [
            (
                zkv_db::wallets::CHAIN_WRITER,
                "ethereum",
                t.eth_profile.as_str(),
                INSTITUTION,
            ),
            (
                zkv_db::wallets::ARWEAVE_WRITER,
                "solana",
                t.arweave_profile.as_str(),
                publisher().as_str(),
            ),
        ] {
            zkv_db::wallets::report(&self.db.pool, role, chain, profile, address)
                .await
                .unwrap();
        }
        std::fs::write(
            t.deployments.join(format!("{}.json", t.chain_id)),
            serde_json::json!({
                "chain_id": t.chain_id,
                "block": 1,
                "nullifier-registry": format!("0x{}", "11".repeat(20)),
                "proof-registry": format!("0x{}", "22".repeat(20)),
                "sstore2-store": format!("0x{}", "33".repeat(20)),
            })
            .to_string(),
        )
        .unwrap();
    }

    /// Stores `m` as published by the voting server, in `phase`.
    pub async fn insert_election(&self, m: &Manifest, phase: &str) {
        let s = &m.schedule;
        let time = |t: u64| i64::try_from(t).unwrap();
        sqlx::query(
            "INSERT INTO elections (election_id, manifest, phase, registration_cutoff, \
                preparation_start, preparation_end, voting_start, voting_end) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(m.election_id.to_bytes().as_slice())
        .bind(
            m.clone()
                .sign(&self.admin)
                .unwrap()
                .to_canonical_bytes()
                .unwrap(),
        )
        .bind(phase)
        .bind(time(s.registration_cutoff))
        .bind(time(s.preparation_start))
        .bind(time(s.preparation_end))
        .bind(time(s.voting_start))
        .bind(time(s.voting_end))
        .execute(&self.db.pool)
        .await
        .unwrap();
    }

    pub async fn set_phase(&self, id: &ElectionId, phase: &str) {
        sqlx::query("UPDATE elections SET phase = $2 WHERE election_id = $1")
            .bind(id.to_bytes().as_slice())
            .bind(phase)
            .execute(&self.db.pool)
            .await
            .unwrap();
    }

    pub async fn cleanup(self) {
        self.node_task.abort();
        let _ = std::fs::remove_dir_all(&self.folder);
        let Self {
            db, state, router, ..
        } = self;
        drop(router);
        drop(state);
        db.cleanup().await.unwrap();
    }
}

/// The stand-in node on a free loopback port.
async fn start_node(
    answers: NodeAnswers,
    asked: Arc<Mutex<Vec<String>>>,
) -> (String, JoinHandle<()>) {
    let app = Router::new().fallback(move |request: Request<Body>| {
        let (answers, asked) = (answers.clone(), asked.clone());
        async move {
            let path = request.uri().path().to_owned();
            let body = axum::body::to_bytes(request.into_body(), 1 << 20)
                .await
                .unwrap();
            let call: Option<serde_json::Value> = serde_json::from_slice(&body).ok();
            let method = call
                .as_ref()
                .and_then(|c| c["method"].as_str())
                .map(str::to_owned);
            let question = match &method {
                Some(method) => format!("{path} {method}"),
                None => path,
            };
            asked.lock().unwrap().push(question.clone());
            let answer = answers.lock().unwrap().get(&question).cloned();
            let (status, text) = answer.unwrap_or((StatusCode::NOT_FOUND, String::new()));
            // A JSON-RPC answer repeats the question's id.
            let text = match (&call, status) {
                (Some(call), StatusCode::OK) => {
                    let result: serde_json::Value = serde_json::from_str(&text).unwrap();
                    serde_json::json!({"jsonrpc": "2.0", "id": call["id"], "result": result})
                        .to_string()
                }
                _ => text,
            };
            (status, [(header::CONTENT_TYPE, "application/json")], text)
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (url, task)
}

pub fn login_body(signer: &SigningKey, challenge: &str) -> AdminLoginRequest {
    AdminLoginRequest {
        v: API_VERSION,
        public_key: signer.public_key().clone(),
        challenge: challenge.into(),
        signature: signer
            .sign(domains::ADMIN_LOGIN, challenge.as_bytes())
            .unwrap(),
    }
}

/// An answer: status, headers, body.
pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Answer {
    #[track_caller]
    pub fn json<T: serde::de::DeserializeOwned>(&self) -> T {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("{}: {e}: {}", self.status, self.text()))
    }

    /// The `code` of an error body.
    pub fn code(&self) -> String {
        let v: serde_json::Value = serde_json::from_slice(&self.body).unwrap_or_default();
        v["code"].as_str().unwrap_or("").to_owned()
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// The whole `Set-Cookie` value.
    pub fn set_cookie(&self) -> &str {
        self.headers[header::SET_COOKIE].to_str().unwrap()
    }

    /// `name=value` of the cookie that was set: what a browser sends back.
    pub fn cookie(&self) -> String {
        self.set_cookie().split(';').next().unwrap().to_owned()
    }
}

/// Anvil's public test account #0.
pub const INSTITUTION: &str = "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266";

/// The Arweave publisher's address: 32 bytes of value 7, no real account.
pub fn publisher() -> String {
    SolanaAddress([7; 32]).to_string()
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

/// An election with two candidates and the blank vote, keys 1/2/3; `n` tells elections apart.
pub fn manifest(n: u8) -> Manifest {
    Manifest {
        format_version: FORMAT_VERSION,
        election_id: ElectionId::from_bytes(&[n; 28]).unwrap(),
        name: format!("Yönetim testi {n}"),
        candidates: (1..=2)
            .map(|number| Candidate {
                number,
                name: format!("Aday {number}"),
                description: String::new(),
                image: None,
            })
            .collect(),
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
            admin: key(2).public_key().clone(),
            server: key(3).public_key().clone(),
        },
    }
}
