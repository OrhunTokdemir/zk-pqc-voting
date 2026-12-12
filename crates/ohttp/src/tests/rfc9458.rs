// SPDX-License-Identifier: MIT OR Apache-2.0

//! RFC 9458 Appendix A, "Complete Example of a Request and Response": every value the RFC prints is
//! reproduced byte for byte. The example uses DHKEM(X25519) and AES-128-GCM (test-only suites here); the
//! framing it checks (header, `info`, export, response key, response encryption) is the same code that
//! runs with X-Wing and AES-256-GCM.
//!
//! The client's encapsulation cannot be replayed byte for byte through `hpke-rs`'s public interface: the
//! RFC gives the ephemeral secret key itself, while `hpke-rs` derives it from random bytes. The client side
//! is checked through its `info` string here, and end to end against the RFC author's implementation in
//! `interop.rs`.

use super::unhex;
use crate::config::KeyConfig;
use crate::gateway::GatewayKey;
use crate::response;
use crate::suite::{Aead, Kdf, Kem, SymmetricSuite};

const SECRET_KEY: &str = "3c168975674b2fa8e465970b79c8dcf09f1c741626480bd4c6162fc5b6a98e1a";
const KEY_CONFIG: &str = "01002031e1f05a740102115220e9af918f738674aec95f54db6e04eb705aae8e
                          79815500080001000100010003";
const REQUEST: &str = "00034745540568747470730b6578616d706c652e636f6d012f";
const INFO: &str = "6d6573736167652f626874747020726571756573740001002000010001";
const ENC_REQUEST: &str = "010020000100014b28f881333e7c164ffc499ad9796f877f4e1051ee6d31bad1
                           9dec96c208b4726374e469135906992e1268c594d2a10c695d858c40a026e796
                           5e7d86b83dd440b2c0185204b4d63525";
const RESPONSE: &str = "0140c8";
const EXPORTED_SECRET: &str = "62d87a6ba569ee81014c2641f52bea36";
const RESPONSE_NONCE: &str = "c789e7151fcba46158ca84b04464910d";
const AEAD_KEY: &str = "5d0172a080e428b16d298c4ea0db620d";
const AEAD_NONCE: &str = "f6bf1aeb88d6df87007fa263";
const ENC_RESPONSE: &str = "c789e7151fcba46158ca84b04464910d86f9013e404feea014e7be4a441f234f
                            857fbd";

const AES_128: SymmetricSuite = SymmetricSuite {
    kdf: Kdf::HkdfSha256,
    aead: Aead::Aes128Gcm,
};

#[test]
fn key_configuration_decodes_and_encodes_identically() {
    let bytes = unhex(KEY_CONFIG);
    let config = KeyConfig::decode(&bytes).unwrap();
    assert_eq!(config.key_id, 1);
    assert_eq!(config.kem, Kem::X25519);
    assert_eq!(
        config.suites,
        vec![
            AES_128,
            SymmetricSuite {
                kdf: Kdf::HkdfSha256,
                aead: Aead::ChaCha20Poly1305
            }
        ]
    );
    assert_eq!(config.encode(), bytes);
}

#[test]
fn client_info_string_matches() {
    let header = response::header(1, Kem::X25519, AES_128);
    assert_eq!(response::request_info(&header), unhex(INFO));
    // The header is the first seven bytes of the encapsulated request.
    assert_eq!(header.as_slice(), &unhex(ENC_REQUEST)[..7]);
}

#[test]
fn gateway_decrypts_the_request_and_answers_byte_for_byte() {
    let config = KeyConfig::decode(&unhex(KEY_CONFIG)).unwrap();
    let gateway = GatewayKey::from_parts(config, unhex(SECRET_KEY));

    let (request, state) = gateway.decapsulate(&unhex(ENC_REQUEST)).unwrap();
    assert_eq!(
        request,
        unhex(REQUEST),
        "GET https://example.com/ in binary HTTP"
    );
    assert_eq!(state.secret.as_slice(), unhex(EXPORTED_SECRET).as_slice());

    // The intermediate values of the response key (RFC 9458 §4.4).
    let (key, nonce) = response::response_key(
        state.suite,
        &state.secret,
        &state.enc,
        &unhex(RESPONSE_NONCE),
    )
    .unwrap();
    assert_eq!(key.as_slice(), unhex(AEAD_KEY).as_slice());
    assert_eq!(nonce, unhex(AEAD_NONCE));

    let answer = state
        .encapsulate_with_nonce(&unhex(RESPONSE), &unhex(RESPONSE_NONCE))
        .unwrap();
    assert_eq!(answer, unhex(ENC_RESPONSE));
}
