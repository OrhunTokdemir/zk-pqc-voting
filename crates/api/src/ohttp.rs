// SPDX-License-Identifier: MIT OR Apache-2.0

//! The OHTTP gateway's key configuration as the relay serves it (`GET /v1/ohttp-keys`), and the device's
//! check of it (docs/decisions.md, "Faz 6", "Ağ geçidi anahtar yapılandırması").
//!
//! The configuration is fetched through the relay, which must not be trusted with it: a relay that could
//! swap the gateway's key for its own would read every request. So the administration signs it with
//! ML-DSA, and a device uses a key only after [`verify_ohttp_keys`] accepted it with the administration's
//! public key (built into the voter application).

use serde::{Deserialize, Serialize};
use zkv_core::statement::{OhttpKeys, Signed};

/// Body of `GET /v1/ohttp-keys`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OhttpKeysResponse {
    pub v: u16,
    pub signed: Signed<OhttpKeys>,
}

/// The device's check: the administration signed the configuration, it has not expired at `now` (Unix
/// seconds), and it holds exactly one key, which accepts the project's suite (HKDF-SHA256 with
/// AES-256-GCM). Returns that key's configuration, ready for `zkv_ohttp::encapsulate`.
///
/// One key at a time is the published rule (docs/decisions.md, "Faz 6", "KEM"): a configuration listing
/// two KEMs would let whoever picks between them choose the weaker one for a given device.
#[cfg(any(feature = "aws-lc", feature = "libcrux"))]
pub fn verify_ohttp_keys(
    response: &OhttpKeysResponse,
    admin_key: &zkv_pq_crypto::mldsa::PublicKey,
    now: u64,
) -> Result<zkv_ohttp::KeyConfig, crate::ClientCheckError> {
    use crate::ClientCheckError;

    let keys = response
        .signed
        .verify(admin_key)
        .map_err(|_| ClientCheckError::BadSignature)?;
    if now > keys.not_after {
        return Err(ClientCheckError::Expired);
    }
    let mut configs =
        zkv_ohttp::decode_list(&keys.key_configs.0).map_err(|_| ClientCheckError::WrongValue)?;
    match configs.pop() {
        Some(config)
            if configs.is_empty() && config.supports(zkv_ohttp::SymmetricSuite::DEFAULT) =>
        {
            Ok(config)
        }
        _ => Err(ClientCheckError::WrongValue),
    }
}

#[cfg(all(test, feature = "aws-lc"))]
mod tests {
    use super::*;
    use crate::{API_VERSION, ClientCheckError};
    use zkv_core::statement::KeyConfigBytes;
    use zkv_ohttp::{GatewayKey, Kem, encode_list};
    use zkv_pq_crypto::mldsa::{Seed, SigningKey};

    const NOW: u64 = 1_800_000_000;

    fn signed(admin: &SigningKey, list: Vec<u8>, not_after: u64) -> OhttpKeysResponse {
        OhttpKeysResponse {
            v: API_VERSION,
            signed: Signed::sign(
                OhttpKeys {
                    key_configs: KeyConfigBytes(list),
                    not_after,
                },
                admin,
            )
            .unwrap(),
        }
    }

    #[test]
    fn devices_accept_only_a_signed_current_single_key() {
        let admin = SigningKey::from_seed(&Seed::from_bytes([1; 32])).unwrap();
        let xwing = GatewayKey::derive(Kem::XWing, &[9; 32]).unwrap();
        let mlkem = GatewayKey::derive(Kem::MlKem768, &[9; 32]).unwrap();
        let one = encode_list(&[xwing.config().clone()]);

        // Accepted, also after a JSON round trip (what the device actually receives).
        let ok = signed(&admin, one.clone(), NOW);
        let json = serde_json::to_string(&ok).unwrap();
        let back: OhttpKeysResponse = serde_json::from_str(&json).unwrap();
        assert_eq!(
            verify_ohttp_keys(&back, admin.public_key(), NOW).unwrap(),
            *xwing.config()
        );
        // ML-KEM-768 alone is accepted too.
        let pure = signed(&admin, encode_list(&[mlkem.config().clone()]), NOW);
        assert_eq!(
            verify_ohttp_keys(&pure, admin.public_key(), NOW)
                .unwrap()
                .kem,
            Kem::MlKem768
        );

        // Expired one second after `not_after`.
        assert_eq!(
            verify_ohttp_keys(&ok, admin.public_key(), NOW + 1),
            Err(ClientCheckError::Expired)
        );
        // Signed by someone else (e.g. a relay that generated its own gateway key).
        let other = SigningKey::from_seed(&Seed::from_bytes([2; 32])).unwrap();
        assert_eq!(
            verify_ohttp_keys(&signed(&other, one.clone(), NOW), admin.public_key(), NOW),
            Err(ClientCheckError::BadSignature)
        );
        // A key swapped after signing.
        let mut swapped = ok.clone();
        swapped.signed.statement.key_configs =
            KeyConfigBytes(encode_list(&[mlkem.config().clone()]));
        assert_eq!(
            verify_ohttp_keys(&swapped, admin.public_key(), NOW),
            Err(ClientCheckError::BadSignature)
        );
        // Two keys, or bytes that are no configuration, even when signed.
        let mut two = xwing.config().clone();
        two.key_id = 9;
        let both = encode_list(&[xwing.config().clone(), two]);
        assert_eq!(
            verify_ohttp_keys(&signed(&admin, both, NOW), admin.public_key(), NOW),
            Err(ClientCheckError::WrongValue)
        );
        assert_eq!(
            verify_ohttp_keys(&signed(&admin, vec![1, 2, 3], NOW), admin.public_key(), NOW),
            Err(ClientCheckError::WrongValue)
        );
        // Unknown fields are refused.
        let mut extra = serde_json::to_value(&ok).unwrap();
        extra["relay"] = serde_json::json!("x");
        assert!(serde_json::from_value::<OhttpKeysResponse>(extra).is_err());
    }
}
