// SPDX-License-Identifier: MIT OR Apache-2.0

//! Verifier worker: verifies commitments and ballots taken from the job queue and decides them.
//!
//! ```text
//! verifier-worker      run (from the repository root)
//! ```
//!
//! Configuration comes from `.env.example` defaults overlaid by `.env` (crates/config). Keys used:
//! `VERIFIER_CONCURRENCY` (jobs at once), `SERVER_MLDSA_SEED_FILE` (the receipt signing key), and the
//! database keys. Secret files are read with the 0600 check and never printed.

use std::sync::Arc;

use zk_pqc_voting_verifier_worker::{Worker, run, stderr_log};
use zkv_config::Config;
use zkv_db::Database;
use zkv_pq_crypto::mldsa::{Seed, SigningKey};

fn fail(message: impl std::fmt::Display) -> ! {
    eprintln!("verifier-worker: {message}");
    std::process::exit(1);
}

/// The voting server's receipt key from its 32-byte seed file.
fn signing_key(config: &Config) -> Result<SigningKey, String> {
    let seed = config
        .read_secret_file("SERVER_MLDSA_SEED_FILE")
        .map_err(|e| e.message().to_owned())?;
    let seed = Seed::from_slice(&seed).map_err(|_| "SERVER_MLDSA_SEED_FILE: not a 32-byte seed")?;
    SigningKey::from_seed(&seed).map_err(|_| "SERVER_MLDSA_SEED_FILE: unusable seed".into())
}

async fn start(config: Config) -> Result<(), String> {
    let concurrency: usize = config
        .require("VERIFIER_CONCURRENCY")
        .map_err(|e| e.message().to_owned())?
        .parse()
        .ok()
        .filter(|n| (1..=64).contains(n))
        .ok_or("VERIFIER_CONCURRENCY: a number from 1 to 64")?;
    let signer = signing_key(&config)?;
    // One connection per running job, one for the queue waiter, one spare.
    let pool = zkv_db::connect(&config, Database::Voting, concurrency as u32 + 2)
        .await
        .map_err(|e| e.to_string())?;
    zkv_db::migrate(&pool, Database::Voting)
        .await
        .map_err(|e| e.to_string())?;
    let worker = Arc::new(Worker {
        pool,
        signer,
        log: stderr_log(),
    });
    eprintln!("verifier-worker: running {concurrency} jobs at once");
    zkv_net::metrics::start_logged(&config, "VERIFIER_WORKER_METRICS_PORT", "verifier-worker")
        .await?;
    zk_pqc_voting_verifier_worker::metrics::register(worker.pool.clone());
    tokio::select! {
        result = run(worker, concurrency) => result.map_err(|e| e.to_string()),
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}

#[tokio::main]
async fn main() {
    let root = std::env::current_dir().unwrap_or_else(|_| fail("no working directory"));
    let config = zkv_config::load(&root).unwrap_or_else(|e| fail(e.message()));
    if std::env::args().len() > 1 {
        fail("usage: verifier-worker");
    }
    if let Err(e) = start(config).await {
        fail(e);
    }
}
