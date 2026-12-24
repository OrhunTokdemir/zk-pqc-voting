// SPDX-License-Identifier: MIT OR Apache-2.0

//! `admin-cli panel` against the real services (common/world.rs), seen from a browser that keeps every byte it
//! is sent.
//!
//! - A whole election signed with buttons; neither the browser nor a service ever gets the key, the password,
//!   the key file or (the browser) the admin API's cookie.
//! - What was shown is what is signed, once, in the session that saw it, with an unlocked key only.
//! - Other sites, other names for this computer, and requests that are not on the list get nothing.
//!
//! Needs the PostgreSQL of `make db-up`; `make test-db` runs it.

mod common;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::world::*;
use common::*;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use zk_pqc_voting_admin_cli::panel::files::Files;
use zk_pqc_voting_admin_cli::panel::{
    Address, CONFIRM_SECS, KEY_IDLE_SECS, LINK_SECS, Panel, router,
};
use zk_pqc_voting_admin_cli::text::Lang;
use zkv_api::admin::BACKGROUND_HEADER;
use zkv_core::ElectionId;
use zkv_core::codec::to_canonical_bytes;
use zkv_net::ServeOptions;

/// The idle limit of the admin API in these tests (world.rs).
const SESSION_IDLE: u64 = 1_800;

/// An answer as it arrived.
struct Answer {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|_| panic!("not JSON: {}", String::from_utf8_lossy(&self.body)))
    }

    #[track_caller]
    fn ok(self) -> Value {
        assert_eq!(self.status, 200, "{}", String::from_utf8_lossy(&self.body));
        self.json()
    }
}

/// One browser: its cookie, and everything it ever received.
struct Browser {
    panel: SocketAddr,
    cookie: Option<String>,
    received: Arc<Mutex<Vec<u8>>>,
}

impl Browser {
    /// Sends exactly `head` lines and `body`.
    async fn raw(&self, request: &str, headers: &[(&str, String)], body: &[u8]) -> Answer {
        let mut tcp = TcpStream::connect(self.panel).await.unwrap();
        let mut text = format!("{request} HTTP/1.1\r\nConnection: close\r\n");
        for (name, value) in headers {
            text.push_str(&format!("{name}: {value}\r\n"));
        }
        text.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
        tcp.write_all(text.as_bytes()).await.unwrap();
        // A refused request may be answered before its body is read.
        let _ = tcp.write_all(body).await;
        let mut all = Vec::new();
        let _ = tcp.read_to_end(&mut all).await;
        self.received.lock().unwrap().extend_from_slice(&all);
        let cut = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8(all[..cut].to_vec()).unwrap();
        Answer {
            status: head.split(' ').nth(1).unwrap().parse().unwrap(),
            head,
            body: all[cut + 4..].to_vec(),
        }
    }

    /// The headers a browser sends from the panel's own page.
    fn headers(&self) -> Vec<(&'static str, String)> {
        let mut h = vec![
            ("Host", self.panel.to_string()),
            ("Sec-Fetch-Site", "same-origin".into()),
        ];
        if let Some(c) = &self.cookie {
            h.push(("Cookie", c.clone()));
        }
        h
    }

    async fn get(&self, path: &str) -> Answer {
        self.raw(&format!("GET {path}"), &self.headers(), b"").await
    }

    async fn background(&self, path: &str) -> Answer {
        let mut h = self.headers();
        h.push((BACKGROUND_HEADER, "1".into()));
        self.raw(&format!("GET {path}"), &h, b"").await
    }

    async fn post(&self, path: &str, body: Value) -> Answer {
        let mut h = self.headers();
        h.push(("Origin", format!("http://{}", self.panel)));
        h.push(("Content-Type", "application/json".into()));
        let body = serde_json::to_vec(&body).unwrap();
        self.raw(&format!("POST {path}"), &h, &body).await
    }

    /// Opens a link of the terminal; keeps the cookie.
    async fn open(&mut self, link: &str) -> Answer {
        let token = link.split_once("/#login=").unwrap().1;
        let a = self
            .post("/v1/local/session", json!({"v": 1, "token": token}))
            .await;
        if let Some(set) = a.head.lines().find_map(|l| l.strip_prefix("set-cookie: ")) {
            for part in ["HttpOnly", "SameSite=Strict", "Path=/v1"] {
                assert!(set.contains(part), "{set}");
            }
            self.cookie = Some(set.split(';').next().unwrap().to_owned());
        }
        a
    }

