// SPDX-License-Identifier: MIT OR Apache-2.0

//! The real services in this process for the tests of the terminal commands (network.rs) and of the panel
//! (panel.rs): the admin API, the voting server and both listeners of the e-Devlet mock, with their own
//! database schemas and one shared clock. The tool reaches each through a TCP recorder that keeps every byte
//! it sends. Nobody votes, so the result folder is small and no proof is computed.
//!
//! Needs the PostgreSQL of `make db-up`.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::*;
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::task::JoinHandle;
use zk_pqc_voting_admin_api as admin_api;
use zk_pqc_voting_admin_cli::clients::{Clients, Session};
use zk_pqc_voting_admin_cli::commands::{App, KeySource};
use zk_pqc_voting_admin_cli::flow::Flow;
use zk_pqc_voting_admin_cli::keyfile;
use zk_pqc_voting_admin_cli::sign::Trust;
use zk_pqc_voting_admin_cli::text::Lang;
use zk_pqc_voting_edevlet_mock as edevlet;
use zk_pqc_voting_voting_server as voting;
use zkv_api::API_VERSION;
use zkv_api::ImageBytes;
use zkv_api::admin::{DraftCandidate, DraftCreated, DraftProfile, DraftRequest};
use zkv_api::publication::BallotList;
use zkv_chain::profile::{AddressOverrides, Fork, Target};
use zkv_chain::secret::Secret as NodeUrl;
use zkv_circuits::publish::{MANIFEST, VOTING_ROOT, save_ballots, save_empty};
use zkv_core::ElectionId;
use zkv_core::codec::to_canonical_bytes;
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::statement::{Permit, Signed};
use zkv_db::Database;
use zkv_db::testing::TestDb;
use zkv_net::ServeOptions;
use zkv_net::client::{Client, Endpoint};
use zkv_net::http::guard::AllowedOrigins;
use zkv_net::http::limiter::RateLimit;
use zkv_net::http::peers::{PeerAllowList, VoterAccess};

pub const NEEDS_DB: &str = "PostgreSQL is not reachable: run `make db-up` (or use `make test-db`)";
pub const PANEL: &str = "http://127.0.0.1:3001";
pub const VOTER_APP: &str = "http://127.0.0.1:3000";

/// Forwards TCP connections to one service and keeps what the client sent.
pub struct Recorder {
    pub address: SocketAddr,
    pub sent: Arc<Mutex<Vec<u8>>>,
    /// While set, a `POST` gets no answer and does not reach the service.
    pub drops_posts: Arc<AtomicBool>,
    pub task: JoinHandle<()>,
}

impl Recorder {
    pub async fn before(service: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let sent: Arc<Mutex<Vec<u8>>> = Arc::default();
        let drops_posts = Arc::new(AtomicBool::new(false));
        let (keep, drops) = (sent.clone(), drops_posts.clone());
        let task = tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                let (keep, drops) = (keep.clone(), drops.load(Ordering::SeqCst));
                tokio::spawn(async move {
                    let Ok(server) = connect(service).await else {
                        return;
                    };
                    let (mut from_client, mut to_client) = client.into_split();
                    let (mut from_server, mut to_server) = server.into_split();
                    let answers = tokio::spawn(async move {
                        let _ = tokio::io::copy(&mut from_server, &mut to_client).await;
                    });
                    let mut buffer = vec![0u8; 64 * 1024];
                    while let Ok(n @ 1..) = from_client.read(&mut buffer).await {
                        keep.lock().unwrap().extend_from_slice(&buffer[..n]);
                        // One request per connection, so the method is at the start of the first piece.
                        if drops && buffer.starts_with(b"POST") {
                            answers.abort();
                            return;
                        }
                        if to_server.write_all(&buffer[..n]).await.is_err() {
                            break;
                        }
                    }
                    let _ = to_server.shutdown().await;
                    let _ = answers.await;
                });
            }
        });
        Self {
            address,
            sent,
            drops_posts,
            task,
        }
    }

    pub fn client(&self) -> Client {
        client(self.address)
    }

    pub fn drop_posts(&self, drop: bool) {
        self.drops_posts.store(drop, Ordering::SeqCst);
    }
}

