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

pub const ALL: [&str; 10] = [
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
