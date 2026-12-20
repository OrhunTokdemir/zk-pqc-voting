// SPDX-License-Identifier: MIT OR Apache-2.0

//! Wallets and fingerprints: what the node tells is shown, what it cannot tell is absent, and no answer
//! holds a private key, a seed, a wallet file's field or a node's address, whose path can be an API key.

mod common;

use axum::http::StatusCode;
use common::{Answer, Harness, INSTITUTION, NODE_KEY, Options, START, key};
use serde_json::json;
use zkv_api::admin::{KeyFingerprints, WalletsResponse};
use zkv_api::ohttp::OhttpKeysResponse;
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_pq_crypto::hash::sha256;

const WALLETS: &str = "/v1/admin/wallets";

/// Fails if the answer holds anything that is secret or could be.
fn assert_public(h: &Harness, a: &Answer) {
    let text = a.text();
    let lower = text.to_lowercase();
    for word in [
        "private", "secret", "seed", "mnemonic", "keystore", "rpc", "http:", "https:", "api-key",
        "api_key", "\"d\"", "\"p\"", "\"q\"", "\"dp\"", "\"dq\"", "\"qi\"", "\"kty\"",
    ] {
        assert!(!lower.contains(word), "{word} in {text}");
    }
    for address in [NODE_KEY, h.node_address()] {
        assert!(!text.contains(address), "a node's address in {text}");
    }
    // Anvil's public test key #0, which belongs to the address shown: without and with 0x.
    assert!(!lower.contains("ac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80"));
    // 64 hex digits appear only as transaction hashes (0x…) and fingerprints.
    for part in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        let long_hex = part.len() == 64 && part.bytes().all(|b| b.is_ascii_hexdigit());
        assert!(!long_hex, "64 hex digits without 0x: {part}");
    }
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn balances_come_from_the_nodes_and_warn_when_low() {
    let h = Harness::with(Options {
        eth_profile: EthProfile::Sepolia,
        arweave_profile: ArweaveProfile::TurboDev,
    })
    .await;
    h.prepare_network().await;
    sqlx::query("UPDATE wallets SET credit = 1999999999999 WHERE chain = 'solana'")
        .execute(&h.db.pool)
        .await
        .unwrap();
    h.rpc_answers("eth_chainId", json!("0xaa36a7"));
    h.rpc_answers("eth_gasPrice", json!("0x3b9aca00"));
    h.rpc_answers("eth_getBalance", json!("0xde0b6b3a763ffff")); // 1 ETH − 1 wei
    h.rpc_answers("eth_getTransactionCount", json!("0x2a"));
    h.rpc_answers("eth_blockNumber", json!("0x10"));
    h.rpc_answers("eth_getLogs", json!([]));
    h.rpc_answers(
        "getBalance",
        json!({"context": {"slot": 1}, "value": 600_000_000u64}),
    );

    let s = h.session().await;
    let a = h.get(WALLETS, Some(&s)).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    assert_public(&h, &a);
    let w: WalletsResponse = a.json();
    assert_eq!((w.read_at, w.contracts.len()), (START, 3));
    assert_eq!(w.gas_price.as_deref(), Some("1000000000"));
    let eth = w.wallets.iter().find(|x| x.chain == "ethereum").unwrap();
    assert_eq!(eth.address, INSTITUTION);
    assert_eq!(
        (eth.balance.as_deref(), eth.nonce, eth.low),
        (Some("999999999999999999"), Some(42), true)
    );
    // Enough SOL, but the Turbo credit is below its level.
    let sol = w.wallets.iter().find(|x| x.chain == "solana").unwrap();
    assert_eq!(
        (sol.balance.as_deref(), sol.credit.as_deref(), sol.low),
        (Some("600000000"), Some("1999999999999"), true)
    );
    // The same balances as metrics, in whole units; no address is a label (docs/METRICS.md).
    let scrape = zkv_metrics::global().render();
    assert!(
        scrape.contains(
            "wallet_balance{chain=\"solana\",profile=\"turbo-dev\",role=\"arweave_writer\"} 0.6\n"
        ),
        "{scrape}"
    );
    assert!(
        scrape.contains(
            "wallet_balance{chain=\"ethereum\",profile=\"sepolia\",role=\"chain_writer\"} "
        )
    );
    assert!(!scrape.contains(INSTITUTION) && !scrape.contains(&sol.address));
    zkv_metrics::check_private(&scrape).unwrap();

    // A second look within 30 s asks no node.
    let asked = h.asked.lock().unwrap().len();
    assert!(asked > 0);
    assert_eq!(h.get(WALLETS, Some(&s)).await.json::<WalletsResponse>(), w);
    assert_eq!(h.asked.lock().unwrap().len(), asked);
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn a_failing_node_leaves_gaps_and_no_error_text() {
    let h = Harness::with(Options {
        eth_profile: EthProfile::Sepolia,
        arweave_profile: ArweaveProfile::TurboDev,
    })
    .await;
    h.prepare_network().await;
    // Errors that repeat the address they were sent to, as providers' do.
    let echo = format!("unauthorized: http://{}/{NODE_KEY}", h.node_address());
    for method in ["eth_chainId", "getBalance"] {
        h.node_answers(
            &format!("/{NODE_KEY} {method}"),
            StatusCode::UNAUTHORIZED,
            echo.clone(),
        );
    }
    let s = h.session().await;
    let a = h.get(WALLETS, Some(&s)).await;
    assert_eq!(a.status, StatusCode::OK, "{}", a.text());
    assert_public(&h, &a);
    let w: WalletsResponse = a.json();
    assert_eq!((w.gas_price, w.transactions.len()), (None, 0));
    assert_eq!(w.wallets.len(), 2);
    assert!(w.wallets.iter().all(|x| x.balance.is_none() && !x.low));
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn an_arweave_account_is_read_at_the_gateway() {
    let h = Harness::new().await;
    let address = "A".repeat(43);
    for (role, address) in [("arweave_writer", address.as_str()), ("odd", "../../etc")] {
        zkv_db::wallets::report(&h.db.pool, role, "arweave", "arlocal", address)
            .await
            .unwrap();
    }
    h.node_answers(
        &format!("/wallet/{address}/balance"),
        StatusCode::OK,
        "1500000000000",
    );
    let s = h.session().await;
    let w: WalletsResponse = h.get(WALLETS, Some(&s)).await.json();
    let balance = |role: &str| {
        let found = w.wallets.iter().find(|x| x.role == role).unwrap();
        found.balance.clone()
    };
    assert_eq!(balance("arweave_writer").as_deref(), Some("1500000000000"));
    // An address that is none is never put into a path.
    assert_eq!(balance("odd"), None);
    assert!(!h.asked.lock().unwrap().iter().any(|q| q.contains("etc")));
    h.cleanup().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: make test-db"]
async fn fingerprints_of_the_three_keys_and_the_signed_gateway_key() {
    use zkv_core::statement::{KeyConfigBytes, OhttpKeys, Signed};
    let h = Harness::new().await;
    let s = h.session().await;
    let print = |b: u8| hex::encode(sha256(key(b).public_key().as_bytes()));

    let answer = h.get("/v1/admin/keys", Some(&s)).await;
    let keys: KeyFingerprints = answer.json();
    assert_eq!(
        [keys.e_devlet, keys.admin, keys.server],
        [print(1), print(2), print(3)]
    );
    assert_eq!(keys.ohttp, None, "no gateway");
    for b in 1..=3 {
        assert!(!answer.text().contains(&hex::encode([b; 32])), "a seed");
    }

    // The gateway's configuration is shown only with the administration's signature.
    let configs = vec![1u8, 2, 3, 4];
    for (signer, shown) in [(9u8, false), (2, true)] {
        let signed = Signed::sign(
            OhttpKeys {
                key_configs: KeyConfigBytes(configs.clone()),
                not_after: START + 1,
            },
            &key(signer),
        )
        .unwrap();
        let body = serde_json::to_string(&OhttpKeysResponse {
            v: zkv_api::API_VERSION,
            signed,
        })
        .unwrap();
        h.node_answers("/v1/ohttp-keys", StatusCode::OK, body);
        let keys: KeyFingerprints = h.get("/v1/admin/keys", Some(&s)).await.json();
        assert_eq!(
            keys.ohttp.map(|o| o.sha256),
            shown.then(|| hex::encode(sha256(&configs)))
        );
    }
    h.cleanup().await;
}