/// Connects from a loopback address of its own (127.0.1.0–255): an election's commands in a few seconds are
/// more than the admin API takes from one address, and that limit is not what is tested here.
pub async fn connect(service: SocketAddr) -> std::io::Result<TcpStream> {
    static NEXT: AtomicU8 = AtomicU8::new(0);
    let from = [127, 0, 1, NEXT.fetch_add(1, Ordering::SeqCst)];
    let socket = TcpSocket::new_v4()?;
    socket.bind((from, 0).into())?;
    socket.connect(service).await
}

pub fn client(address: SocketAddr) -> Client {
    Client::new(
        Endpoint::parse(&format!("http://{address}")).unwrap(),
        None,
        Duration::from_secs(30),
        64 << 20,
    )
    .unwrap()
}

pub struct World {
    pub voting_db: TestDb,
    pub edevlet_db: TestDb,
    pub voting: Arc<voting::AppState>,
    pub edevlet: Arc<edevlet::AppState>,
    pub admin_api: Recorder,
    pub voting_server: Recorder,
    pub identified: Recorder,
    pub anonymous: Recorder,
    pub services: Vec<JoinHandle<()>>,
    pub clock: Arc<AtomicU64>,
    pub folder: Folder,
    pub key_file: PathBuf,
    /// The proof profile of the election this world prepares (docs/decisions.md, "Faz 11b").
    pub profile: DraftProfile,
}

impl World {
    /// The world of a BabyBear⁴ election.
    pub async fn new() -> Self {
        Self::with_profile(DraftProfile::BabyBear4).await
    }

    /// The world of an election of `profile`: its draft asks for it, its voters' values and its result
    /// folder are of it.
    pub async fn with_profile(profile: DraftProfile) -> Self {
        let voting_db = TestDb::new(Database::Voting).await.expect(NEEDS_DB);
        let edevlet_db = TestDb::new(Database::Edevlet).await.expect(NEEDS_DB);
        let folder = Folder::new();
        for sub in ["results", "deployments"] {
            std::fs::create_dir_all(folder.path().join(sub)).unwrap();
        }
        let key_file = folder.path().join("keys/admin-key.json");
        keyfile::create_from(&key_file, PASSWORD, &ADMIN_SEED).unwrap();

        let time = Arc::new(AtomicU64::new(START));
        let read = time.clone();
        let clock: Arc<dyn Fn() -> u64 + Send + Sync> =
            Arc::new(move || read.load(Ordering::SeqCst));
        let trust = trust();
        let access = || {
            let high = RateLimit::new(10_000, 10_000).unwrap();
            VoterAccess::new(PeerAllowList::default(), true, high, high)
        };
        let mut services = Vec::new();

        let edevlet = edevlet::AppState::new(
            edevlet_db.pool.clone(),
            edevlet::StateConfig {
                signer: key(1),
                admin_key: trust.admin.clone(),
                argon2_cost: edevlet::accounts::Argon2Cost::OWASP_MINIMUM,
                origins: AllowedOrigins::parse(VOTER_APP).unwrap(),
                access: access(),
                clock: clock.clone(),
                rate_exempt: PeerAllowList::default(),
            },
        )
        .await
        .unwrap();
        let identified = serve(&mut services, edevlet::identified_router(edevlet.clone())).await;
        let anonymous = serve(&mut services, edevlet::anonymous_router(edevlet.clone())).await;

        let voting = voting::AppState::new(
            voting_db.pool.clone(),
            voting::StateConfig {
                server_key: trust.server.clone(),
                admin_key: trust.admin.clone(),
                origins: AllowedOrigins::parse(VOTER_APP).unwrap(),
                access: access(),
                edevlet: client(anonymous),
                clock: clock.clone(),
                log: Arc::new(|_: &str| {}),
            },
        )
        .await
        .unwrap();
        let voting_server = serve(&mut services, voting::router(voting.clone())).await;

        let admin_api = admin_api::AppState::new(
            voting_db.pool.clone(),
            admin_api_config(&folder, &trust, clock),
        )
        .unwrap();
        let admin_api = serve(&mut services, admin_api::router(admin_api)).await;
        prepare_network(&voting_db, &folder).await;

        Self {
            voting_db,
            edevlet_db,
            voting,
            edevlet,
            admin_api: Recorder::before(admin_api).await,
            voting_server: Recorder::before(voting_server).await,
            identified: Recorder::before(identified).await,
            anonymous: Recorder::before(anonymous).await,
            services,
            clock: time,
            folder,
            key_file,
            profile,
        }
    }

    fn wide(&self) -> bool {
        self.profile == DraftProfile::BabyBear8
    }

