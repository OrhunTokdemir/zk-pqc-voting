// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reading an election's items back from ArLocal, with the independent verifier's reader (`crates/verify`):
//! every index of the manifest's publisher is found by owner and tags, its chunks fetched and joined, every
//! SHA-256 checked. Stricter than the verifier in one point: an item published twice is an error here, since
//! the writer never uploads an item again.

use std::collections::BTreeMap;

use zkv_api::publication::{Kind, Part};
use zkv_core::ElectionId;
use zkv_net::client::Client;
use zkv_verify::Transport;
use zkv_verify::arweave::Archive;

/// A logical item: its kind and which one of that kind.
pub type ItemKey = (Kind, Part);

/// ArLocal as the verifier's gateway. There is no Ethereum node behind it.
struct ArLocal<'a>(&'a Client);

impl Transport for ArLocal<'_> {
    async fn graphql(&self, body: &str) -> Result<Vec<u8>, String> {
        let reply = self
            .0
            .post(
                "/graphql",
                "application/json",
                body.as_bytes().to_vec().into(),
            )
            .await
            .map_err(|e| e.to_string())?;
        if !reply.status.is_success() {
            return Err(format!("HTTP {}", reply.status));
        }
        Ok(reply.body.to_vec())
    }

    async fn item(&self, id: &str) -> Result<Vec<u8>, String> {
        let (status, body) = self
            .0
            .get(&format!("/{id}"))
            .await
            .map_err(|e| e.to_string())?;
        if !status.is_success() {
            return Err(format!("HTTP {status}"));
        }
        Ok(body.to_vec())
    }

    async fn rpc(&self, _: &str) -> Result<Vec<u8>, String> {
        Err("not used here".into())
    }
}

/// Every item of `election` signed by `owner`: item → bytes.
pub async fn read_items(
    arlocal: &Client,
    owner: &str,
    election: &ElectionId,
) -> Result<BTreeMap<ItemKey, Vec<u8>>, String> {
    let net = ArLocal(arlocal);
    let archive = Archive::new(&net, election);
    let mut items = BTreeMap::new();
    for entry in archive
        .list(Some(owner), &Kind::ALL)
        .await
        .map_err(|f| f.detail)?
    {
        let bytes = archive.fetch(&entry).await.map_err(|f| f.detail)?;
        if items.insert((entry.kind, entry.part), bytes).is_some() {
            return Err(format!("{}: published twice", entry.kind));
        }
    }
    Ok(items)
}
