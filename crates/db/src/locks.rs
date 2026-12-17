// SPDX-License-Identifier: MIT OR Apache-2.0

//! Locks on a value instead of a row (PostgreSQL advisory locks), shared by the voting server and the
//! verifier worker. Both hold them until their transaction ends, and for moments only: never while a proof
//! is verified. Submissions with different values do not wait for each other.
//!
//! - [`nullifier`]: the worker decides the ballots of one N_e one at a time. The voting server takes the
//!   same lock before a ballot gets its sequence number. A number is given before the row can be seen by
//!   others (that is at the commit), so without the lock a second ballot could be seen, and counted, while
//!   the first one is still on its way. With it, whoever sees a ballot also sees every ballot of that N_e
//!   with a smaller number.
//! - [`commitment`]: the worker accepts one copy of a C_e.
//!
//! Two different values can fall on the same 64-bit key. They then wait for each other, nothing more.

use sqlx::PgConnection;

/// Waits for the lock on (`class`, election, value) and holds it until the transaction ends.
async fn lock(
    conn: &mut PgConnection,
    class: i64,
    election: &[u8],
    value: &[u8],
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended(encode($1 || $2, 'hex'), $3))")
        .bind(election)
        .bind(value)
        .bind(class)
        .execute(conn)
        .await?;
    Ok(())
}

/// Locks one C_e of an election.
pub async fn commitment(
    conn: &mut PgConnection,
    election: &[u8],
    c: &[u8],
) -> Result<(), sqlx::Error> {
    lock(conn, 1, election, c).await
}

/// Locks one N_e of an election.
pub async fn nullifier(
    conn: &mut PgConnection,
    election: &[u8],
    n: &[u8],
) -> Result<(), sqlx::Error> {
    lock(conn, 2, election, n).await
}
