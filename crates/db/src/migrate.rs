// SPDX-License-Identifier: MIT OR Apache-2.0

//! Schema migrations.
//!
//! The SQL files under `crates/db/migrations/<database>/` are compiled into the binary by
//! `sqlx::migrate!` (it only reads that folder; it does not open `.env`). Each service applies its
//! database's migrations at start-up, logged in as the database's owner role, so no superuser is needed.
//! sqlx records the applied versions in `_sqlx_migrations` and takes an advisory lock while migrating,
//! so two services starting at once do not apply a migration twice.
//!
//! Rule: a migration that has been merged is never edited (sqlx stores a checksum and refuses a changed
//! file); changes go into a new numbered file.

use sqlx::PgPool;
use sqlx::migrate::Migrator;

use crate::{Database, Result};

/// Migrations of the voting database.
static VOTING: Migrator = sqlx::migrate!("migrations/voting");
/// Migrations of the e-Devlet mock's database.
static EDEVLET: Migrator = sqlx::migrate!("migrations/edevlet");

/// The migrator of `db`.
pub fn migrator(db: Database) -> &'static Migrator {
    match db {
        Database::Voting => &VOTING,
        Database::Edevlet => &EDEVLET,
    }
}

/// Applies the migrations of `db` that are not applied yet. Running it again changes nothing.
///
/// Tables are created in the connection's current schema (the first one on its `search_path`):
/// `public` for the services, a private schema per test (see [`crate::testing`]).
pub async fn migrate(pool: &PgPool, db: Database) -> Result<()> {
    migrator(db).run(pool).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde::Serialize;
    use zkv_api::voting::{
        BallotRejection, BallotState, CommitmentRejection, CommitmentState, ElectionPhase,
        SurveyAnswer,
    };

    use crate::JobKind;

    /// Every voting migration, in order: a CHECK list may be replaced by a later one.
    const VOTING_SQL: &str = concat!(
        include_str!("../migrations/voting/0001_init.sql"),
        include_str!("../migrations/voting/0002_voting_server.sql"),
        include_str!("../migrations/voting/0003_publication.sql"),
    );

    /// The JSON (snake_case) name of a unit enum variant, e.g. `BallotRejection::WrongRoot` ->
    /// `wrong_root`. For the tagged state enums, the name is under the `state` key.
    fn name(value: impl Serialize) -> String {
        match serde_json::to_value(value).unwrap() {
            serde_json::Value::String(s) => s,
            serde_json::Value::Object(map) => map["state"].as_str().unwrap().to_owned(),
            other => panic!("unexpected encoding {other}"),
        }
    }

    /// Every state, reason and kind the Rust code can write must be allowed by a CHECK list in the
    /// migrations, quoted exactly as the API spells it. (Catches a variant added to crates/api without a
    /// migration.)
    #[test]
    fn check_lists_cover_the_api_enums() {
        let mut names: Vec<String> = Vec::new();
        names.extend(
            [
                ElectionPhase::Registration,
                ElectionPhase::Preparation,
                ElectionPhase::Voting,
                ElectionPhase::Counting,
                ElectionPhase::Final,
            ]
            .map(name),
        );
        names.extend([CommitmentState::Pending, CommitmentState::Accepted].map(name));
        names.push(name(CommitmentState::Rejected(
            CommitmentRejection::Duplicate,
        )));
        names.extend(
            [
                CommitmentRejection::BadPermit,
                CommitmentRejection::InvalidProof,
                CommitmentRejection::WrongRoot,
                CommitmentRejection::Duplicate,
                CommitmentRejection::Malformed,
            ]
            .map(name),
        );
        names.extend(
            [
                BallotState::Pending,
                BallotState::Verified,
                BallotState::Stored,
                BallotState::Grouped,
                BallotState::Final,
                BallotState::Rejected(BallotRejection::Malformed),
            ]
            .map(name),
        );
        names.extend(
            [
                BallotRejection::InvalidProof,
                BallotRejection::WrongRoot,
                BallotRejection::WrongElection,
                BallotRejection::InvalidVote,
                BallotRejection::Duplicate,
                BallotRejection::ElectionClosed,
                BallotRejection::Malformed,
            ]
            .map(name),
        );
        names.extend([SurveyAnswer::Confirm, SurveyAnswer::Dispute].map(name));
        names.extend(JobKind::ALL.map(|k| k.as_str().to_owned()));
        names.extend(zkv_api::publication::Kind::ALL.map(|k| k.tag().to_owned()));

        for n in names {
            assert!(
                VOTING_SQL.contains(&format!("'{n}'")),
                "'{n}' is missing from a CHECK list in migrations/voting"
            );
        }
    }
}
