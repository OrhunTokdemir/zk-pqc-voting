// SPDX-License-Identifier: MIT OR Apache-2.0

//! The job queue's guarantees (phase 3 acceptance):
//!
//! - two concurrent workers never get the same job;
//! - a job is not lost when its worker crashes (tested with a real process killed by SIGKILL);
//! - a failed attempt is counted and the job is released, up to MAX_ATTEMPTS;
//! - a finished job is deleted, together with the job's own writes;
//! - an idle worker is woken by NOTIFY, before its poll interval;
//! - a failed job runs again once the administration puts it back.

mod common;

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{add_election, election_id, test_db};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use zk_pqc_voting_db::queue::{MAX_ATTEMPTS, failed_jobs, requeue};
use zk_pqc_voting_db::testing::TestDb;
use zk_pqc_voting_db::{Database, JobKind, Retry, Waiter, enqueue, next_job, take};

/// Jobs still in the table.
async fn job_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM jobs")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_taken_job_is_skipped_by_other_workers() {
    let t = test_db(Database::Voting).await;
    let first = enqueue(&t.pool, JobKind::VerifyBallot, &json!({"seq": 1}))
        .await
        .unwrap();
    let second = enqueue(&t.pool, JobKind::VerifyBallot, &json!({"seq": 2}))
        .await
        .unwrap();

    // Worker A gets the oldest job and holds it; worker B skips it and gets the next one; a third
    // worker finds nothing free. Each `take` runs on its own pooled connection.
    let a = take(&t.pool, &[JobKind::VerifyBallot])
        .await
        .unwrap()
        .unwrap();
    let b = take(&t.pool, &[JobKind::VerifyBallot])
        .await
        .unwrap()
        .unwrap();
    assert_eq!((a.id(), b.id()), (first, second));
    assert!(take(&t.pool, &JobKind::ALL).await.unwrap().is_none());
    // Kinds are respected: nobody asked for another kind's job.
    assert!(
        take(&t.pool, &[JobKind::ChainWrite])
            .await
            .unwrap()
            .is_none()
    );

    // Completing deletes the job; the other one is still held, so the queue stays empty for others.
    a.complete().await.unwrap();
    assert_eq!(job_count(&t.pool).await, 1);
    assert!(take(&t.pool, &JobKind::ALL).await.unwrap().is_none());
    b.complete().await.unwrap();
    assert_eq!(job_count(&t.pool).await, 0);
    t.cleanup().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PostgreSQL: make test-db"]
async fn concurrent_workers_take_each_job_exactly_once() {
    const JOBS: usize = 200;
    const WORKERS: usize = 8;
    let t = test_db(Database::Voting).await;
    let mut all = BTreeSet::new();
    for i in 0..JOBS {
        let kind = JobKind::ALL[i % JobKind::ALL.len()];
        all.insert(enqueue(&t.pool, kind, &json!({ "n": i })).await.unwrap());
    }

    // Every worker records each job it takes. A job taken twice would appear twice in `taken`.
    let taken = Arc::new(Mutex::new(Vec::new()));
    let mut workers = Vec::new();
    for _ in 0..WORKERS {
        let pool = t.pool.clone();
        let taken = Arc::clone(&taken);
        workers.push(tokio::spawn(async move {
            while let Some(job) = take(&pool, &JobKind::ALL).await.unwrap() {
                taken.lock().unwrap().push(job.id());
                // Hold the job for a moment so that the workers overlap.
                tokio::time::sleep(Duration::from_millis(2)).await;
                job.complete().await.unwrap();
            }
        }));
    }
    for w in workers {
        w.await.unwrap();
    }

    let taken = taken.lock().unwrap().clone();
    let unique: BTreeSet<_> = taken.iter().copied().collect();
    assert_eq!(taken.len(), JOBS, "a job was taken more than once");
    assert_eq!(unique, all, "every job was taken");
    assert_eq!(job_count(&t.pool).await, 0);
    t.cleanup().await.unwrap();
}

/// Environment variable telling [`crash_child`] which schema to use.
const CRASH_SCHEMA: &str = "ZKV_DB_CRASH_SCHEMA";
/// Line the child prints once it holds the job.
const TAKEN: &str = "zkv-crash-child took job ";

