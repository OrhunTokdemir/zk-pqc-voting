// SPDX-License-Identifier: MIT OR Apache-2.0

//! Cross-test with the `ohttp` crate (RFC 9458's author; docs/decisions.md, "Faz 6", S6.1). Its X-Wing is
//! RustCrypto's `x-wing` and `ml-kem`, written independently of libcrux, so agreement here checks both our
//! framing and libcrux's X-Wing against a second implementation (the same two-implementations rule as
//! for ML-DSA). That crate pairs X-Wing only with AES-128-GCM or ChaCha20-Poly1305, so these tests use
//! AES-128-GCM; AES-256-GCM is the only difference from the real suite.

use ohttp::hpke::{Aead as TheirAead, Kdf as TheirKdf, Kem as TheirKem};
use ohttp::{ClientRequest, KeyConfig as TheirKeyConfig, Server, SymmetricSuite as TheirSuite};

use crate::client::encapsulate;
use crate::config::KeyConfig;
use crate::gateway::GatewayKey;
use crate::padding;
use crate::suite::{Aead, Kdf, Kem, SymmetricSuite};

const AES_128: SymmetricSuite = SymmetricSuite {
    kdf: Kdf::HkdfSha256,
    aead: Aead::Aes128Gcm,
};
const SEED: [u8; 32] = [0x5a; 32];

fn their_config(seed: &[u8]) -> TheirKeyConfig {
    TheirKeyConfig::derive(
        GatewayKey::key_id_for(Kem::XWing),
        TheirKem::XWing,
        vec![TheirSuite::new(TheirKdf::HkdfSha256, TheirAead::Aes128Gcm)],
        seed,
    )
    .unwrap()
}

#[test]
fn both_derive_the_same_xwing_key_from_a_seed() {
    let ours = GatewayKey::derive_with_suites(Kem::XWing, &SEED, vec![AES_128]).unwrap();
    let theirs = their_config(&SEED);
    // Same key id, KEM, public key and suites: HPKE DeriveKeyPair for X-Wing agrees.
    assert_eq!(ours.config().encode(), theirs.encode().unwrap());
}

#[test]
fn their_client_reaches_our_gateway() {
    let ours = GatewayKey::derive_with_suites(Kem::XWing, &SEED, vec![AES_128]).unwrap();
    let request = padding::encode_request("voting", "/v1/ballots/status", br#"{"v":1}"#).unwrap();

    let client = ClientRequest::from_encoded_config(&ours.config().encode()).unwrap();
    let (enc_request, their_response) = client.encapsulate(&request).unwrap();
    let (plain, state) = ours.decapsulate(&enc_request).unwrap();
    assert_eq!(plain, request);

    let answer = padding::encode_response(200, Some("application/json"), b"{}").unwrap();
    let enc_answer = state.encapsulate(&answer).unwrap();
    assert_eq!(their_response.decapsulate(&enc_answer).unwrap(), answer);
}

#[test]
fn our_client_reaches_their_gateway() {
    let server = Server::new(their_config(&SEED)).unwrap();
    let config = KeyConfig::decode(&server.config().encode().unwrap()).unwrap();
    let request = padding::encode_request("edevlet", "/v1/permits", br#"{"v":1}"#).unwrap();

    let (enc_request, our_response) = encapsulate(&config, AES_128, &request).unwrap();
    let (plain, their_state) = server.decapsulate(&enc_request).unwrap();
    assert_eq!(plain, request);

    let answer = padding::encode_response(201, Some("application/json"), b"{}").unwrap();
    let enc_answer = their_state.encapsulate(&answer).unwrap();
    assert_eq!(our_response.decapsulate(&enc_answer).unwrap(), answer);
}
