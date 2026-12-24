// SPDX-License-Identifier: MIT OR Apache-2.0

//! The notes behind the panel's live view (migration 0011, `zk_pqc_voting_db::progress`; docs/decisions.md, "Panelde
//! canlı izleme"): written in the order they are given, read back newest first for one election only, and the
//! database refuses a note that says more than a fixed word and a total.

mod common;

use common::{
    CHECK_VIOLATION, FOREIGN_KEY_VIOLATION, add_election, assert_sql_state, db_sql_state,
    election_id, test_db,
};
use zk_pqc_voting_db::Database;
use zk_pqc_voting_db::progress::{Note, Notes, Step, add, event, page};
use zkv_core::ElectionId;

fn id(n: u8) -> ElectionId {
    ElectionId::from_bytes(&election_id(n)).unwrap()
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn notes_come_back_newest_first_for_their_election() {
    let t = test_db(Database::Voting).await;
    for n in [1, 2] {
        add_election(&t.pool, &election_id(n)).await;
    }
    let notes = Notes::new(&t.pool, id(1), Step::Count);
    notes.add(event::STARTED, Some((0, 3)));
    // From a proving thread, as the aggregator does.
    let noter = notes.noter();
    std::thread::spawn(move || {
        for done in 1..=3 {
            noter.add(event::GROUP, Some((done, 3)));
        }
    })
    .join()
    .unwrap();
    notes.add(event::FINISHED, None);
    notes.finish().await;
    let other = Note {
        step: Step::Ethereum,
        event: event::STARTED,
        // Nothing to count: the numbers are left out.
        count: Some((0, 0)),
    };
    add(&t.pool, &id(2), other).await.unwrap();

    let (now, entries) = page(&t.pool, &id(1), 4).await.unwrap();
    let seen: Vec<_> = entries
        .iter()
        .map(|e| (e.step.as_str(), e.event.as_str(), e.done, e.total))
        .collect();
    assert_eq!(
        seen,
        [
            ("count", "finished", None, None),
            ("count", "group", Some(3), Some(3)),
            ("count", "group", Some(2), Some(3)),
            ("count", "group", Some(1), Some(3)),
        ]
    );
    assert!(entries.iter().all(|e| (now - 60..=now).contains(&e.at)));
    let (_, entries) = page(&t.pool, &id(2), 10).await.unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!((entries[0].done, entries[0].total), (None, None));
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_note_holds_fixed_words_and_totals_only() {
    let t = test_db(Database::Voting).await;
    add_election(&t.pool, &election_id(1)).await;
    // An election that does not exist has no progress.
    let note = Note {
        step: Step::Arweave,
        event: event::SILENT,
        count: None,
    };
    let unknown = add(&t.pool, &id(9), note).await.unwrap_err();
    assert_eq!(
        db_sql_state(&unknown).as_deref(),
        Some(FOREIGN_KEY_VIOLATION)
    );
    let hex = "ab".repeat(32);
    for (step, event, item, done, total) in [
        ("vote", "started", None, None, None),
        ("count", "Group 3", None, None, None),
        // An N_e in hex is neither a word nor a kind of item.
        ("arweave", hex.as_str(), None, None, None),
        ("arweave", "uploaded", Some(hex.as_str()), None, None),
        ("count", "group", None, Some(1), None),
        ("count", "group", None, Some(4), Some(3)),
        ("count", "group", None, Some(-1), Some(3)),
    ] {
        let refused = sqlx::query(
            "INSERT INTO progress (election_id, step, event, item, done, total) VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(election_id(1))
        .bind(step)
        .bind(event)
        .bind(item)
        .bind(done)
        .bind(total)
        .execute(&t.pool)
        .await;
        assert_sql_state(refused, CHECK_VIOLATION);
    }
    t.cleanup().await.unwrap();
}
