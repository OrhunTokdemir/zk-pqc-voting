// SPDX-License-Identifier: MIT OR Apache-2.0

//! The real suites (X-Wing and ML-KEM-768 with HKDF-SHA256 and AES-256-GCM) end to end, and what happens
//! when anything changes: a flipped bit anywhere, another key, another KEM, another suite, an answer to
//! another request. None of these may decrypt.

use crate::client::encapsulate;
use crate::gateway::GatewayKey;
use crate::padding::{self, encapsulated_request_len, encapsulated_response_len};
use crate::suite::{Aead, Kdf, Kem, SymmetricSuite};
use crate::{Error, response};

const SEED: [u8; 32] = [0x33; 32];

fn request() -> Vec<u8> {
    padding::encode_request("voting", "/v1/ballots", br#"{"v":1,"vote":2}"#).unwrap()
}

#[test]
fn both_kems_round_trip_at_the_padded_sizes() {
    for kem in Kem::ALL {
        let gateway = GatewayKey::derive(kem, &SEED).unwrap();
        assert_eq!(gateway.config().key_id, GatewayKey::key_id_for(kem));
        let req = request();
        let (enc_request, client) =
            encapsulate(gateway.config(), SymmetricSuite::DEFAULT, &req).unwrap();
        assert_eq!(enc_request.len(), encapsulated_request_len(kem, 1));
        assert!(padding::is_valid_request_len(enc_request.len()));

        let (plain, state) = gateway.decapsulate(&enc_request).unwrap();
        assert_eq!(padding::decode_request(&plain).unwrap().path, "/v1/ballots");

        let answer = padding::encode_response(200, Some("application/json"), b"{}").unwrap();
        let enc_answer = state.encapsulate(&answer).unwrap();
        assert_eq!(enc_answer.len(), encapsulated_response_len(1));
        assert!(padding::is_valid_response_len(enc_answer.len()));
        assert_eq!(client.decapsulate(&enc_answer).unwrap(), answer);
    }
}

#[test]
fn keys_depend_on_seed_and_kem_and_seeds_must_be_long_enough() {
    let a = GatewayKey::derive(Kem::XWing, &SEED).unwrap();
    let again = GatewayKey::derive(Kem::XWing, &SEED).unwrap();
    let other = GatewayKey::derive(Kem::XWing, &[0x34; 32]).unwrap();
    assert_eq!(a.config(), again.config(), "derivation is deterministic");
    assert_ne!(a.config().public_key, other.config().public_key);
    assert_eq!(
        GatewayKey::derive(Kem::MlKem768, &[0; 31]).unwrap_err(),
        Error::Crypto
    );
    // Debug output names the key, never its material.
    assert_eq!(format!("{a:?}"), "GatewayKey { key_id: 1, kem: XWing, .. }");
}

#[test]
fn each_request_is_encrypted_afresh() {
    let gateway = GatewayKey::derive(Kem::XWing, &SEED).unwrap();
    let req = request();
    let (one, _) = encapsulate(gateway.config(), SymmetricSuite::DEFAULT, &req).unwrap();
    let (two, _) = encapsulate(gateway.config(), SymmetricSuite::DEFAULT, &req).unwrap();
    assert_eq!(one.len(), two.len());
    assert_ne!(
        one, two,
        "a fresh ephemeral key per request: equal requests are unlinkable"
    );
}

#[test]
fn a_switched_kem_or_another_key_refuses_old_requests() {
    let xwing = GatewayKey::derive(Kem::XWing, &SEED).unwrap();
    let mlkem = GatewayKey::derive(Kem::MlKem768, &SEED).unwrap();
    let (old, _) = encapsulate(xwing.config(), SymmetricSuite::DEFAULT, &request()).unwrap();
    // After the gateway switched to ML-KEM-768, a device still using the X-Wing configuration gets
    // "unknown key" (a clear signal to fetch the new configuration), not a decryption attempt.
    assert_eq!(mlkem.decapsulate(&old).unwrap_err(), Error::UnknownKey);

    // Same KEM and key id, other seed: the header matches but decryption fails.
    let stranger = GatewayKey::derive(Kem::XWing, &[0x77; 32]).unwrap();
    assert_eq!(stranger.decapsulate(&old).unwrap_err(), Error::Decrypt);

    // A suite the key does not accept (AES-128-GCM).
    let aes128 = SymmetricSuite {
        kdf: Kdf::HkdfSha256,
        aead: Aead::Aes128Gcm,
    };
    assert_eq!(
        encapsulate(xwing.config(), aes128, &request()).unwrap_err(),
        Error::Unsupported
    );
    let mut downgraded = old.clone();
    downgraded[5..7].copy_from_slice(&Aead::Aes128Gcm.id().to_be_bytes());
    assert_eq!(
        xwing.decapsulate(&downgraded).unwrap_err(),
        Error::Unsupported
    );
}

#[test]
fn every_flipped_bit_is_refused() {
    let gateway = GatewayKey::derive(Kem::XWing, &SEED).unwrap();
    let (enc_request, _) =
        encapsulate(gateway.config(), SymmetricSuite::DEFAULT, &request()).unwrap();
    let enc_len = Kem::XWing.enc_len();
    let header_and_enc = (response::HEADER_LEN + enc_len) * 8;

    // Every bit of the header and of the encapsulated key, then bits spread through the ciphertext
    // (each decapsulation decrypts 320 KiB, so the ciphertext is sampled, including its tag).
    let total = enc_request.len() * 8;
    let positions = (0..header_and_enc)
        .chain((header_and_enc..total).step_by(4099))
        .chain(total - 128..total);
    let mut tried = 0;
    for bit in positions {
        let mut bad = enc_request.clone();
        bad[bit / 8] ^= 1 << (bit % 8);
        assert!(gateway.decapsulate(&bad).is_err(), "bit {bit} was accepted");
        tried += 1;
    }
    assert!(tried > 9_000);

    // The answer: every bit of the response nonce, the ciphertext sampled, the whole tag.
    let (enc_request, client) =
        encapsulate(gateway.config(), SymmetricSuite::DEFAULT, &request()).unwrap();
    let (_, state) = gateway.decapsulate(&enc_request).unwrap();
    let answer = padding::encode_response(200, None, b"{}").unwrap();
    let enc_answer = state.encapsulate(&answer).unwrap();
    let total = enc_answer.len() * 8;
    let nonce_bits = SymmetricSuite::DEFAULT.response_nonce_len() * 8;
    for bit in (0..nonce_bits)
        .chain((nonce_bits..total).step_by(257))
        .chain(total - 128..total)
    {
        let mut bad = enc_answer.clone();
        bad[bit / 8] ^= 1 << (bit % 8);
        assert!(
            client.clone().decapsulate(&bad).is_err(),
            "answer bit {bit} was accepted"
        );
    }
    assert_eq!(client.decapsulate(&enc_answer).unwrap(), answer);
}

#[test]
fn an_answer_only_opens_for_its_own_request() {
    let gateway = GatewayKey::derive(Kem::MlKem768, &SEED).unwrap();
    let (req_a, client_a) =
        encapsulate(gateway.config(), SymmetricSuite::DEFAULT, &request()).unwrap();
    let (req_b, client_b) =
        encapsulate(gateway.config(), SymmetricSuite::DEFAULT, &request()).unwrap();
    let (_, state_a) = gateway.decapsulate(&req_a).unwrap();
    let (_, state_b) = gateway.decapsulate(&req_b).unwrap();
    let answer = padding::encode_response(200, None, b"{}").unwrap();
    let to_a = state_a.encapsulate(&answer).unwrap();
    let to_b = state_b.encapsulate(&answer).unwrap();
    // Swapped answers do not decrypt: a relay cannot hand one voter another voter's receipt.
    assert_eq!(client_a.decapsulate(&to_b).unwrap_err(), Error::Decrypt);
    assert_eq!(client_b.decapsulate(&to_a).unwrap_err(), Error::Decrypt);
    // Too short to hold a nonce and a tag.
    let (req_c, client_c) =
        encapsulate(gateway.config(), SymmetricSuite::DEFAULT, &request()).unwrap();
    let _ = gateway.decapsulate(&req_c).unwrap();
    assert_eq!(
        client_c.decapsulate(&[0; 47]).unwrap_err(),
        Error::Malformed
    );
}

#[test]
fn truncated_requests_are_refused() {
    let gateway = GatewayKey::derive(Kem::XWing, &SEED).unwrap();
    let (enc_request, _) =
        encapsulate(gateway.config(), SymmetricSuite::DEFAULT, &request()).unwrap();
    for n in [0, 6, 7, 7 + 1119, 7 + 1120, 7 + 1120 + 15] {
        assert!(
            gateway.decapsulate(&enc_request[..n]).is_err(),
            "length {n}"
        );
    }
    assert_eq!(
        gateway
            .decapsulate(&enc_request[..enc_request.len() - 1])
            .unwrap_err(),
        Error::Decrypt
    );
}
