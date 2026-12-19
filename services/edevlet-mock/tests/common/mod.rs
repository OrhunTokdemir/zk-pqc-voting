// SPDX-License-Identifier: MIT OR Apache-2.0

//! Test harness for the e-Devlet mock. Every test needs the PostgreSQL of `make db-up` and is
//! `#[ignore]`d so a plain `cargo test` works without it; `make test-db` runs them. Each test gets its
//! own migrated schema, fixed public test keys and a clock it controls. Requests go straight into the
//! routers (no sockets); the peer address is set per request, as `zkv_net::serve` would.

#![allow(dead_code)] // each test file uses a different subset

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request, StatusCode};
use tower::ServiceExt as _;
use zk_pqc_voting_edevlet_mock::accounts::{Argon2Cost, TestAccount, create_test_account};
use zk_pqc_voting_edevlet_mock::guard::AllowedOrigins;
use zk_pqc_voting_edevlet_mock::{AppState, StateConfig, anonymous_router, identified_router};
use zkv_core::election::ElectionId;
use zkv_core::manifest::{
    ArweaveSettings, Candidate, EthereumSettings, FORMAT_VERSION, Manifest, ManifestKeys,
    NamedAddress, Schedule, SignedManifest, SolanaAddress, VoterCriteria,
};
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_db::Database;
use zkv_db::testing::TestDb;
use zkv_net::http::limiter::RateLimit;
use zkv_net::http::peers::{PeerAllowList, VoterAccess};
use zkv_pq_crypto::mldsa::{PublicKey, Seed, SigningKey};

pub const NEEDS_DB: &str = "PostgreSQL is not reachable: run `make db-up` (or use `make test-db`)";

/// The voter app's origin in the tests (on the allow list).
pub const ORIGIN: &str = "http://127.0.0.1:3000";
pub const PASSWORD: &str = "correct horse battery staple";

/// Schedule of the test election (Unix seconds).
pub const CUTOFF: u64 = 1_800_000_000; // 2027-01-15
pub const PREP_END: u64 = CUTOFF + 86_400;
pub const DEPTH: u8 = 3;

/// Public test keys from fixed seeds: 1 = e-Devlet, 2 = admin.
pub fn key(b: u8) -> SigningKey {
    SigningKey::from_seed(&Seed::from_bytes([b; 32])).unwrap()
}

pub struct Harness {
    pub db: TestDb,
    pub state: Arc<AppState>,
    pub identified: Router,
    pub anonymous: Router,
    pub clock: Arc<AtomicU64>,
    pub admin: SigningKey,
    pub edevlet_public: PublicKey,
}

impl Harness {
    /// A development-like harness: direct permit requests allowed, with a limit high enough not to
    /// matter.
    pub async fn new() -> Self {
        let high = RateLimit::new(10_000, 10_000).unwrap();
        Self::with_access(VoterAccess::new(PeerAllowList::default(), true, high, high)).await
    }

    pub async fn with_access(access: VoterAccess) -> Self {
        let db = TestDb::new(Database::Edevlet).await.expect(NEEDS_DB);
        let clock = Arc::new(AtomicU64::new(CUTOFF - 3_600));
        let clock_reader = clock.clone();
        let edevlet = key(1);
        let edevlet_public = edevlet.public_key().clone();
        let admin = key(2);
        let state = AppState::new(
            db.pool.clone(),
            StateConfig {
                signer: edevlet,
                admin_key: admin.public_key().clone(),
                argon2_cost: Argon2Cost::OWASP_MINIMUM,
                origins: AllowedOrigins::parse(ORIGIN).unwrap(),
                access,
                clock: Arc::new(move || clock_reader.load(Ordering::SeqCst)),
                // The tests check the registration limit itself: nobody is exempt.
                rate_exempt: PeerAllowList::default(),
            },
        )
        .await
        .unwrap();
        Self {
            identified: identified_router(state.clone()),
            anonymous: anonymous_router(state.clone()),
            db,
            state,
            clock,
            admin,
            edevlet_public,
        }
    }

    pub fn set_time(&self, t: u64) {
        self.clock.store(t, Ordering::SeqCst);
    }

    pub async fn add_account(&self, identity: &str, birth_date: &str, province: u8) {
        create_test_account(
            &self.db.pool,
            &TestAccount {
                identity: identity.into(),
                password: PASSWORD.into(),
                birth_date: birth_date.into(),
                province,
            },
            Argon2Cost::OWASP_MINIMUM,
        )
        .await
        .unwrap();
    }

    pub async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&self.db.pool)
            .await
            .unwrap()
    }

    pub async fn cleanup(self) {
        self.db.cleanup().await.unwrap();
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
}

/// The BabyBear⁸ K registered with `key`: the tests' secrets are `[b; 32]`, so the wide K is the one of the
/// secret whose narrow K this is (a registration carries both keys of one secret).
pub fn wide_of(key: &zkv_core::RegistrationKey) -> zkv_core::derive::wide::RegistrationKey {
    (0..=u8::MAX)
        .map(|b| zkv_core::derive::Secret::from_bytes([b; 32]))
        .find(|s| &s.registration_key() == key)
        .map(|s| s.registration_key_wide())
        .expect("a test key of a [b; 32] secret")
}

pub fn peer(last: u8) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, last], 40_000))
}

/// Sends `request` (with the peer address attached) to `router`.
pub async fn send(router: &Router, mut request: Request<Body>, from: SocketAddr) -> Answer {
    request.extensions_mut().insert(ConnectInfo(from));
    let response = router.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status,
        headers: parts.headers,
        body: axum::body::to_bytes(body, 4 << 20).await.unwrap(),
    }
}

/// A JSON POST as the voter app would send it.
pub fn post(path: &str, body: impl Into<Body>) -> Request<Body> {
    Request::post(path)
        .header("origin", ORIGIN)
        .header("content-type", "application/json")
        .body(body.into())
        .unwrap()
}

pub fn get(path: &str) -> Request<Body> {
    Request::get(path).body(Body::empty()).unwrap()
}

/// The test election: province 6, at least 18 years old.
pub fn manifest(election_id: ElectionId, admin: &SigningKey, edevlet: &PublicKey) -> Manifest {
    Manifest {
        format_version: FORMAT_VERSION,
        election_id,
        name: "e-Devlet testi".into(),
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
            registration_cutoff: CUTOFF,
            preparation_start: CUTOFF,
            preparation_end: PREP_END,
            voting_start: PREP_END,
            voting_end: PREP_END + 86_400,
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
            e_devlet: edevlet.clone(),
            admin: admin.public_key().clone(),
            server: key(3).public_key().clone(),
        },
    }
}

pub fn signed_manifest(m: Manifest, admin: &SigningKey) -> SignedManifest {
    m.sign(admin).unwrap()
}