    /// Starts the checks and waits for their end.
    async fn review(&self, kind: &str, id: &ElectionId, more: Value) -> Value {
        let mut body = json!({"v": 1, "lang": "tr"});
        body.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let path = format!("/v1/local/sign/{kind}/{}/prepare", id.to_hex());
        let started = self.post(&path, body).await.ok();
        let number = started["number"].as_str().unwrap().to_owned();
        for _ in 0..600 {
            let now = self.get(&format!("/v1/local/sign/{number}")).await.ok();
            if now["state"] != "working" {
                return now;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the checks did not end");
    }

    /// Like [`Browser::review`], for content that passes.
    #[track_caller]
    fn ready(review: &Value) -> String {
        assert_eq!(review["state"], "ready", "{review}");
        review["confirmation"].as_str().unwrap().to_owned()
    }

    async fn confirm(&self, confirmation: &str) -> Value {
        self.post(
            "/v1/local/sign/confirm",
            json!({"v": 1, "confirmation": confirmation}),
        )
        .await
        .ok()
    }
}

/// The lines of a review as one text.
fn shown(review: &Value) -> String {
    review["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| format!("{}: {}\n", l["label"].as_str().unwrap_or(""), l["text"]))
        .collect()
}

/// The panel of a [`World`], as the program runs it, with a terminal that is only read.
struct Running {
    panel: Arc<Panel>,
    address: SocketAddr,
    terminal: Arc<Mutex<Vec<String>>>,
    received: Arc<Mutex<Vec<u8>>>,
    task: JoinHandle<()>,
}

impl Running {
    async fn start(w: &World) -> Self {
        // A small build: the real one is tested in the browser (apps/admin-web).
        let build = w.folder.path().join("panel");
        std::fs::create_dir_all(build.join("_next")).unwrap();
        for (name, text) in [
            ("index.html", "<h1>panel</h1>"),
            ("404.html", "<h1>404</h1>"),
            ("_next/a.js", "1"),
            (
                "headers.json",
                r#"{"Content-Security-Policy":"default-src 'none'; script-src 'self'"}"#,
            ),
        ] {
            std::fs::write(build.join(name), text).unwrap();
        }
        std::fs::write(w.folder.path().join("outside.txt"), "outside").unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let terminal: Arc<Mutex<Vec<String>>> = Arc::default();
        let lines = terminal.clone();
        let panel = Panel::new(
            w.flow(),
            Address::parse(&format!("http://{address}")).unwrap(),
            Files::load(&build).unwrap(),
            Lang::Tr,
            Arc::new(move |l: &str| lines.lock().unwrap().push(l.to_owned())),
        );
        let app = router(panel.clone()).unwrap();
        let task = tokio::spawn(async move {
            let options = ServeOptions {
                tls: None,
                keep_alive: true,
            };
            zkv_net::serve(listener, app, options, std::future::pending())
                .await
                .unwrap();
        });
        Self {
            panel,
            address,
            terminal,
            received: Arc::default(),
            task,
        }
    }

    /// What Enter on the terminal does: the password if needed, and a new link.
    fn enter(&self, w: &World) -> String {
        if !self.panel.is_unlocked() {
            let mut t = Scripted::new();
            let app = w.app(&mut t);
            let key = app
                .key
                .unlock(Lang::Tr, &app.flow.trust.admin, app.terminal)
                .unwrap();
            self.panel.unlock(key, false);
        }
        self.panel.new_link().unwrap()
    }

    fn browser(&self) -> Browser {
        Browser {
            panel: self.address,
            cookie: None,
            received: self.received.clone(),
        }
    }

    /// A browser with an open session.
    async fn logged_in(&self, w: &World) -> Browser {
        let mut b = self.browser();
        b.open(&self.enter(w)).await.ok();
        b
    }

    #[track_caller]
    fn terminal_shows(&self, text: &str) {
        let all = self.terminal.lock().unwrap().join("\n");
        assert!(all.contains(text), "{text:?} in:\n{all}");
    }
}

/// Elections the voting server has.
async fn published(w: &World) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM elections")
        .fetch_one(&w.voting_db.pool)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: make test-db"]
async fn an_election_signed_with_buttons_and_no_secret_in_the_browser() {
    let w = World::new().await;
    let r = Running::start(&w).await;
    let b = r.logged_in(&w).await;
    let info = b.get("/v1/local/session").await.ok();
    assert!(info["key_until"].is_u64());
    assert_eq!(info["trial"], false);

    // The wizard's draft goes through the panel.
    let draft = serde_json::to_value(draft_request()).unwrap();
    let made = b.post("/v1/admin/drafts", draft).await.ok();
    let id = ElectionId::from_hex(made["election_id"].as_str().unwrap()).unwrap();

    // Manifest: everything is shown, with the picture itself.
    let review = b.review("election", &id, json!({})).await;
    let c = Browser::ready(&review);
    for part in ["İmza aracı testi", "1. Aday A", "geri alınamaz"] {
        assert!(shown(&review).contains(part), "{part}");
    }
    assert_eq!(review["images"][0]["number"], 1);
    assert_eq!(review["images"][0]["name"], "Aday A");
    assert_eq!(
        review["command"],
        format!("admin-cli sign election {}", id.to_hex())
    );
    assert_eq!(published(&w).await, 0, "shown is not signed");
    // Only e-Devlet answers: the panel says that the same signature is needed again.
    w.voting_server.drop_posts(true);
    let half = b.confirm(&c).await;
    assert_eq!(
        (&half["state"], &half["half"]),
        (&json!("failed"), &json!(true))
    );
    w.voting_server.drop_posts(false);
    let c = Browser::ready(&b.review("election", &id, json!({})).await);
    assert_eq!(b.confirm(&c).await["state"], "signed");
    assert_eq!(published(&w).await, 1);
    r.terminal_shows("İMZALANDI (bildirge): İmza aracı testi");

    // Two of three voters prepare; the preparation is ended early at a chosen time.
    w.register_voters().await;
    let s = schedule();
    w.set_time(s.preparation_start);
    let b = r.logged_in(&w).await;
    w.tick().await;
    for v in [1, 2] {
        w.prepare_voter(&id, v).await;
    }
    let late = b
        .review(
            "preparation-end",
            &id,
            json!({"ends_at": s.preparation_end}),
        )
        .await;
    assert_eq!(late["state"], "refused");
    let ends_at = s.preparation_start + 300;
    let review = b
        .review("preparation-end", &id, json!({"ends_at": ends_at}))
        .await;
    assert!(shown(&review).contains("(şu an 1) bu oylamada oy VEREMEZ"));
    let c = Browser::ready(&review);
    assert_eq!(b.confirm(&c).await["state"], "signed");

    // Voting root.
    let early = b.review("voting-root", &id, json!({})).await;
    assert_eq!(early["state"], "refused");
    w.set_time(ends_at);
    w.tick().await;
    let review = b.review("voting-root", &id, json!({})).await;
    assert!(shown(&review).contains("2 / 3 uygun seçmen"));
    assert_eq!(b.confirm(&Browser::ready(&review)).await["state"], "signed");
    w.set_time(s.voting_start);
    w.tick().await;
    assert_eq!(w.phase().await, "voting");

    // The count is closed while people vote, also through the panel. Nobody votes; the result is verified
    // here before it is shown.
    let b = r.logged_in(&w).await;
    let tally = format!("/v1/admin/elections/{}/tally", id.to_hex());
    assert_eq!(b.get(&tally).await.status, 403);
    // The election's report (counts and costs, no votes per candidate) is open at any time.
    let report = b
        .get(&format!("/v1/admin/elections/{}/report", id.to_hex()))
        .await
        .ok();
    assert_eq!(report["election_id"], json!(id));
    assert_eq!(report["commitments"]["accepted"], json!(2));
    w.set_time(s.voting_end);
    w.tick().await;
    w.aggregate(&id).await;
    let b = r.logged_in(&w).await;
    b.get(&tally).await.ok();
    let list = w.result_folder(&id).join("ballot-list.bin");
    let good = std::fs::read(&list).unwrap();
    std::fs::write(&list, [&good[..], &[0]].concat()).unwrap();
    let bad = b.review("result", &id, json!({})).await;
    assert_eq!(bad["state"], "refused");
    std::fs::write(&list, &good).unwrap();
    let review = b.review("result", &id, json!({})).await;
    for part in [
        "Bu oylamada geçerli oy kullanılmadı",
        "Bu sonucun ispatı yoktur",
        "Bu bilgisayarda doğrulandı",
    ] {
        assert!(shown(&review).contains(part), "{part}");
    }
    assert!(!w.result_is_signed().await);
    assert_eq!(b.confirm(&Browser::ready(&review)).await["state"], "signed");
    assert!(w.result_is_signed().await);
    for path in ["keys", "audit", "audit?before=5", "jobs/failed", "drafts"] {
        b.get(&format!("/v1/admin/{path}")).await.ok();
    }
    // The filters of the audit log reach the admin API.
    let signed = b
        .get(&format!(
            "/v1/admin/audit?election_id={id}&action=sign_result"
        ))
        .await
        .ok();
    let entries = signed["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["election_id"], json!(id));

    // Neither side got a secret, and the browser did not get the admin API's cookie.
    let (sent, received) = (w.sent(), r.received.lock().unwrap().clone());
    let lines = r.terminal.lock().unwrap().join("\n");
    assert_no_secret(&w, "what was sent", &sent);
    assert_no_secret(&w, "what the browser got", &received);
    assert_no_secret(&w, "the terminal's lines", lines.as_bytes());
    let text = String::from_utf8_lossy(&sent).into_owned();
    let cookies: Vec<&str> = text
        .split("zkv_admin=")
        .skip(1)
        .map(|rest| &rest[..64])
        .collect();
    assert!(!cookies.is_empty());
    for cookie in cookies {
        assert!(!contains(&received, cookie.as_bytes()));
    }
    assert!(!contains(&received, b"zkv_admin"));
    // The search does find what is there.
    assert!(contains(&received, id.to_hex().as_bytes()));
    r.task.abort();
    w.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: make test-db"]
async fn only_what_was_shown_is_signed_and_only_once() {
    let w = World::new().await;
    let r = Running::start(&w).await;
    let b = r.logged_in(&w).await;
    let id = w.store_draft().await;

    // Nothing was prepared, or something else.
    assert_eq!(b.confirm(&"00".repeat(32)).await["state"], "gone");
    // The request has no room for content.
    let more = json!({"v": 1, "confirmation": "x", "manifest": {}});
    assert_eq!(b.post("/v1/local/sign/confirm", more).await.status, 400);
    let hex = id.to_hex();
    let prepare = format!("/v1/local/sign/election/{hex}/prepare");
    let more = json!({"v": 1, "lang": "tr", "manifest": {}});
    assert_eq!(b.post(&prepare, more).await.status, 400);
    let more = json!({"v": 1, "lang": "tr", "ends_at": 5});
    assert_eq!(b.post(&prepare, more).await.status, 400);
    let unknown = format!("/v1/local/sign/ohttp-keys/{hex}/prepare");
    let plain = json!({"v": 1, "lang": "tr"});
    assert_eq!(b.post(&unknown, plain).await.status, 404);

    // A confirmation that ran out.
    let c = Browser::ready(&b.review("election", &id, json!({})).await);
    w.set_time(START + CONFIRM_SECS);
    assert_eq!(b.confirm(&c).await["state"], "gone");
    w.set_time(START);

    // A newer review replaces the one before.
    let first = Browser::ready(&b.review("election", &id, json!({})).await);
    let second = Browser::ready(&b.review("election", &id, json!({})).await);
    assert_eq!(b.confirm(&first).await["state"], "gone");

    // Another browser session: its login ended the first one, and the content went with it.
    let other = r.logged_in(&w).await;
    assert_eq!(other.confirm(&second).await["state"], "gone");
    assert_eq!(b.get("/v1/admin/drafts").await.status, 401);
    let b = other;

    // Without the key nothing is signed. The confirmation is not used up by that.
    let c = Browser::ready(&b.review("election", &id, json!({})).await);
    let before = w.sent().len();
    w.set_time(START + KEY_IDLE_SECS);
    assert!(b.get("/v1/local/session").await.ok()["key_until"].is_null());
    let c2 = Browser::ready(&b.review("election", &id, json!({})).await);
    assert_eq!(b.confirm(&c).await["state"], "gone");
    assert_eq!(b.confirm(&c2).await["state"], "locked");
    assert!(w.sent().len() > before, "the checks ran");
    assert_eq!(published(&w).await, 0);

    // The development key has no password to ask for again: it stays, and says that this is a trial.
    let mut t = Scripted::new();
    let app = w.app(&mut t);
    let key = app
        .key
        .unlock(Lang::Tr, &app.flow.trust.admin, app.terminal)
        .unwrap();
    r.panel.unlock(key.clone(), true);
    w.set_time(START + 2 * KEY_IDLE_SECS);
    r.panel.tick().await;
    assert!(r.panel.is_unlocked());
    let info = b.get("/v1/local/session").await.ok();
    assert_eq!(info["trial"], true);
    assert_eq!(info["key_until"], info["expires_at"]);
    w.set_time(START + KEY_IDLE_SECS);
    // The key of a key file is dropped at that moment.
    r.panel.unlock(key, false);
    w.set_time(START + 2 * KEY_IDLE_SECS);
    assert!(!r.panel.is_unlocked());
    w.set_time(START + KEY_IDLE_SECS);

    // The server changes the draft after it was shown: the shown one is signed.
    let mut changed = manifest();
    changed.election_id = id;
    changed.name = "Başka bir oylama".into();
    sqlx::query("UPDATE election_drafts SET manifest = $1")
        .bind(to_canonical_bytes(&changed).unwrap())
        .execute(&w.voting_db.pool)
        .await
        .unwrap();
    r.enter(&w);
    // Two clicks at once: one signs.
    let (one, two) = tokio::join!(b.confirm(&c2), b.confirm(&c2));
    let mut states = [one["state"].clone(), two["state"].clone()];
    states.sort_by_key(|s| s.as_str().unwrap().to_owned());
    assert_eq!(states, [json!("gone"), json!("signed")]);
    let name: Vec<u8> = sqlx::query_scalar("SELECT manifest FROM elections")
        .fetch_one(&w.voting_db.pool)
        .await
        .unwrap();
    assert!(contains(&name, "İmza aracı testi".as_bytes()));
    assert!(!contains(&name, "Başka bir oylama".as_bytes()));
    assert_eq!(b.confirm(&c2).await["state"], "gone", "used");
    r.task.abort();
    w.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_links_and_the_sessions_end() {
    let w = World::new().await;
    let r = Running::start(&w).await;

    // A link: once, for two minutes, and only the newest.
    let old = r.enter(&w);
    let link = r.enter(&w);
    let mut b = r.browser();
    assert_eq!(b.open(&old).await.status, 401);
    w.set_time(START + LINK_SECS);
    assert_eq!(b.open(&link).await.status, 401);
    let link = r.enter(&w);
    b.open(&link).await.ok();
    assert_eq!(r.browser().open(&link).await.status, 401);

    // The admin API does not answer: the link still works afterwards.
    let link = r.enter(&w);
    w.admin_api.drop_posts(true);
    let mut later = r.browser();
    assert_eq!(later.open(&link).await.status, 503);
    w.admin_api.drop_posts(false);
    later.open(&link).await.ok();
    let b = later;

    // Requests the page makes by itself do not keep the session alive; the admin API sees the same.
    let at = START + LINK_SECS + SESSION_IDLE - 1;
    w.set_time(at);
    b.background("/v1/admin/elections").await.ok();
    w.set_time(at + 1);
    assert_eq!(b.background("/v1/admin/elections").await.status, 401);
    r.panel.tick().await;
    r.terminal_shows("oturumu süresi doldu");
    assert!(!r.panel.is_unlocked());

    // A logout ends both sides.
    let sessions = async || -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM admin_sessions")
            .fetch_one(&w.voting_db.pool)
            .await
            .unwrap()
    };
    let b = r.logged_in(&w).await;
    let before = sessions().await;
    b.post("/v1/local/logout", json!({"v": 1})).await.ok();
    assert_eq!(sessions().await, before - 1);
    assert_eq!(b.get("/v1/admin/elections").await.status, 401);

    // The admin API ends its side: the browser's ends too.
    let b = r.logged_in(&w).await;
    sqlx::query("DELETE FROM admin_sessions")
        .execute(&w.voting_db.pool)
        .await
        .unwrap();
    assert_eq!(b.get("/v1/admin/elections").await.status, 401);
    assert_eq!(b.get("/v1/local/session").await.status, 401);
    r.task.abort();
    w.cleanup().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: make test-db"]
async fn other_sites_and_unlisted_requests_get_nothing() {
    let w = World::new().await;
    let r = Running::start(&w).await;
    let b = r.logged_in(&w).await;
    let list = "GET /v1/admin/elections";
    let with = |change: &[(&'static str, &str)]| {
        let mut h: Vec<_> = b
            .headers()
            .into_iter()
            .filter(|(n, _)| !change.iter().any(|(c, _)| c == n))
            .collect();
        h.extend(
            change
                .iter()
                .filter(|(_, v)| !v.is_empty())
                .map(|(n, v)| (*n, (*v).to_owned())),
        );
        h
    };
    let port = r.address.port();
    assert_eq!(b.raw(list, &with(&[]), b"").await.status, 200);

    // DNS rebinding: another name for this address, also with the right cookie; and no name.
    let named = format!("evil.example:{port}");
    let local = format!("localhost:{port}");
    for host in [named.as_str(), &local, "127.0.0.1", "127.0.0.1:1"] {
        assert_eq!(b.raw(list, &with(&[("Host", host)]), b"").await.status, 403);
        let page = b.raw("GET /", &with(&[("Host", host)]), b"").await;
        assert_eq!(page.status, 403, "{host}");
    }
    let whole = format!("GET http://evil.example:{port}/v1/admin/elections");
    assert_eq!(b.raw(&whole, &with(&[]), b"").await.status, 403);

    // Another site, and another port of this computer (whose requests carry the cookie).
    for site in ["cross-site", "same-site"] {
        let h = with(&[("Sec-Fetch-Site", site)]);
        assert_eq!(b.raw(list, &h, b"").await.status, 403);
    }
    let h = with(&[("Origin", "http://127.0.0.1:3000")]);
    assert_eq!(b.raw(list, &h, b"").await.status, 403);
    let own = format!("http://{}", r.address);
    let body = br#"{"v":1}"#;
    let logout = "POST /v1/local/logout";
    for (origin, media, status) in [
        ("http://127.0.0.1:3000", "application/json", 403),
        ("", "application/json", 403),
        ("null", "application/json", 403),
        (own.as_str(), "text/plain", 400),
    ] {
        let h = with(&[("Origin", origin), ("Content-Type", media)]);
        assert_eq!(b.raw(logout, &h, body).await.status, status, "{origin}");
    }

    // Without the cookie there are only the page's files.
    let stranger = r.browser();
    for path in [
        "/v1/admin/elections",
        "/v1/admin/drafts",
        "/v1/admin/audit",
        "/v1/local/session",
        "/v1/local/sign/00",
    ] {
        assert_eq!(stranger.get(path).await.status, 401, "{path}");
    }
    let confirm = json!({"v": 1, "confirmation": "x"});
    let a = stranger.post("/v1/local/sign/confirm", confirm).await;
    assert_eq!(a.status, 401);
    let page = stranger.get("/").await;
    assert_eq!((page.status, &page.body[..]), (200, &b"<h1>panel</h1>"[..]));
    assert!(
        page.head
            .contains("content-security-policy: default-src 'none';")
    );
    assert_eq!(stranger.get("/_next/a.js").await.status, 200);
    for path in [
        "/headers.json",
        "/../outside.txt",
        "/_next/../../outside.txt",
        "/%2e%2e/outside.txt",
    ] {
        let a = stranger.get(path).await;
        assert_eq!(
            (a.status, &a.body[..]),
            (404, &b"<h1>404</h1>"[..]),
            "{path}"
        );
    }

    // The admin API's other requests are not passed on, and no address leads to them.
    let id = "05".repeat(28);
    let before = w.admin_api.sent.lock().unwrap().len();
    for path in [
        "/v1/admin/session".to_owned(),
        "/v1/admin/challenge".into(),
        format!("/v1/admin/elections/{id}/result-files"),
        format!("/v1/admin/elections/{id}/result-files/final.bin"),
        "/v1/admin/jobs/5/requeue/x".into(),
    ] {
        assert_eq!(b.get(&path).await.status, 404, "{path}");
    }
    for path in ["challenge", "login", "session", "logout"] {
        let a = b.post(&format!("/v1/admin/{path}"), json!({"v": 1})).await;
        assert_eq!(a.status, 404, "{path}");
    }
    for path in [
        "/v1/admin/elections/..%2Fsession",
        "/v1/admin/drafts/xyz",
        "/v1/admin/audit?before=1%26x",
        "/v1/admin/audit?action=login%26before%3D1",
        "/v1/admin/audit?election_id=xyz",
        "/v1/admin/audit?other=1",
    ] {
        assert_eq!(b.get(path).await.status, 400, "{path}");
    }
    assert_eq!(w.admin_api.sent.lock().unwrap().len(), before);
    r.task.abort();
    w.cleanup().await;
}
