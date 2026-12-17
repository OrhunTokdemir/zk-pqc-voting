// SPDX-License-Identifier: MIT OR Apache-2.0

//! The administration's tool against the real services, through recorders that keep every byte it sends.
//!
//! One election goes from a stored draft to the signed result with the terminal commands: manifest, early end
//! of the preparation, voting root, result. The services and the recorders are common/world.rs.
//!
//! Needs the PostgreSQL of `make db-up`; `make test-db` runs it.

mod common;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use common::world::*;
use common::*;
use zk_pqc_voting_admin_cli::commands::KeySource;
use zk_pqc_voting_admin_cli::flow::DEFAULT_LEAD;
use zk_pqc_voting_admin_cli::keyfile;
use zkv_db::testing::TestDb;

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

    let id = w.store_draft().await;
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
    assert!(run!(wrong, pending).0.is_err());
    let stranger = w.folder.path().join("stranger.json");
    keyfile::create_from(&stranger, PASSWORD, &[0x77; 32]).unwrap();
    let mut t = Scripted::new();
    let mut app = w.app(&mut t);
    app.key = KeySource::File(stranger);
    assert!(app.pending().await.unwrap_err().contains("değil"));
    assert_eq!(w.sent().len(), before);

    // Everything sent, and everything shown, without the secrets.
    let sent = w.sent();
    assert_no_secret(&w, "what was sent", &sent);
    assert_no_secret(&w, "what was shown", shown.as_bytes());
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

#[test]
fn a_short_secret_is_found_inside_base64_and_not_by_chance() {
    let name = b"admin-key";
    for before in 0..6usize {
        for after in 0..4usize {
            let message = [&vec![0xA7; before][..], name, &vec![0x5C; after]].concat();
            let text = STANDARD.encode(&message);
            assert!(
                spellings(name).iter().any(|s| contains(text.as_bytes(), s)),
                "{before} bytes before, {after} after"
            );
        }
    }
    // No shorter than the name itself: four letters of base64 turn up in random signatures.
    assert!(spellings(name).iter().all(|s| s.len() >= name.len()));
}