    /// The tool's signing, as its program sets it up.
    pub fn flow(&self) -> Flow {
        let clock = self.clock.clone();
        Flow {
            trust: trust(),
            clients: Clients {
                admin_api: self.admin_api.client().with_origin(PANEL).unwrap(),
                voting: self.voting_server.client(),
                e_devlet: self.identified.client().with_origin(VOTER_APP).unwrap(),
                e_devlet_anonymous: self.anonymous.client(),
            },
            clock: Arc::new(move || clock.load(Ordering::SeqCst)),
        }
    }

    /// The tool, talking to `terminal`.
    pub fn app<'a>(&self, terminal: &'a mut Scripted) -> App<'a> {
        App {
            lang: Lang::Tr,
            flow: self.flow(),
            key: KeySource::File(self.key_file.clone()),
            terminal,
        }
    }

    pub fn set_time(&self, t: u64) {
        self.clock.store(t, Ordering::SeqCst);
    }

    pub async fn tick(&self) {
        edevlet::elections::build_due_trees(&self.edevlet, self.clock.load(Ordering::SeqCst))
            .await
            .unwrap();
        voting::scheduler::tick(&self.voting).await.unwrap();
    }

    pub async fn phase(&self) -> String {
        sqlx::query_scalar("SELECT phase FROM elections")
            .fetch_one(&self.voting_db.pool)
            .await
            .unwrap()
    }

    pub async fn actions(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT action FROM audit_log WHERE actor IS NOT NULL ORDER BY id")
            .fetch_all(&self.voting_db.pool)
            .await
            .unwrap()
    }

    /// Three registered voters, all of age, each with both profiles' K (as a device registers).
    pub async fn register_voters(&self) {
        for b in 1..=3u8 {
            let identity = format!("TEST-{b:04}");
            edevlet::accounts::create_test_account(
                &self.edevlet_db.pool,
                &edevlet::accounts::TestAccount {
                    identity: identity.clone(),
                    password: "voter password".into(),
                    birth_date: "1990-01-01".into(),
                    province: 6,
                },
                edevlet::accounts::Argon2Cost::OWASP_MINIMUM,
            )
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO registrations (identity, registration_key, registration_key_wide) \
                 VALUES ($1, $2, $3)",
            )
            .bind(identity)
            .bind(voter(b).registration_key().0.to_bytes().as_slice())
            .bind(voter(b).registration_key_wide().0.to_bytes().as_slice())
            .execute(&self.edevlet_db.pool)
            .await
            .unwrap();
        }
    }

    /// Voter `b` prepared: the commitment with e-Devlet's permit, as the voting server stores it once the
    /// proof was checked.
    /// In a BabyBear⁸ election the wide C_e with e-Devlet's wide permit.
    pub async fn prepare_voter(&self, id: &ElectionId, b: u8) {
        let (commitment, permit) = if self.wide() {
            let commitment = voter(b).commitment_wide(id);
            let permit = zkv_core::statement::wide::Permit {
                election_id: *id,
                commitment,
            };
            (
                commitment.digest().to_bytes().to_vec(),
                to_canonical_bytes(&Signed::sign(permit, &key(1)).unwrap()).unwrap(),
            )
        } else {
            let commitment = voter(b).commitment(id);
            let permit = Permit {
                election_id: *id,
                commitment,
            };
            (
                commitment.digest().to_bytes().to_vec(),
                to_canonical_bytes(&Signed::sign(permit, &key(1)).unwrap()).unwrap(),
            )
        };
        sqlx::query(
            "INSERT INTO commitments (election_id, commitment, permit, state) \
             VALUES ($1, $2, $3, 'accepted')",
        )
        .bind(id.to_bytes().as_slice())
        .bind(commitment)
        .bind(permit)
        .execute(&self.voting_db.pool)
        .await
        .unwrap();
    }

    /// The stored draft of [`draft_request`].
    pub async fn store_draft(&self) -> ElectionId {
        let panel = self.admin_api.client().with_origin(PANEL).unwrap();
        let session = Session::open(&panel, &admin()).await.unwrap();
        let request = DraftRequest {
            proof_profile: self.profile,
            ..draft_request()
        };
        let body = serde_json::to_vec(&request).unwrap().into();
        let (status, body) = session
            .forward("/v1/admin/drafts", Some(body), false)
            .await
            .unwrap();
        assert!(status.is_success(), "{body:?}");
        session.close().await;
        serde_json::from_slice::<DraftCreated>(&body)
            .unwrap()
            .election_id
    }

    /// The aggregator's work for an election nobody voted in: the folder and the unsigned result. In a
    /// BabyBear⁸ election the count's folder (services/aggregator/src/recount.rs): the manifest, the voting
    /// root and the wide ballot list, no ballot and no nullifier record; the receipt commitment of no
    /// receipts is the wide zero digest.
    pub async fn aggregate(&self, id: &ElectionId) {
        let (manifest, root): (Vec<u8>, Vec<u8>) =
            sqlx::query_as("SELECT manifest, voting_root FROM elections")
                .fetch_one(&self.voting_db.pool)
                .await
                .unwrap();
        let folder = self.result_folder(id);
        let receipt_commitment = if self.wide() {
            let empty = zkv_api::wide::BallotList::new(*id, vec![])
                .unwrap()
                .to_bytes();
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(MANIFEST), &manifest).unwrap();
            std::fs::write(folder.join(VOTING_ROOT), &root).unwrap();
            save_ballots(&folder, &empty, &[]).unwrap();
            vec![0u8; 60]
        } else {
            let empty = BallotList::new(*id, vec![]).unwrap().to_bytes();
            save_empty(&folder, &manifest, &root, &empty).unwrap();
            vec![0u8; 32]
        };
        sqlx::query(
            "INSERT INTO results (election_id, tally, eligible, commitments, valid_ballots, \
                                  receipt_commitment) VALUES ($1, '{0,0,0}', 3, 2, 0, $2)",
        )
        .bind(id.to_bytes().as_slice())
        .bind(receipt_commitment)
        .execute(&self.voting_db.pool)
        .await
        .unwrap();
    }

    pub fn result_folder(&self, id: &ElectionId) -> PathBuf {
        self.folder.path().join("results").join(id.to_hex())
    }

    pub async fn result_is_signed(&self) -> bool {
        sqlx::query_scalar("SELECT signed_result IS NOT NULL FROM results")
            .fetch_one(&self.voting_db.pool)
            .await
            .unwrap()
    }

    /// Everything the tool sent so far.
    pub fn sent(&self) -> Vec<u8> {
        [
            &self.admin_api,
            &self.voting_server,
            &self.identified,
            &self.anonymous,
        ]
        .iter()
        .flat_map(|r| r.sent.lock().unwrap().clone())
        .collect()
    }

    pub async fn cleanup(self) {
        let Self {
            voting_db,
            edevlet_db,
            voting,
            edevlet,
            services,
            admin_api,
            voting_server,
            identified,
            anonymous,
            ..
        } = self;
        for r in [admin_api, voting_server, identified, anonymous] {
            r.task.abort();
        }
        for s in services {
            s.abort();
        }
        drop((voting, edevlet));
        voting_db.cleanup().await.unwrap();
        edevlet_db.cleanup().await.unwrap();
    }
}

