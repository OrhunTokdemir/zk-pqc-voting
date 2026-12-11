// SPDX-License-Identifier: MIT OR Apache-2.0

//! e-Devlet mock (phase 4). Login and registration use a session cookie; the permit endpoint takes
//! no identity and is reached through the relay.

use core::fmt;

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};
use zkv_core::statement::{EligibilityRoot, Permit, RegistrationAck, Signed};
use zkv_core::{Commitment, ElectionId, EligibilityLeaf, RegistrationKey};

use crate::ProofBytes;

/// A password in a request body: zeroized on drop, never printed.
#[derive(Clone, Zeroize, ZeroizeOnDrop, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Password(String);

impl Password {
    pub fn new(s: String) -> Self {
        Self(s)
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(..)")
    }
}

/// `POST /v1/session`. Only `TEST-` identities exist in the mock. Success sets the session cookie.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoginRequest {
    pub v: u16,
    pub identity: String,
    pub password: Password,
}

/// `POST /v1/registration` (session): register K; a new K replaces the old one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterRequest {
    pub v: u16,
    pub registration_key: RegistrationKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterResponse {
    pub v: u16,
    pub acknowledgement: Signed<RegistrationAck>,
    /// K's short fingerprint, for the voter to compare with the device.
    pub fingerprint: String,
}

/// `GET /v1/elections/{election_id}/eligibility`: the published tree, after the cutoff.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EligibilityTree {
    pub v: u16,
    pub root: Signed<EligibilityRoot>,
    /// Sorted, without padding.
    pub leaves: Vec<EligibilityLeaf>,
}

/// `POST /v1/permits` (no identity, through the relay): the eligibility proof for C_e.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermitRequest {
    pub v: u16,
    pub election_id: ElectionId,
    pub commitment: Commitment,
    pub proof: ProofBytes,
}

/// The same C_e always gets the same permit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermitResponse {
    pub v: u16,
    pub permit: Signed<Permit>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::API_VERSION;

    #[test]
    fn password_is_not_printed() {
        let r = LoginRequest {
            v: API_VERSION,
            identity: "TEST-0001".into(),
            password: Password::new("hunter2-but-longer".into()),
        };
        let dbg = format!("{r:?}");
        assert!(!dbg.contains("hunter2"));
        let json = serde_json::to_string(&r).unwrap();
        let back: LoginRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(back.password.expose(), "hunter2-but-longer");
    }
}
