// SPDX-License-Identifier: MIT OR Apache-2.0

//! A device's OHTTP round trip against running services, for a smoke test in development:
//!
//! ```text
//! voting-server, edevlet-mock, ohttp-gateway, relay-mock running (APP_ENV=dev)
//! cargo run -p zk-pqc-voting-relay-mock --example ohttp_smoke
//! ```
//!
//! Fetches the key configuration through the relay (`RELAY_PORT`), checks the administration's
//! signature as the voter application will, then sends a ballot status query to the voting server and
//! an empty permit request to e-Devlet through the relay and gateway. Both are refused by the targets
//! (unknown election, malformed body): the point is that the answers come back encrypted, at the fixed
//! size, from the real services. Prints statuses and sizes only.

use std::time::Duration;

use zk_pqc_voting_relay_mock::relay::gateway_body_limit;
use zk_pqc_voting_relay_mock::settings::{admin_key, now};
use zkv_api::ohttp::{OhttpKeysResponse, verify_ohttp_keys};
use zkv_net::client::{Client, Endpoint};
use zkv_ohttp::padding;
use zkv_ohttp::{REQUEST_MEDIA_TYPE, SymmetricSuite, encapsulate};

#[tokio::main]
async fn main() -> Result<(), String> {
    let root = std::env::current_dir().map_err(|_| "no working directory")?;
    let config = zkv_config::load(&root).map_err(|e| e.message().to_owned())?;
    let port = config
        .port("RELAY_PORT")
        .map_err(|e| e.message().to_owned())?;
    let relay = Client::new(
        Endpoint::parse(&format!("http://127.0.0.1:{port}")).map_err(|e| e.to_string())?,
        None,
        Duration::from_secs(30),
        gateway_body_limit(),
    )
    .map_err(|e| e.to_string())?;

    let (status, body) = relay
        .get("/v1/ohttp-keys")
        .await
        .map_err(|e| e.to_string())?;
    let keys: OhttpKeysResponse = serde_json::from_slice(&body)
        .map_err(|_| format!("key configuration: HTTP {status}, not JSON"))?;
    let key = verify_ohttp_keys(&keys, &admin_key(&config)?, now())
        .map_err(|e| format!("key configuration: {e}"))?;
    println!(
        "key configuration: signature valid, KEM {}, key id {}",
        key.kem.name(),
        key.key_id
    );

    let election = "00".repeat(28);
    let requests = [
        (
            "voting",
            "/v1/ballots/status",
            format!(
                r#"{{"v":1,"election_id":"{election}","nullifier":"{}"}}"#,
                "00".repeat(32)
            ),
        ),
        ("edevlet", "/v1/permits", "{}".to_owned()),
    ];
    for (authority, path, json) in requests {
        let padded =
            padding::encode_request(authority, path, json.as_bytes()).map_err(|e| e.to_string())?;
        let (enc_request, state) =
            encapsulate(&key, SymmetricSuite::DEFAULT, &padded).map_err(|e| e.to_string())?;
        let sent = enc_request.len();
        let reply = relay
            .post("/v1/ohttp", REQUEST_MEDIA_TYPE, enc_request.into())
            .await
            .map_err(|e| e.to_string())?;
        if !reply.status.is_success() {
            return Err(format!(
                "{authority}{path}: relay answered HTTP {}",
                reply.status
            ));
        }
        let answer = state
            .decapsulate(&reply.body)
            .and_then(|plain| padding::decode_response(&plain))
            .map_err(|e| e.to_string())?;
        println!(
            "{authority}{path}: sent {sent} B, got {} B; inner status {}",
            reply.body.len(),
            answer.status
        );
    }
    Ok(())
}