/// What the panel's wizard sends for [`manifest`].
pub fn draft_request() -> DraftRequest {
    let m = manifest();
    DraftRequest {
        v: API_VERSION,
        name: m.name,
        candidates: m
            .candidates
            .iter()
            .map(|c| DraftCandidate {
                name: c.name.clone(),
                description: c.description.clone(),
                image: c.image.map(|_| ImageBytes(PICTURE.to_vec())),
            })
            .collect(),
        blank_vote: m.blank_vote,
        voter_criteria: m.voter_criteria,
        schedule: m.schedule,
        tree_depth: m.tree_depth,
        proof_profile: DraftProfile::BabyBear4,
    }
}

/// Serves `router` on a free loopback port, as the services' programs do.
pub async fn serve(services: &mut Vec<JoinHandle<()>>, router: axum::Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let options = ServeOptions {
        tls: None,
        keep_alive: false,
    };
    services.push(tokio::spawn(async move {
        zkv_net::serve(listener, router, options, std::future::pending())
            .await
            .unwrap();
    }));
    address
}

pub fn admin_api_config(
    folder: &Folder,
    trust: &Trust,
    clock: Arc<dyn Fn() -> u64 + Send + Sync>,
) -> admin_api::StateConfig {
    // No node runs here: nothing in this test asks for a balance.
    let nowhere = "http://127.0.0.1:9";
    let target = Target {
        profile: EthProfile::Anvil,
        rpc_url: NodeUrl::new(nowhere),
        chain_id: 31_337,
        fork: Fork::Osaka,
        signer: None,
    };
    admin_api::StateConfig {
        admin_key: trust.admin.clone(),
        origins: AllowedOrigins::parse(PANEL).unwrap(),
        session: admin_api::auth::SessionLimits {
            ttl: 28_800,
            idle: 1_800,
        },
        template: admin_api::drafts::Template {
            eth_profile: EthProfile::Anvil,
            chain_id: 31_337,
            deployments: folder.path().join("deployments"),
            overrides: AddressOverrides::default(),
            arweave_profile: ArweaveProfile::Arlocal,
            group_size: 4,
            e_devlet: trust.e_devlet.clone(),
            server: trust.server.clone(),
        },
        sepolia_step_wei: 0,
        prices: admin_api::prices::Prices::off(),
        wallets: admin_api::wallets::Wallets::new(
            admin_api::wallets::Nodes {
                ethereum: target,
                solana: None,
                arweave: None,
            },
            admin_api::wallets::Warnings {
                sepolia_wei: 0,
                lamports: 0,
                winc: 0,
            },
        )
        .unwrap(),
        ohttp_keys: admin_api::keys::OhttpKeys::Gateway(
            Client::new(
                Endpoint::parse(nowhere).unwrap(),
                None,
                Duration::from_secs(1),
                1 << 20,
            )
            .unwrap(),
        ),
        results_dir: folder.path().join("results"),
        clock,
    }
}

