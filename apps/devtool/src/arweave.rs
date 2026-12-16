// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reading an election's items back from ArLocal, as a reader of the archive would: find every index
//! data item by its owner (the manifest's publisher) and tags, fetch its chunks, check every SHA-256 and
//! join them (docs/decisions.md, "Faz 8", "Öğe biçimi"). The owner and tags only find the items; what
//! they hold is trusted only after it is compared with what the run expects.

use std::collections::BTreeMap;

use sha2::{Digest as _, Sha256};
use zkv_api::publication::{APP_NAME, ItemIndex, Kind, tag};
use zkv_net::client::Client;

/// GraphQL page size (ArLocal's largest).
const PAGE: usize = 100;

/// A logical item: its kind and, for a ballot proof, its N_e (hex).
pub type ItemKey = (Kind, Option<String>);

/// Every index of `election_hex` signed by `owner`, joined: item → bytes. Fails on any chunk or
/// digest that does not match its index, and on a kind or proof id the tags and the index disagree on.
pub async fn read_items(
    arlocal: &Client,
    owner: &str,
    election_hex: &str,
) -> Result<BTreeMap<ItemKey, Vec<u8>>, String> {
    let mut items = BTreeMap::new();
    // GraphQL pages: `after` is the cursor of the previous page's last edge (none for the first page).
    let mut after: Option<String> = None;
    loop {
        // Only index items: each names its chunks, so chunks are fetched by id and never searched for.
        // The owner filter keeps out anything another key posted with the same tags.
        let query = serde_json::json!({
            "query": "query($owners: [String!], $tags: [TagFilter!], $first: Int, $after: String) { \
                      transactions(owners: $owners, tags: $tags, first: $first, after: $after) { \
                        pageInfo { hasNextPage } \
                        edges { cursor node { id tags { name value } } } } }",
            "variables": {
                "owners": [owner],
                "tags": [
                    {"name": tag::APP_NAME, "values": [APP_NAME]},
                    {"name": tag::ELECTION_ID, "values": [election_hex]},
                    {"name": tag::TYPE, "values": [tag::TYPE_INDEX]},
                ],
                "first": PAGE,
                "after": after,
            },
        });
        let answer = post_json(arlocal, "/graphql", &query).await?;
        let page = &answer["data"]["transactions"];
        let edges = page["edges"]
            .as_array()
            .ok_or("ArLocal GraphQL: no edges")?;
        for edge in edges {
            // One logical item: its tags say which; the index (fetched by id) must say the same.
            let node = &edge["node"];
            let id = node["id"].as_str().ok_or("GraphQL: no id")?;
            let tag_of = |name: &str| {
                node["tags"].as_array().and_then(|tags| {
                    tags.iter()
                        .find(|t| t["name"] == name)
                        .and_then(|t| t["value"].as_str())
                })
            };
            let kind = tag_of(tag::KIND)
                .and_then(Kind::from_tag)
                .ok_or("an index without a known Kind tag")?;
            let proof_id = tag_of(tag::PROOF_ID).map(str::to_owned);
            let index: ItemIndex = serde_json::from_slice(&fetch(arlocal, id).await?)
                .map_err(|_| "an index that is not JSON")?;
            index.check().map_err(|e| format!("index {id}: {e}"))?;
            if index.kind != kind || index.proof_id != proof_id || index.election_id != election_hex
            {
                return Err(format!("index {id}: its tags and its content disagree"));
            }
            // Fetch the chunks in order; each must have the size and SHA-256 its index gives, and the
            // joined bytes the whole item's SHA-256.
            let mut bytes = Vec::with_capacity(index.size as usize);
            for chunk in &index.chunks {
                let data = fetch(arlocal, &chunk.id).await?;
                if data.len() as u64 != chunk.size
                    || hex::encode(Sha256::digest(&data)) != chunk.sha256
                {
                    return Err(format!("chunk {} does not match its index", chunk.id));
                }
                bytes.extend_from_slice(&data);
            }
            if hex::encode(Sha256::digest(&bytes)) != index.sha256 {
                return Err(format!(
                    "item {id}: the joined chunks do not match the index"
                ));
            }
            // An item published twice (two indexes for the same kind and N_e) is an error, not a retry:
            // the writer never uploads an item again.
            if items.insert((kind, proof_id), bytes).is_some() {
                return Err(format!("item {id}: published twice"));
            }
        }
        // The last page, or an empty one (a guard against a server that keeps saying "next").
        if page["pageInfo"]["hasNextPage"] != true || edges.is_empty() {
            return Ok(items);
        }
        after = edges
            .last()
            .and_then(|e| e["cursor"].as_str())
            .map(str::to_owned);
    }
}

/// POSTs a JSON body to ArLocal (GraphQL) and returns the JSON answer.
async fn post_json(
    c: &Client,
    path: &str,
    body: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    let reply = c
        .post(
            path,
            "application/json",
            serde_json::to_vec(body).map_err(|e| e.to_string())?.into(),
        )
        .await
        .map_err(|e| format!("ArLocal: {e}"))?;
    if !reply.status.is_success() {
        return Err(format!("ArLocal GraphQL: HTTP {}", reply.status));
    }
    serde_json::from_slice(&reply.body).map_err(|_| "ArLocal GraphQL: not JSON".into())
}

/// A data item's bytes: ArLocal serves them at `GET /<id>`.
async fn fetch(c: &Client, id: &str) -> Result<Vec<u8>, String> {
    let (status, body) = c
        .get(&format!("/{id}"))
        .await
        .map_err(|e| format!("ArLocal: {e}"))?;
    if !status.is_success() {
        return Err(format!("ArLocal: item {id}: HTTP {status}"));
    }
    Ok(body.to_vec())
}
