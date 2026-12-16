// SPDX-License-Identifier: MIT OR Apache-2.0

//! The administration's tool against the real services, through recorders that keep every byte it sends.
//!
//! One election goes from the panel's draft to the signed result: login link, manifest, early end of the
//! preparation, voting root, result. The admin API, the voting server and both listeners of the e-Devlet
//! mock run in this process with their own database schemas and one shared clock; the tool reaches each
//! through a TCP recorder. Nobody votes, so the result folder is small and no proof is computed.
//!
//! Needs the PostgreSQL of `make db-up`; `make test-db` runs it.

mod common;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use common::*;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::task::JoinHandle;
use zk_pqc_voting_admin_api as admin_api;
use zk_pqc_voting_admin_cli::clients::Clients;
use zk_pqc_voting_admin_cli::commands::{App, KeySource};
use zk_pqc_voting_admin_cli::flow::{DEFAULT_LEAD, Flow};
use zk_pqc_voting_admin_cli::keyfile;
use zk_pqc_voting_admin_cli::sign::Trust;
use zk_pqc_voting_admin_cli::text::Lang;
use zk_pqc_voting_edevlet_mock as edevlet;
use zk_pqc_voting_voting_server as voting;
use zkv_api::API_VERSION;
use zkv_api::ImageBytes;
use zkv_api::admin::{DraftCandidate, DraftCreated, DraftRequest, SessionRequest};
use zkv_api::publication::BallotList;
use zkv_chain::profile::{AddressOverrides, Fork, Target};
use zkv_chain::secret::Secret as NodeUrl;
use zkv_circuits::publish::save_empty;
use zkv_core::ElectionId;
use zkv_core::codec::to_canonical_bytes;
use zkv_core::manifest::VoterCriteria;
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::statement::{Permit, Signed};
use zkv_db::Database;
use zkv_db::testing::TestDb;
use zkv_net::ServeOptions;
use zkv_net::client::{Client, Endpoint};
use zkv_net::http::guard::AllowedOrigins;
use zkv_net::http::limiter::RateLimit;
use zkv_net::http::peers::{PeerAllowList, VoterAccess};

const NEEDS_DB: &str = "PostgreSQL is not reachable: run `make db-up` (or use `make test-db`)";
const PANEL: &str = "http://127.0.0.1:3001";
const VOTER_APP: &str = "http://127.0.0.1:3000";

/// Forwards TCP connections to one service and keeps what the client sent.
struct Recorder {
    address: SocketAddr,
    sent: Arc<Mutex<Vec<u8>>>,
    /// While set, a `POST` gets no answer and does not reach the service.
    drops_posts: Arc<AtomicBool>,
    task: JoinHandle<()>,
}

impl Recorder {
    async fn before(service: SocketAddr) -> Self {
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

    fn client(&self) -> Client {
        client(self.address)
    }

    fn drop_posts(&self, drop: bool) {
        self.drops_posts.store(drop, Ordering::SeqCst);
    }
}

/// Connects from a loopback address of its own (127.0.1.0–255): an election's commands in a few seconds are
/// more than the admin API takes from one address, and that limit is not what is tested here.
async fn connect(service: SocketAddr) -> std::io::Result<TcpStream> {
    static NEXT: AtomicU8 = AtomicU8::new(0);
    let from = [127, 0, 1, NEXT.fetch_add(1, Ordering::SeqCst)];
    let socket = TcpSocket::new_v4()?;
    socket.bind((from, 0).into())?;
    socket.connect(service).await
}

fn client(address: SocketAddr) -> Client {
    Client::new(
        Endpoint::parse(&format!("http://{address}")).unwrap(),
        None,
        Duration::from_secs(30),
        64 << 20,
    )
    .unwrap()
}

struct World {
    voting_db: TestDb,
    edevlet_db: TestDb,
    voting: Arc<voting::AppState>,
    edevlet: Arc<edevlet::AppState>,
    admin_api: Recorder,
    voting_server: Recorder,
    identified: Recorder,
    anonymous: Recorder,
    services: Vec<JoinHandle<()>>,
    clock: Arc<AtomicU64>,
    folder: Folder,
    key_file: PathBuf,
}

impl World {
    async fn new() -> Self {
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
        }
    }