/// What the aggregator and the Arweave writer report at their start, and the contracts' file.
pub async fn prepare_network(db: &TestDb, folder: &Folder) {
    let publisher = zkv_core::manifest::SolanaAddress([7; 32]).to_string();
    for (role, chain, profile, address) in [
        (
            zkv_db::wallets::CHAIN_WRITER,
            "ethereum",
            "anvil",
            INSTITUTION,
        ),
        (
            zkv_db::wallets::ARWEAVE_WRITER,
            "solana",
            "arlocal",
            publisher.as_str(),
        ),
    ] {
        zkv_db::wallets::report(&db.pool, role, chain, profile, address)
            .await
            .unwrap();
    }
    let contracts = serde_json::json!({
        "chain_id": 31_337,
        "block": 1,
        "nullifier-registry": format!("0x{}", "11".repeat(20)),
        "proof-registry": format!("0x{}", "22".repeat(20)),
        "sstore2-store": format!("0x{}", "33".repeat(20)),
    });
    std::fs::write(
        folder.path().join("deployments/31337.json"),
        contracts.to_string(),
    )
    .unwrap();
}

pub fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

/// `secret` as it could stand in a message: raw, hex, base64 at each of its three alignments (also inside a
/// longer value), and as a JSON list of numbers.
pub fn spellings(secret: &[u8]) -> Vec<Vec<u8>> {
    let mut out = vec![
        secret.to_vec(),
        hex::encode(secret).into_bytes(),
        hex::encode_upper(secret).into_bytes(),
        secret
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(",")
            .into_bytes(),
    ];
    for shift in 0..3 {
        let mut padded = vec![0u8; shift];
        padded.extend_from_slice(secret);
        // Only the characters that depend on nothing beside the secret, and all of them: with fewer, a short
        // name becomes a few letters that a random signature contains by chance.
        let (first, end) = ((shift * 8).div_ceil(6), padded.len() * 8 / 6);
        for engine in [&STANDARD, &URL_SAFE] {
            out.push(engine.encode(&padded).as_bytes()[first..end].to_vec());
        }
    }
    out
}

/// Asserts that neither the key, the password nor anything of the key file is in `bytes`.
#[track_caller]
pub fn assert_no_secret(w: &World, what: &str, bytes: &[u8]) {
    let file = std::fs::read_to_string(&w.key_file).unwrap();
    let file: serde_json::Value = serde_json::from_str(&file).unwrap();
    let sealed = hex::decode(file["sealed_seed"].as_str().unwrap()).unwrap();
    let salt = hex::decode(file["kdf"]["salt"].as_str().unwrap()).unwrap();
    for (secret_name, secret) in [
        ("the seed", &ADMIN_SEED[..]),
        ("the password", PASSWORD.as_bytes()),
        ("the sealed seed", &sealed),
        ("the salt", &salt),
        ("the file's format", keyfile::FORMAT.as_bytes()),
        ("the file's name", b"admin-key"),
    ] {
        for spelling in spellings(secret) {
            assert!(!contains(bytes, &spelling), "{secret_name} in {what}");
        }
    }
}