/// Not a test of its own: [`a_crashed_worker_loses_no_job`] runs this test binary again as a child
/// process with only this test selected and [`CRASH_SCHEMA`] set. The child takes a job, reports it and
/// waits to be killed. Without the variable (a normal test run) it does nothing.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn crash_child() {
    let Ok(schema) = std::env::var(CRASH_SCHEMA) else {
        return;
    };
    let t = TestDb::attach(Database::Voting, &schema).await.unwrap();
    let job = take(&t.pool, &JobKind::ALL)
        .await
        .unwrap()
        .expect("a job to take");
    println!("{TAKEN}{}", job.id());
    std::io::stdout().flush().unwrap();
    // The parent kills this process (SIGKILL) while the job is held: no cleanup code runs.
    tokio::time::sleep(Duration::from_secs(120)).await;
    drop(job);
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_crashed_worker_loses_no_job() {
    let t = test_db(Database::Voting).await;
    let id = enqueue(&t.pool, JobKind::Aggregate, &json!({"election_id": "00"}))
        .await
        .unwrap();

    // Start the child worker: this same test binary, running only `crash_child`.
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["crash_child", "--exact", "--ignored", "--nocapture"])
        .env(CRASH_SCHEMA, t.schema())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let reported = tokio::time::timeout(
        Duration::from_secs(60),
        tokio::task::spawn_blocking(move || {
            BufReader::new(stdout)
                .lines()
                .map_while(Result::ok)
                .find_map(|line| line.strip_prefix(TAKEN).map(str::to_owned))
        }),
    )
    .await
    .expect("the child did not report taking the job in time")
    .unwrap()
    .expect("the child exited without taking the job");
    assert_eq!(reported, id.to_string());

    // While the child holds it, nobody else gets the job.
    assert!(take(&t.pool, &JobKind::ALL).await.unwrap().is_none());

    // Crash: SIGKILL, so the child cannot roll back or clean up; only its socket closes.
    child.kill().unwrap();
    child.wait().unwrap();

    // PostgreSQL notices the closed connection, rolls the child's transaction back and releases the
    // row lock. The job is available again, unchanged (a crash is not counted as an attempt).
    let deadline = Instant::now() + Duration::from_secs(15);
    let job = loop {
        if let Some(job) = take(&t.pool, &JobKind::ALL).await.unwrap() {
            break job;
        }
        assert!(
            Instant::now() < deadline,
            "the job was not released after the crash"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    assert_eq!(job.id(), id);
    assert_eq!(job.attempts(), 0);
    job.complete().await.unwrap();
    assert_eq!(job_count(&t.pool).await, 0);
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn failures_are_counted_until_the_job_is_marked_failed() {
    let t = test_db(Database::Voting).await;
    let id = enqueue(&t.pool, JobKind::ChainWrite, &json!({}))
        .await
        .unwrap();

    for attempt in 1..=MAX_ATTEMPTS {
        let job = take(&t.pool, &[JobKind::ChainWrite])
            .await
            .unwrap()
            .unwrap();
        assert_eq!((job.id(), job.attempts()), (id, attempt - 1));
        let outcome = job.retry("rpc_timeout").await.unwrap();
        if attempt < MAX_ATTEMPTS {
            assert_eq!(outcome, Retry::Later { attempts: attempt });
        } else {
            assert_eq!(outcome, Retry::Failed);
        }
    }

    // A failed job is kept (for the admin panel) but never taken again.
    assert!(take(&t.pool, &JobKind::ALL).await.unwrap().is_none());
    let (attempts, failed, last_error): (i32, bool, String) =
        sqlx::query_as("SELECT attempts, failed, last_error FROM jobs WHERE id = $1")
            .bind(id)
            .fetch_one(&t.pool)
            .await
            .unwrap();
    assert_eq!(
        (attempts, failed, last_error.as_str()),
        (MAX_ATTEMPTS, true, "rpc_timeout")
    );
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn an_error_kind_must_be_a_plain_word() {
    let t = test_db(Database::Voting).await;
    enqueue(&t.pool, JobKind::VerifyBallot, &json!({}))
        .await
        .unwrap();
    let job = take(&t.pool, &JobKind::ALL).await.unwrap().unwrap();
    // Something that could carry request data is refused before it reaches the database.
    assert!(matches!(
        job.retry("proof for N_e 0x1234 failed").await,
        Err(zk_pqc_voting_db::Error::Invalid(_))
    ));
    // The refused retry dropped the job's transaction: the job is back, attempts unchanged. sqlx rolls a
    // dropped transaction back while its connection returns to the pool, in the background; until then
    // the row is still locked and `take` (SKIP LOCKED) passes it over. So wait for it, up to two seconds.
    let mut back = None;
    for _ in 0..100 {
        back = take(&t.pool, &JobKind::ALL).await.unwrap();
        if back.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let job = back.expect("the job is free again after the rollback");
    assert_eq!(job.attempts(), 0);

    // The database has the same rule, for any other client of the table (e.g. arweave-writer).
    drop(job);
    let code = sqlx::query("UPDATE jobs SET last_error = 'Bad Word'")
        .execute(&t.pool)
        .await
        .unwrap_err();
    assert_eq!(
        common::sql_state(&code).as_deref(),
        Some(common::CHECK_VIOLATION)
    );
    t.cleanup().await.unwrap();
}

/// The job's own work: here, inserting a row through the job's transaction.
async fn write(job: &mut zk_pqc_voting_db::Job) -> Result<(), sqlx::Error> {
    sqlx::query(common::INSERT_ELECTION)
        .bind(election_id(1))
        .bind(&b"x"[..])
        .execute(job.conn())
        .await
        .map(|_| ())
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_jobs_writes_commit_or_roll_back_with_it() {
    let t = test_db(Database::Voting).await;
    enqueue(&t.pool, JobKind::VerifyCommitment, &json!({"election": 1}))
        .await
        .unwrap();
    let elections = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM elections")
            .fetch_one(&t.pool)
            .await
            .unwrap()
    };

    // A failed attempt: its write is undone together with the attempt.
    let mut job = take(&t.pool, &JobKind::ALL).await.unwrap().unwrap();
    write(&mut job).await.unwrap();
    // Not visible to others before the job ends.
    assert_eq!(elections().await, 0);
    job.retry("invalid_proof").await.unwrap();
    assert_eq!(elections().await, 0);

    // A successful attempt: its write and the job's deletion commit together.
    let mut job = take(&t.pool, &JobKind::ALL).await.unwrap().unwrap();
    assert_eq!(job.attempts(), 1);
    write(&mut job).await.unwrap();
    job.complete().await.unwrap();
    assert_eq!(elections().await, 1);
    assert_eq!(job_count(&t.pool).await, 0);
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn the_payload_round_trips() {
    #[derive(Debug, PartialEq, Deserialize)]
    struct VerifyBallot {
        seq: i64,
    }
    let t = test_db(Database::Voting).await;
    enqueue(&t.pool, JobKind::VerifyBallot, &json!({"seq": 42}))
        .await
        .unwrap();
    let job = take(&t.pool, &JobKind::ALL).await.unwrap().unwrap();
    assert_eq!(job.kind(), JobKind::VerifyBallot);
    assert_eq!(
        job.payload::<VerifyBallot>().unwrap(),
        VerifyBallot { seq: 42 }
    );
    assert!(job.payload::<Vec<u8>>().is_err());
    job.complete().await.unwrap();
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn an_idle_worker_wakes_on_notify() {
    let t = test_db(Database::Voting).await;
    // A long poll interval: if the worker wakes in time, it was the notification.
    let poll = Duration::from_secs(30);
    let waiter = Waiter::with_poll(&t.pool, poll).await.unwrap();

    let pool = t.pool.clone();
    let producer = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        enqueue(&pool, JobKind::ArweaveUpload, &json!({"item": "manifest"}))
            .await
            .unwrap()
    });
    let started = Instant::now();
    let job = tokio::time::timeout(
        Duration::from_secs(10),
        next_job(&t.pool, &waiter, &[JobKind::ArweaveUpload]),
    )
    .await
    .expect("the enqueue did not wake the waiting worker")
    .unwrap();
    assert!(started.elapsed() < poll);
    assert_eq!(job.id(), producer.await.unwrap());

    // A retried job is announced too, so an idle worker can pick it up again.
    job.retry("gateway_unavailable").await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_secs(10), waiter.wait())
            .await
            .expect("the retry did not wake the waiting worker")
    );
    t.cleanup().await.unwrap();
}

/// The administration puts a failed job back: its attempts count from 0 again and an idle worker wakes.
#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_requeued_job_wakes_a_worker() {
    let t = test_db(Database::Voting).await;
    let hex = format!("01{}", "00".repeat(27));
    let id = enqueue(&t.pool, JobKind::ChainWrite, &json!({ "election_id": hex }))
        .await
        .unwrap();
    for _ in 0..MAX_ATTEMPTS {
        let job = take(&t.pool, &[JobKind::ChainWrite]).await.unwrap();
        job.unwrap().retry("rpc_timeout").await.unwrap();
    }
    let waiter = Waiter::with_poll(&t.pool, Duration::from_secs(30))
        .await
        .unwrap();
    let failed = failed_jobs(&t.pool, 10).await.unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(
        (failed[0].id, failed[0].election_id.clone()),
        (id, Some(election_id(1)))
    );

    let mut conn = t.pool.acquire().await.unwrap();
    assert_eq!(
        requeue(&mut conn, id).await.unwrap().as_ref(),
        Some(&failed[0])
    );
    // Not failed any more: a second click does nothing.
    assert_eq!(requeue(&mut conn, id).await.unwrap(), None);
    drop(conn);
    assert!(
        tokio::time::timeout(Duration::from_secs(10), waiter.wait())
            .await
            .expect("the requeued job did not wake the waiting worker")
    );
    let job = take(&t.pool, &JobKind::ALL).await.unwrap().unwrap();
    assert_eq!((job.id(), job.attempts()), (id, 0));
    drop(job);
    t.cleanup().await.unwrap();
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn without_a_notification_the_waiter_polls() {
    let t = test_db(Database::Voting).await;
    let waiter = Waiter::with_poll(&t.pool, Duration::from_millis(200))
        .await
        .unwrap();
    let started = Instant::now();
    assert!(!waiter.wait().await, "nothing was enqueued");
    assert!(started.elapsed() >= Duration::from_millis(200));

    // A job enqueued in another test schema (a different channel) does not wake this waiter.
    let other = test_db(Database::Voting).await;
    add_election(&other.pool, &election_id(1)).await;
    enqueue(&other.pool, JobKind::VerifyBallot, &json!({}))
        .await
        .unwrap();
    assert!(!waiter.wait().await, "woken by another schema's queue");
    other.cleanup().await.unwrap();
    t.cleanup().await.unwrap();
}
