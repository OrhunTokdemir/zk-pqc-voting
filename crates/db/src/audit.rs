// SPDX-License-Identifier: MIT OR Apache-2.0

//! The audit log (`audit_log`, docs/decisions.md, "Faz 10"): what the administration did and when an
//! election changed its phase. Written in the transaction of the action itself, so an entry exists exactly
//! when the action took effect: the voting server records the signatures it accepts and the phase changes,
//! the admin API logins, drafts and requeued jobs.
//!
//! The log has times, so nothing a voter does may ever be in it: no commitment, ballot or registration.

use std::collections::BTreeMap;

use sqlx::PgExecutor;
use sqlx::types::Json;
use zkv_core::ElectionId;

use crate::Result;

/// What can be recorded. The names are the values stored in `audit_log.action`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// The administration's tool logged in and got a one-use token.
    LoginLink,
    /// A session was opened with such a token.
    Login,
    Logout,
    CreateDraft,
    DiscardDraft,
    RequeueJob,
    /// One more step of spending on Sepolia was allowed for an election (`detail.limit_wei`: the new limit).
    AllowSpending,
    /// The administration's signed manifest was accepted.
    PublishElection,
    /// Its signed early end of the preparation was accepted.
    EndPreparation,
    /// Its signature on the voting root was accepted.
    SignVotingRoot,
    /// Its signature on the result was accepted.
    SignResult,
    /// The system moved the election on (`detail.phase`).
    PhaseChange,
    /// The system froze the voting tree; the root waits for the signature.
    VotingTreeFrozen,
}

impl Action {
    pub const ALL: [Self; 13] = [
        Self::LoginLink,
        Self::Login,
        Self::Logout,
        Self::CreateDraft,
        Self::DiscardDraft,
        Self::RequeueJob,
        Self::AllowSpending,
        Self::PublishElection,
        Self::EndPreparation,
        Self::SignVotingRoot,
        Self::SignResult,
        Self::PhaseChange,
        Self::VotingTreeFrozen,
    ];

    /// The action with this stored name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.as_str() == name)
    }

    /// The name stored in the database (snake_case).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LoginLink => "login_link",
            Self::Login => "login",
            Self::Logout => "logout",
            Self::CreateDraft => "create_draft",
            Self::DiscardDraft => "discard_draft",
            Self::RequeueJob => "requeue_job",
            Self::AllowSpending => "allow_spending",
            Self::PublishElection => "publish_election",
            Self::EndPreparation => "end_preparation",
            Self::SignVotingRoot => "sign_voting_root",
            Self::SignResult => "sign_result",
            Self::PhaseChange => "phase_change",
            Self::VotingTreeFrozen => "voting_tree_frozen",
        }
    }
}

/// Adds one entry through `executor`, normally the open transaction of the action.
///
/// `actor` is the SHA-256 of the acting administration's public key; `None` for what the system does by
/// itself. `detail` holds short public facts (a phase, a job kind), never a value of a voter.
pub async fn record<'e>(
    executor: impl PgExecutor<'e>,
    actor: Option<&[u8; 32]>,
    action: Action,
    election: Option<&ElectionId>,
    detail: &[(&str, &str)],
) -> Result<()> {
    let detail: BTreeMap<&str, &str> = detail.iter().copied().collect();
    sqlx::query(
        "INSERT INTO audit_log (actor, action, election_id, detail) VALUES ($1, $2, $3, $4)",
    )
    .bind(actor.map(<[u8; 32]>::as_slice))
    .bind(action.as_str())
    .bind(election.map(|e| e.to_bytes().to_vec()))
    .bind(Json(detail))
    .execute(executor)
    .await?;
    Ok(())
}

/// One stored entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    /// Unix seconds.
    pub at: i64,
    pub actor: Option<Vec<u8>>,
    pub action: String,
    pub election_id: Option<Vec<u8>>,
    pub detail: BTreeMap<String, String>,
}

/// Which entries [`page`] returns; what is `None` does not matter.
#[derive(Clone, Copy, Debug, Default)]
pub struct Filter {
    /// Older than this entry's id.
    pub before: Option<i64>,
    pub election: Option<ElectionId>,
    pub action: Option<Action>,
}

/// The `limit` newest entries that pass `filter`, newest first.
pub async fn page<'e>(
    executor: impl PgExecutor<'e>,
    filter: &Filter,
    limit: i64,
) -> Result<Vec<Entry>> {
    type Row = (
        i64,
        i64,
        Option<Vec<u8>>,
        String,
        Option<Vec<u8>>,
        Json<BTreeMap<String, String>>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, extract(epoch FROM at)::bigint, actor, action, election_id, detail \
         FROM audit_log WHERE ($1::bigint IS NULL OR id < $1) \
                          AND ($2::bytea IS NULL OR election_id = $2) \
                          AND ($3::text IS NULL OR action = $3) \
         ORDER BY id DESC LIMIT $4",
    )
    .bind(filter.before)
    .bind(filter.election.map(|e| e.to_bytes().to_vec()))
    .bind(filter.action.map(Action::as_str))
    .bind(limit)
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, at, actor, action, election_id, Json(detail))| Entry {
            id,
            at,
            actor,
            action,
            election_id,
            detail,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_distinct_fixed_words() {
        let names: std::collections::HashSet<_> = Action::ALL.iter().map(|a| a.as_str()).collect();
        assert_eq!(names.len(), Action::ALL.len());
        for action in Action::ALL {
            assert_eq!(Action::from_name(action.as_str()), Some(action));
        }
        assert_eq!(Action::from_name("Login"), None);
        // The CHECK of the column.
        assert!(names.iter().all(|n| {
            n.len() <= 64
                && n.starts_with(|c: char| c.is_ascii_lowercase())
                && n.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        }));
    }
}
