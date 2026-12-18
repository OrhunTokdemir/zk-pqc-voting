// SPDX-License-Identifier: MIT OR Apache-2.0

//! ML-DSA signing domains. Every signature in the protocol is made over
//! `u8 len ‖ domain ‖ message` (`zkv_pq_crypto::mldsa::domain_message`), so a signature for one purpose
//! never verifies for another. Message formats are defined in the phase that introduces them.

/// Election manifest, signed by the administration.
pub const MANIFEST: &str = "zk-pqc-voting/v1/manifest";
/// Registration acknowledgement for K, signed by e-Devlet.
pub const REGISTRATION: &str = "zk-pqc-voting/v1/registration";
/// Eligibility-tree root (with election id and leaf count), signed by e-Devlet.
pub const ELIGIBILITY_ROOT: &str = "zk-pqc-voting/v1/eligibility-root";
/// Permit: e-Devlet's signature on C_e after checking the eligibility proof.
pub const PERMIT: &str = "zk-pqc-voting/v1/permit";
/// Frozen voting-tree root, signed by the administration.
pub const VOTING_ROOT: &str = "zk-pqc-voting/v1/voting-root";
/// Ballot receipt, signed by the voting server (question S2.1).
pub const RECEIPT: &str = "zk-pqc-voting/v1/receipt";
/// Election result, signed by the administration.
pub const RESULT: &str = "zk-pqc-voting/v1/result";
/// Admin login challenge.
pub const ADMIN_LOGIN: &str = "zk-pqc-voting/v1/admin-login";
/// The OHTTP gateway's key configuration, signed by the administration (phase 6).
pub const OHTTP_KEYS: &str = "zk-pqc-voting/v1/ohttp-keys";
/// The administration's order to end an election's preparation early (phase 10).
pub const PREPARATION_END: &str = "zk-pqc-voting/v1/preparation-end";

// The BabyBear⁸ profile's statements (`crate::statement::wide`, phase 11b): the same roles over the wide
// values, each under its own domain, so a signature over one profile's statement never verifies as the other's.

/// Registration acknowledgement for the wide K, signed by e-Devlet.
pub const BB8_REGISTRATION: &str = "zk-pqc-voting/v1/bb8/registration";
/// Eligibility-tree root of a BabyBear⁸ election, signed by e-Devlet.
pub const BB8_ELIGIBILITY_ROOT: &str = "zk-pqc-voting/v1/bb8/eligibility-root";
/// Permit on a wide C_e, signed by e-Devlet.
pub const BB8_PERMIT: &str = "zk-pqc-voting/v1/bb8/permit";
/// Frozen voting-tree root of a BabyBear⁸ election, signed by the administration.
pub const BB8_VOTING_ROOT: &str = "zk-pqc-voting/v1/bb8/voting-root";
/// Ballot receipt of a BabyBear⁸ election, signed by the voting server.
pub const BB8_RECEIPT: &str = "zk-pqc-voting/v1/bb8/receipt";
/// Result of a BabyBear⁸ election, signed by the administration.
pub const BB8_RESULT: &str = "zk-pqc-voting/v1/bb8/result";

pub const ALL: [&str; 16] = [
    MANIFEST,
    REGISTRATION,
    ELIGIBILITY_ROOT,
    PERMIT,
    VOTING_ROOT,
    RECEIPT,
    RESULT,
    ADMIN_LOGIN,
    OHTTP_KEYS,
    PREPARATION_END,
    BB8_REGISTRATION,
    BB8_ELIGIBILITY_ROOT,
    BB8_PERMIT,
    BB8_VOTING_ROOT,
    BB8_RECEIPT,
    BB8_RESULT,
];

#[cfg(test)]
mod tests {
    #[test]
    fn domains_are_distinct_and_valid() {
        for (i, a) in super::ALL.iter().enumerate() {
            assert!(zkv_pq_crypto::mldsa::domain_message(a, b"").is_ok(), "{a}");
            for b in &super::ALL[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }
}
