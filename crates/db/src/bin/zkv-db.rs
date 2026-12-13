// SPDX-License-Identifier: MIT OR Apache-2.0

//! `zkv-db reset-schema`: drops and re-creates the configured schemas of both databases and applies the
//! migrations. Used by `make e2e` (with `ZKV_CONFIG=e2e`, whose schemas are named `e2e`) so every
//! end-to-end run starts from empty tables. It refuses the `public` schema (the development data) and
//! runs only with `APP_ENV=dev`. It prints no value from the configuration.

use zk_pqc_voting_db::{Database, configured_schema, reset_schema};

const USAGE: &str = "usage: zkv-db reset-schema";

fn fail(msg: impl std::fmt::Display) -> ! {
    eprintln!("zkv-db: {msg}");
    std::process::exit(2);
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.as_slice() != ["reset-schema"] {
        fail(USAGE);
    }
    let root = std::env::current_dir().unwrap_or_else(|_| fail("no working directory"));
    let config = zkv_config::load(&root).unwrap_or_else(|e| fail(e.message()));
    for db in [Database::Voting, Database::Edevlet] {
        if let Err(e) = reset_schema(&config, db).await {
            fail(e);
        }
        // The schema name is a public setting (a plain identifier), not a secret.
        let schema = configured_schema(&config, db).unwrap_or_else(|e| fail(e));
        eprintln!("zkv-db: {} schema '{schema}' reset and migrated", db.role());
    }
}
