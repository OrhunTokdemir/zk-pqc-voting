// SPDX-License-Identifier: MIT OR Apache-2.0

//! Mock accounts: `TEST-` identities with an Argon2id password hash, a fake birth date and province.
//!
//! The mock never stores a real national identity number: only `TEST-…` identities are accepted, by the
//! service here and by a CHECK constraint in the database.

use argon2::password_hash::{PasswordHasher as _, PasswordVerifier as _};
use argon2::{Algorithm, Argon2, Params, Version};
use sqlx::PgPool;

/// Shape of a mock identity; the same rule as the database's CHECK constraint.
pub fn is_test_identity(identity: &str) -> bool {
    identity.len() <= 64
        && identity.strip_prefix("TEST-").is_some_and(|rest| {
            !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

/// Argon2id cost (docs/decisions.md: OWASP minimum m = 19 MiB, t = 2, p = 1; higher is allowed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Argon2Cost {
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

impl Argon2Cost {
    pub const OWASP_MINIMUM: Self = Self {
        memory_kib: 19_456,
        iterations: 2,
        parallelism: 1,
    };

    /// Refuses settings below the OWASP minimum.
    pub fn new(memory_kib: u32, iterations: u32, parallelism: u32) -> Result<Self, String> {
        let min = Self::OWASP_MINIMUM;
        if memory_kib < min.memory_kib || iterations < min.iterations || parallelism < 1 {
            return Err(
                "Argon2id settings are below the OWASP minimum (m=19456 KiB, t=2, p=1)".into(),
            );
        }
        Ok(Self {
            memory_kib,
            iterations,
            parallelism,
        })
    }

    fn hasher(self) -> Argon2<'static> {
        let params = Params::new(self.memory_kib, self.iterations, self.parallelism, None)
            .expect("Argon2 parameters were checked in Argon2Cost::new");
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
    }
}

/// A PHC string (`$argon2id$v=19$m=…`) for `password`, with a fresh random salt. CPU and memory heavy:
/// call it from a blocking thread.
pub fn hash_password(password: &str, cost: Argon2Cost) -> Result<String, String> {
    cost.hasher()
        .hash_password(password.as_bytes())
        .map(|h| h.to_string())
        .map_err(|_| "password hashing failed".to_owned())
}

/// Whether `password` matches the PHC string `hash`. The cost comes from the hash itself. CPU and
/// memory heavy: call it from a blocking thread.
pub fn verify_password(password: &str, hash: &str) -> bool {
    // The parameters in `hash` decide the work; the hasher's own cost is not used for verification.
    Argon2::default()
        .verify_password(password.as_bytes(), hash)
        .is_ok()
}

/// A mock account for [`create_test_account`].
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestAccount {
    pub identity: String,
    /// Read from the account file; hashed before it reaches the database.
    pub password: String,
    /// `YYYY-MM-DD` (fake).
    pub birth_date: String,
    /// Plate code 1-81 (fake).
    pub province: u8,
}

/// Adds a mock account (development and tests only; the devtool creates voters with it).
pub async fn create_test_account(
    pool: &PgPool,
    account: &TestAccount,
    cost: Argon2Cost,
) -> Result<(), String> {
    if !is_test_identity(&account.identity) {
        return Err("only TEST- identities can be created".into());
    }
    if !(1..=81).contains(&account.province) {
        return Err("province must be 1-81".into());
    }
    let password = account.password.clone();
    let hash = tokio::task::spawn_blocking(move || hash_password(&password, cost))
        .await
        .map_err(|_| "password hashing failed".to_owned())??;
    sqlx::query(
        "INSERT INTO credentials (identity, password_hash, birth_date, province) \
         VALUES ($1, $2, $3::date, $4)",
    )
    .bind(&account.identity)
    .bind(&hash)
    .bind(&account.birth_date)
    .bind(i16::from(account.province))
    .execute(pool)
    .await
    .map_err(|_| "account could not be stored (duplicate identity or bad birth date)".to_owned())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_test_identities() {
        assert!(is_test_identity("TEST-0001"));
        assert!(is_test_identity("TEST-a-b-C"));
        // A real identity number (11 digits) and other shapes are refused.
        assert!(!is_test_identity("12345678901"));
        assert!(!is_test_identity("TEST-"));
        assert!(!is_test_identity("test-0001"));
        assert!(!is_test_identity("TEST-00 01"));
        assert!(!is_test_identity("TEST-ğ"));
        assert!(!is_test_identity(&format!("TEST-{}", "1".repeat(60))));
    }

    #[test]
    fn cost_floor() {
        assert!(Argon2Cost::new(19_456, 2, 1).is_ok());
        assert!(Argon2Cost::new(19_455, 2, 1).is_err());
        assert!(Argon2Cost::new(19_456, 1, 1).is_err());
        assert!(Argon2Cost::new(19_456, 2, 0).is_err());
    }

    #[test]
    fn hash_and_verify() {
        let h = hash_password("correct horse", Argon2Cost::OWASP_MINIMUM).unwrap();
        assert!(h.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
        assert!(verify_password("correct horse", &h));
        assert!(!verify_password("correct horsf", &h));
        assert!(!verify_password("correct horse", "not a hash"));
    }
}