    /// The tool, as its program sets it up, talking to `terminal`.
    fn app<'a>(&self, terminal: &'a mut Scripted) -> App<'a> {
        let clock = self.clock.clone();
        App {
            lang: Lang::Tr,
            flow: Flow {
                trust: trust(),
                clients: Clients {
                    admin_api: self.admin_api.client().with_origin(PANEL).unwrap(),
                    voting: self.voting_server.client(),
                    e_devlet: self.identified.client().with_origin(VOTER_APP).unwrap(),
                    e_devlet_anonymous: self.anonymous.client(),
                },
                clock: Arc::new(move || clock.load(Ordering::SeqCst)),
            },
            key: KeySource::File(self.key_file.clone()),
            panel: PANEL.into(),
            terminal,
        }
    }

    fn set_time(&self, t: u64) {
        self.clock.store(t, Ordering::SeqCst);
    }

    async fn tick(&self) {
        edevlet::elections::build_due_trees(&self.edevlet, self.clock.load(Ordering::SeqCst))
            .await
            .unwrap();
        voting::scheduler::tick(&self.voting).await.unwrap();
    }

    async fn phase(&self) -> String {
        sqlx::query_scalar("SELECT phase FROM elections")
            .fetch_one(&self.voting_db.pool)
            .await
            .unwrap()
    }

    async fn actions(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT action FROM audit_log WHERE actor IS NOT NULL ORDER BY id")
            .fetch_all(&self.voting_db.pool)
            .await
            .unwrap()
    }

    /// Three registered voters, all of age.
    async fn register_voters(&self) {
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
            sqlx::query("INSERT INTO registrations (identity, registration_key) VALUES ($1, $2)")
                .bind(identity)
                .bind(voter(b).registration_key().0.to_bytes().as_slice())
                .execute(&self.edevlet_db.pool)
                .await
                .unwrap();
        }
    }

    /// Voter `b` prepared: the commitment with e-Devlet's permit, as the voting server stores it once the
    /// proof was checked.
    async fn prepare_voter(&self, id: &ElectionId, b: u8) {
        let commitment = voter(b).commitment(id);
        let permit = Permit {
            election_id: *id,
            commitment,
        };
        sqlx::query(
            "INSERT INTO commitments (election_id, commitment, permit, state) \
             VALUES ($1, $2, $3, 'accepted')",
        )
        .bind(id.to_bytes().as_slice())
        .bind(commitment.digest().to_bytes().as_slice())
        .bind(to_canonical_bytes(&Signed::sign(permit, &key(1)).unwrap()).unwrap())
        .execute(&self.voting_db.pool)
        .await
        .unwrap();
    }

    /// What the panel does: opens the login link and stores a draft.
    async fn panel_drafts(&self, link: &str) -> ElectionId {
        let token = link.split_once("/#login=").unwrap().1;
        // Straight to the service: the recorders hear the tool only.
        let panel = self.admin_api.client().with_origin(PANEL).unwrap();
        let body = |v: &serde_json::Value| serde_json::to_vec(v).unwrap().into();
        let session = serde_json::to_value(SessionRequest {
            v: API_VERSION,
            token: token.into(),
        })
        .unwrap();
        let reply = panel
            .post("/v1/admin/session", "application/json", body(&session))
            .await
            .unwrap();
        assert!(reply.status.is_success(), "{:?}", reply.body);
        let panel = panel.with_cookie(&reply.set_cookie.unwrap()).unwrap();
        let m = manifest();
        let draft = serde_json::to_value(DraftRequest {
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
            blank_vote: true,
            voter_criteria: VoterCriteria {
                min_age: 18,
                max_age: None,
                provinces: vec![],
            },
            schedule: schedule(),
            tree_depth: m.tree_depth,
        })
        .unwrap();
        let reply = panel
            .post("/v1/admin/drafts", "application/json", body(&draft))
            .await
            .unwrap();
        assert!(reply.status.is_success(), "{:?}", reply.body);
        serde_json::from_slice::<DraftCreated>(&reply.body)
            .unwrap()
            .election_id
    }

    /// The aggregator's work for an election nobody voted in: the folder and the unsigned result.
    async fn aggregate(&self, id: &ElectionId) {
        let (manifest, root): (Vec<u8>, Vec<u8>) =
            sqlx::query_as("SELECT manifest, voting_root FROM elections")
                .fetch_one(&self.voting_db.pool)
                .await
                .unwrap();
        let empty = BallotList::new(*id, vec![]).unwrap().to_bytes();
        save_empty(&self.result_folder(id), &manifest, &root, &empty).unwrap();
        sqlx::query(
            "INSERT INTO results (election_id, tally, eligible, commitments, valid_ballots, \
                                  receipt_commitment) VALUES ($1, '{0,0,0}', 3, 2, 0, $2)",
        )
        .bind(id.to_bytes().as_slice())
        .bind([0u8; 32].as_slice())
        .execute(&self.voting_db.pool)
        .await
        .unwrap();
    }

    fn result_folder(&self, id: &ElectionId) -> PathBuf {
        self.folder.path().join("results").join(id.to_hex())
    }

    async fn result_is_signed(&self) -> bool {
        sqlx::query_scalar("SELECT signed_result IS NOT NULL FROM results")
            .fetch_one(&self.voting_db.pool)
            .await
            .unwrap()
    }

    /// Everything the tool sent so far.
    fn sent(&self) -> Vec<u8> {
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

    async fn cleanup(self) {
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

/// Serves `router` on a free loopback port, as the services' programs do.
async fn serve(services: &mut Vec<JoinHandle<()>>, router: axum::Router) -> SocketAddr {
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

fn admin_api_config(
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
async fn prepare_network(db: &TestDb, folder: &Folder) {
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

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

/// `secret` as it could stand in a message: raw, hex, base64 at each of its three alignments (also inside a
/// longer value), and as a JSON list of numbers.
fn spellings(secret: &[u8]) -> Vec<Vec<u8>> {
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
        for engine in [&STANDARD, &URL_SAFE] {
            // The first and last groups of four depend on what stands beside the secret.
            let text = engine.encode(&padded).into_bytes();
            out.push(text[4..text.len() - 4].to_vec());
        }
    }
    out
}

/// The whole election: each signature once refused at the confirmation, then given. Nothing moves without
/// it, and nothing that was sent holds the key, the password or the key file.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: make test-db"]
async fn an_election_signed_by_the_tool_alone_and_no_secret_sent() {
    let w = World::new().await;
    let mut shown = String::new();
    /// Runs one command with a new terminal; evaluates to its outcome and the terminal.
    macro_rules! run {
        ($terminal:expr, $command:ident $(, $arg:expr)*) => {{
            let mut t = $terminal;
            let outcome = w.app(&mut t).$command($($arg),*).await;
            shown.push_str(&t.text());
            shown.push('\n');
            (outcome, t)
        }};
    }

    // The panel is opened with the tool's link and stores a draft.
    let (ok, t) = run!(Scripted::new(), login);
    ok.unwrap();
    let id = w.panel_drafts(t.lines.last().unwrap()).await;
    let (ok, t) = run!(Scripted::new(), pending);
    ok.unwrap();
    t.shows(&format!("admin-cli sign election {}", id.to_hex()));

    // Manifest: shown, refused, then signed for both services.
    let count = async |db: &TestDb| -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM elections")
            .fetch_one(&db.pool)
            .await
            .unwrap()
    };
    let (refused, t) = run!(Scripted::refusing(), sign_election, &id);
    assert!(refused.unwrap_err().contains("onaylanmadı"));
    assert_eq!(t.asked, ["ONAYLA"]);
    for part in ["Aday A", "Birinci aday", "Boş oy: var", "1. adayın resmi"] {
        t.shows(part);
    }
    assert_eq!(
        (count(&w.voting_db).await, count(&w.edevlet_db).await),
        (0, 0)
    );
    // The voting server does not answer: e-Devlet has it, and the same command finishes the work.
    w.voting_server.drop_posts(true);
    let (failed, t) = run!(Scripted::new(), sign_election, &id);
    assert!(failed.is_err());
    t.shows("Aynı komutu yeniden çalıştırın");
    assert_eq!(
        (count(&w.voting_db).await, count(&w.edevlet_db).await),
        (0, 1)
    );
    w.voting_server.drop_posts(false);
    run!(Scripted::new(), sign_election, &id).0.unwrap();
    assert_eq!(
        (count(&w.voting_db).await, count(&w.edevlet_db).await),
        (1, 1)
    );

    // Cutoff and preparation; two of three voters prepare, the administration ends it early.
    w.register_voters().await;
    let s = schedule();
    let (early, _) = run!(Scripted::new(), sign_preparation_end, &id, None);
    assert!(early.unwrap_err().contains("sürmüyor"));
    w.set_time(s.preparation_start);
    w.tick().await;
    assert_eq!(w.phase().await, "preparation");
    for b in [1, 2] {
        w.prepare_voter(&id, b).await;
    }
    let (refused, t) = run!(Scripted::refusing(), sign_preparation_end, &id, None);
    assert!(refused.is_err());
    t.shows("Uygun seçmen: 3; hazırlanan: 2");
    t.shows("(şu an 1) bu oylamada oy VEREMEZ");
    let late = Some(s.preparation_end);
    let (refused, t) = run!(Scripted::new(), sign_preparation_end, &id, late);
    assert!(refused.is_err() && t.asked.is_empty());
    // Half done: the printed command repeats exactly the same order.
    let ends_at = s.preparation_start + DEFAULT_LEAD;
    w.voting_server.drop_posts(true);
    let (failed, t) = run!(Scripted::new(), sign_preparation_end, &id, None);
    assert!(failed.is_err());
    t.shows(&format!("--at {ends_at}"));
    w.voting_server.drop_posts(false);
    let (again, _) = run!(Scripted::new(), sign_preparation_end, &id, Some(ends_at));
    again.unwrap();
    let (other, _) = run!(
        Scripted::new(),
        sign_preparation_end,
        &id,
        Some(ends_at + 60)
    );
    assert!(other.unwrap_err().contains("daha önce"));

    // Voting root: not before the list is frozen, not without the confirmation.
    assert!(run!(Scripted::new(), sign_voting_root, &id).0.is_err());
    w.set_time(ends_at);
    w.tick().await;
    let (refused, t) = run!(Scripted::refusing(), sign_voting_root, &id);
    assert!(refused.is_err());
    t.shows("Hazırlanan seçmen: 2 / 3 uygun seçmen");
    w.set_time(s.voting_start);
    w.tick().await;
    assert_eq!(
        w.phase().await,
        "preparation",
        "no voting without the signature"
    );
    let (ok, t) = run!(Scripted::new(), pending);
    ok.unwrap();
    t.shows(&format!("admin-cli sign voting-root {}", id.to_hex()));
    run!(Scripted::new(), sign_voting_root, &id).0.unwrap();
    w.tick().await;
    assert_eq!(w.phase().await, "voting");

    // Nobody votes. The result is signed only if the folder shows exactly what is claimed.
    assert!(run!(Scripted::new(), sign_result, &id).0.is_err());
    w.set_time(s.voting_end);
    w.tick().await;
    w.aggregate(&id).await;
    let refuse = async |w: &World, why: &str| {
        let mut t = Scripted::new();
        let e = w.app(&mut t).sign_result(&id).await.unwrap_err();
        assert!(e.contains(why), "{e}");
        // Not even asked: the checks come first.
        assert!(t.asked.is_empty());
        assert!(!w.result_is_signed().await);
    };
    let claim = async |sql: &'static str| {
        sqlx::query(sql).execute(&w.voting_db.pool).await.unwrap();
    };
    claim("UPDATE results SET tally = '{1,0,0}', valid_ballots = 1").await;
    refuse(&w, "not the result folder's").await;
    claim("UPDATE results SET tally = '{0,0,0}', valid_ballots = 0, commitments = 3").await;
    refuse(&w, "are not those of the signed trees").await;
    claim("UPDATE results SET commitments = 2").await;
    let list = w.result_folder(&id).join("ballot-list.bin");
    assert!(list.exists(), "{}", list.display());
    let good = std::fs::read(&list).unwrap();
    std::fs::write(&list, [&good[..], &[0]].concat()).unwrap();
    refuse(&w, "result folder").await;
    std::fs::remove_file(&list).unwrap();
    refuse(&w, "result folder").await;
    std::fs::write(&list, &good).unwrap();
    let (refused, t) = run!(Scripted::refusing(), sign_result, &id);
    assert!(refused.is_err() && !w.result_is_signed().await);
    t.shows("Bu oylamada geçerli oy kullanılmadı");
    let (ok, _) = run!(Scripted::new(), sign_result, &id);
    ok.unwrap();
    assert!(w.result_is_signed().await);
    let (ok, t) = run!(Scripted::new(), pending);
    ok.unwrap();
    t.shows("İmza bekleyen bir şey yok.");

    let signed: Vec<String> = w
        .actions()
        .await
        .into_iter()
        .filter(|a| a.starts_with("sign_") || a.starts_with("publish") || a.contains("end_"))
        .collect();
    assert_eq!(
        signed,
        [
            "publish_election",
            "end_preparation",
            "sign_voting_root",
            "sign_result"
        ]
    );

    // A wrong password and another key stop before anything is sent.
    let before = w.sent().len();
    let mut wrong = Scripted::new();
    wrong.password = "not the password";
    assert!(run!(wrong, login).0.is_err());
    let stranger = w.folder.path().join("stranger.json");
    keyfile::create_from(&stranger, PASSWORD, &[0x77; 32]).unwrap();
    let mut t = Scripted::new();
    let mut app = w.app(&mut t);
    app.key = KeySource::File(stranger);
    assert!(app.login().await.unwrap_err().contains("değil"));
    assert_eq!(w.sent().len(), before);

    // Everything sent, and everything shown, without the secrets.
    let sent = w.sent();
    let file = std::fs::read_to_string(&w.key_file).unwrap();
    let file: serde_json::Value = serde_json::from_str(&file).unwrap();
    let sealed = hex::decode(file["sealed_seed"].as_str().unwrap()).unwrap();
    let salt = hex::decode(file["kdf"]["salt"].as_str().unwrap()).unwrap();
    for (what, secret) in [
        ("the seed", &ADMIN_SEED[..]),
        ("the password", PASSWORD.as_bytes()),
        ("the sealed seed", &sealed),
        ("the salt", &salt),
        ("the file's format", keyfile::FORMAT.as_bytes()),
        ("the file's name", b"admin-key"),
    ] {
        for spelling in spellings(secret) {
            assert!(!contains(&sent, &spelling), "{what} was sent");
            assert!(!contains(shown.as_bytes(), &spelling), "{what} was shown");
        }
    }
    // The recorders and the search do find what was sent: the public key, the paths, a signed picture.
    let public = trust().admin;
    for known in [
        public.to_base64().as_bytes(),
        b"POST /v1/admin/login",
        b"/preparation-end",
        b"/voting-root",
        b"/result-files/",
        STANDARD.encode(PICTURE).as_bytes(),
    ] {
        assert!(contains(&sent, known), "{}", String::from_utf8_lossy(known));
    }
    let key = public.as_bytes();
    assert!(
        spellings(&key[100..140]).iter().any(|s| contains(&sent, s)),
        "a part of a sent value is found"
    );
    w.cleanup().await;
}
