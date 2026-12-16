// SPDX-License-Identifier: MIT OR Apache-2.0

//! Admin API (phase 10): ML-DSA challenge login. The admin's private key never reaches the server.
//! Where the admin signs (browser or CLI) is decided in phase 10: the browser has no signing code.

use serde::{Deserialize, Serialize};
use zkv_core::manifest::SignedManifest;
use zkv_pq_crypto::mldsa::{PublicKey, Signature};

use crate::images::CandidateImage;

/// Random bytes the server issues for one login.
pub const CHALLENGE_LEN: usize = 32;

/// `POST /v1/admin/challenge`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeResponse {
    pub v: u16,
    /// Lowercase hex of [`CHALLENGE_LEN`] random bytes; single use, short-lived.
    pub challenge: String,
}

/// `POST /v1/admin/session`: the challenge signed under [`zkv_core::domains::ADMIN_LOGIN`].
/// Success sets the session cookie.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminLoginRequest {
    pub v: u16,
    pub public_key: PublicKey,
    pub challenge: String,
    pub signature: Signature,
}

/// Publishing a signed manifest: the voting server's `POST /v1/elections` (phase 5; the signature is the
/// authorization) and, from phase 10, the admin API's `POST /v1/admin/elections`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublishElectionRequest {
    pub v: u16,
    pub manifest: SignedManifest,
    /// The candidates' pictures: exactly those whose digests the manifest signs
    /// ([`crate::images::check_images`]). They come with the manifest, so no election is ever published
    /// without them.
    pub images: Vec<CandidateImage>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::API_VERSION;
    use zkv_pq_crypto::mldsa::{Seed, SigningKey, verify};

    #[test]
    fn login_signature_round_trip() {
        let k = SigningKey::from_seed(&Seed::from_bytes([8; 32])).unwrap();
        let challenge = "00".repeat(CHALLENGE_LEN);
        let sig = k
            .sign(zkv_core::domains::ADMIN_LOGIN, challenge.as_bytes())
            .unwrap();
        let req = AdminLoginRequest {
            v: API_VERSION,
            public_key: k.public_key().clone(),
            challenge: challenge.clone(),
            signature: sig,
        };
        let back: AdminLoginRequest =
            serde_json::from_str(&serde_json::to_string(&req).unwrap()).unwrap();
        verify(
            &back.public_key,
            zkv_core::domains::ADMIN_LOGIN,
            back.challenge.as_bytes(),
            &back.signature,
        )
        .unwrap();
        assert!(
            verify(
                &back.public_key,
                zkv_core::domains::MANIFEST,
                back.challenge.as_bytes(),
                &back.signature
            )
            .is_err()
        );
    }
}
