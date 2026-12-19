// SPDX-License-Identifier: MIT OR Apache-2.0

//! The public records for the browser tests of the verifier's page (`apps/verifier-web/browser/`): the
//! election in memory of `tests/common` behind real HTTP on loopback, as an Arweave gateway and an Ethereum
//! node that a page of another origin may read. There is no service of an election behind it. Public test
//! keys only.
//!
//! Prints one JSON line (addresses, the administration's key, the election, one counted ballot and its
//! receipt, and the same for a BabyBear⁸ election under `wide`), then serves until its standard input ends, so
//! it never outlives the test that started it. `POST <control>/records` with one of [`SCENARIOS`] as its body
//! changes what is published.

#[path = "../tests/common/mod.rs"]
mod common;

use std::io::Read as _;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{Method, Response, Uri, header};
use common::{Net, WideWorld, World, key, list};
use futures_util::FutureExt as _;
use serde_json::json;
use tokio::net::TcpListener;
use zk_pqc_voting_verify::Transport as _;
use zk_pqc_voting_verify::arweave::owner_address;
use zkv_api::publication::{Kind, Part};
use zkv_core::manifest::SolanaAddress;
use zkv_core::statement::{Receipt, Signed};

/// Voters of the election, each with one counted ballot.
const VOTERS: u8 = 5;

const SCENARIOS: [&str; 9] = [
    // Everything as published by an honest election.
    "honest",
    // An honest election of the BabyBear⁸ profile: no aggregate proof, its result stands on the recount.
    "babybear8",
    // The same, with one ballot proof that does not hold what its digest says.
    "babybear8-broken-proof",
    // The same, and somebody else's records with the same tags.
    "flooded",
    // Only somebody else's records.
    "foreign",
    // The published list is not the one the administration signed.
    "changed-list",
    // One ballot proof does not hold what its digest says.
    "broken-proof",
    // An election that is consistent in itself, but without the ballot of the receipt.
    "left-out",
    // The Ethereum node does not answer.
    "node-down",
];

#[derive(Clone, Copy)]
enum Service {
    Gateway,
    Node,
    Control,
}

type App = (Service, Arc<Mutex<Net>>);

/// An attacker's manifest with the election's id, and an empty ballot list.
fn flood(net: &mut Net, w: &World) {
    let other = SolanaAddress([9; 32]);
    let owner = owner_address(&other);
    let mut manifest = w.manifest.clone();
    manifest.arweave.publisher = other;
    manifest.keys.admin = key(9).public_key().clone();
    let manifest = manifest.sign(&key(9)).unwrap();
    let manifest = manifest.to_canonical_bytes().unwrap();
    net.post(&owner, Kind::Manifest, Part::Only, manifest);
    let empty = list(w.id(), &[]).to_bytes();
    net.post(&owner, Kind::BallotList, Part::Only, empty);
}

/// The BabyBear⁸ election, proven once: its ids are fixed, and its proofs take a while in a debug build.
fn wide() -> &'static WideWorld {
    static WIDE: OnceLock<WideWorld> = OnceLock::new();
    WIDE.get_or_init(|| WideWorld::new(VOTERS))
}

fn publish(scenario: &str) -> Option<Net> {
    match scenario {
        "babybear8" => return Some(wide().net()),
        "babybear8-broken-proof" => {
            let mut net = wide().net();
            net.corrupt_chunk(Kind::BallotProof);
            return Some(net);
        }
        _ => {}
    }
    let mut w = World::new(VOTERS, 1);
    let mut net = w.net();
    match scenario {
        "honest" => {}
        "flooded" => flood(&mut net, &w),
        "foreign" => {
            net = Net::new(w.id());
            flood(&mut net, &w);
        }
        "changed-list" => {
            let shorter = list(w.id(), &w.ballots[1..]).to_bytes();
            net.replace(Kind::BallotList, Part::Only, shorter);
        }
        "broken-proof" => net.corrupt_chunk(Kind::BallotProof),
        "left-out" => {
            w.ballots.remove(0);
            w.list = list(w.id(), &w.ballots);
            w.count();
            net = w.net();
        }
        "node-down" => net.node_down = true,
        _ => return None,
    }
    Some(net)
}

fn lock(net: &Mutex<Net>) -> MutexGuard<'_, Net> {
    net.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn serve(
    State((service, net)): State<App>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response<Body> {
    // Public data: any page may read it, as from the real gateways and nodes.
    let respond = |status: u16, body: Vec<u8>| {
        Response::builder()
            .status(status)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "content-type")
            .body(Body::from(body))
            .unwrap()
    };
    let text = std::str::from_utf8(&body).unwrap_or_default();
    // The records are in memory: their futures are ready at once, and the lock is not held over a wait.
    let answer = match (service, method.as_str(), uri.path()) {
        (_, "OPTIONS", _) => return respond(204, Vec::new()),
        (Service::Gateway, "POST", "/graphql") => lock(&net).graphql(text).now_or_never(),
        (Service::Gateway, "GET", path) => lock(&net).item(&path[1..]).now_or_never(),
        (Service::Node, "POST", "/") => lock(&net).rpc(text).now_or_never(),
        (Service::Control, "POST", "/records") => {
            return match publish(text) {
                Some(records) => {
                    *lock(&net) = records;
                    respond(200, b"{}".to_vec())
                }
                // A misspelt scenario must not make a test pass by testing nothing.
                None => respond(400, format!("one of {SCENARIOS:?}").into_bytes()),
            };
        }
        _ => None,
    };
    match answer {
        Some(Ok(bytes)) => respond(200, bytes),
        _ => respond(404, Vec::new()),
    }
}

#[tokio::main]
async fn main() {
    let w = World::new(VOTERS, 1);
    let net = Arc::new(Mutex::new(w.net()));
    let mut addresses = serde_json::Map::new();
    for (name, service) in [
        ("gateway", Service::Gateway),
        ("node", Service::Node),
        ("control", Service::Control),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        addresses.insert(name.into(), origin.into());
        let app = Router::new()
            .fallback(serve)
            .with_state((service, net.clone()));
        tokio::spawn(async move { axum::serve(listener, app).await });
    }
    // The ballot that "left-out" leaves out; `other` is a receipt the server signed for another vote.
    let mine = &w.ballots[0];
    let receipt = |vote| Signed::sign(Receipt::new(w.id(), mine.nullifier, vote), &key(3)).unwrap();
    let other = zkv_core::Vote((mine.vote.0 + 1) % w.manifest.choice_count());
    let wide = wide();
    let wide_receipt: serde_json::Value = {
        // `secrets` are in voter order, `ballots` in N_e order: the receipt of the first listed ballot.
        let first = &wide.ballots[0];
        let voter = wide
            .secrets
            .iter()
            .position(|s| s.nullifier_wide(&wide.id()) == first.nullifier)
            .unwrap();
        serde_json::from_slice(&wide.receipt(voter, first.vote)).unwrap()
    };
    println!(
        "{}",
        json!({
            "adminKey": key(2).public_key().to_base64(),
            "addresses": addresses,
            "election": w.id().to_hex(),
            "candidates": w.manifest.candidates.iter().map(|c| &c.name).collect::<Vec<_>>(),
            "tally": w.packet.result.statement.tally,
            "ballots": w.ballots.iter().map(|b| b.nullifier.0.to_hex()).collect::<Vec<_>>(),
            "vote": mine.vote,
            "receipt": receipt(mine.vote),
            "otherReceipt": receipt(other),
            "otherVote": other,
            "wide": {
                "election": wide.id().to_hex(),
                "tally": wide.packet.result.statement.tally,
                "ballots": wide.ballots.iter().map(|b| b.nullifier.0.to_hex()).collect::<Vec<_>>(),
                "vote": wide.ballots[0].vote,
                "receipt": wide_receipt,
            },
        })
    );
    // Ends with the test process: its end of the pipe closes.
    tokio::task::spawn_blocking(|| std::io::stdin().read_to_end(&mut Vec::new()))
        .await
        .unwrap()
        .unwrap();
}
