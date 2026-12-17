// SPDX-License-Identifier: MIT OR Apache-2.0

//! Finding and reading an election's items on Arweave (format: `zkv_api::publication`).
//!
//! An item is found by its tags and its owner, the account that signed it: anyone can post a data item with
//! our tags, so an item of any other owner is not even looked at. The gateway filters by them, and the same
//! is checked here on what it answers. The owner is still only the gateway's word; what an item holds is
//! believed for its ML-DSA signatures and proofs, by the caller.

use std::collections::BTreeMap;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::{StreamExt as _, TryStreamExt as _, stream};
use serde_json::Value;
use zkv_api::publication::{APP_NAME, ITEM_FORMAT, ItemIndex, Kind, Part, is_item_id, tag};
use zkv_core::ElectionId;
use zkv_core::manifest::SolanaAddress;
use zkv_pq_crypto::hash::sha256;

use crate::{Fault, Problem, Transport};

/// GraphQL page size, the largest that gateways give.
const PAGE: usize = 100;
/// Most entries read for one question, usable or not. The largest election has 1,024 ballot proofs; this only stops a
/// gateway that never ends its list.
const MAX_ENTRIES: usize = 20_000;
/// Largest item read into memory (the largest real one, a voting tree with 1,024 permits, is ~4 MB).
const MAX_ITEM_BYTES: u64 = 64 << 20;
/// Largest index document (the chunks of an item of [`MAX_ITEM_BYTES`]).
const MAX_INDEX_BYTES: usize = 256 << 10;
/// Chunks of one item downloaded at once.
const CHUNKS_AT_ONCE: usize = 4;

/// The owner address under which a gateway lists what `publisher` signed: base64url(SHA-256(public key)).
pub fn owner_address(publisher: &SolanaAddress) -> String {
    URL_SAFE_NO_PAD.encode(sha256(&publisher.0))
}

/// One index data item, as its tags describe it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub owner: String,
    pub kind: Kind,
    pub part: Part,
    /// SHA-256 of the whole item, lowercase hex.
    pub sha256: String,
}

/// Reads one election's items through a [`Transport`].
pub struct Archive<'t, T> {
    transport: &'t T,
    election: String,
}

impl<'t, T: Transport> Archive<'t, T> {
    pub fn new(transport: &'t T, election: &ElectionId) -> Self {
        Self {
            transport,
            election: election.to_hex(),
        }
    }

    /// Every index of these kinds, oldest first, by `owner` or (only to find the manifest) by anyone.
    /// Entries whose tags do not say what was asked for are left out.
    pub async fn list(&self, owner: Option<&str>, kinds: &[Kind]) -> Result<Vec<Entry>, Fault> {
        let mut entries = Vec::new();
        let mut read = 0;
        let mut after: Option<String> = None;
        loop {
            let kinds_wanted: Vec<&str> = kinds.iter().map(|k| k.tag()).collect();
            // Oldest first: whoever floods the tags after the publication does not push the real record
            // out of the first pages.
            let query = serde_json::json!({
                "query": "query($owners: [String!], $tags: [TagFilter!], $first: Int, $after: String) { \
                          transactions(owners: $owners, tags: $tags, first: $first, after: $after, \
                                       sort: HEIGHT_ASC) { \
                            pageInfo { hasNextPage } \
                            edges { cursor node { id owner { address } tags { name value } } } } }",
                "variables": {
                    "owners": owner.map(|o| [o]),
                    "tags": [
                        {"name": tag::APP_NAME, "values": [APP_NAME]},
                        {"name": tag::ELECTION_ID, "values": [self.election]},
                        {"name": tag::TYPE, "values": [tag::TYPE_INDEX]},
                        {"name": tag::KIND, "values": kinds_wanted},
                    ],
                    "first": PAGE,
                    "after": after,
                },
            });
            let answer = self
                .transport
                .graphql(&query.to_string())
                .await
                .map_err(|e| Fault::new(Problem::Unreachable, format!("Arweave gateway: {e}")))?;
            let answer: Value = serde_json::from_slice(&answer).unwrap_or_default();
            let page = &answer["data"]["transactions"];
            let edges = page["edges"].as_array().ok_or_else(|| {
                Fault::new(
                    Problem::Unreachable,
                    "Arweave gateway: the search was refused",
                )
            })?;
            read += edges.len();
            entries.extend(edges.iter().filter_map(|e| {
                self.entry(&e["node"])
                    .filter(|e| owner.is_none_or(|o| o == e.owner) && kinds.contains(&e.kind))
            }));
            after = edges
                .last()
                .and_then(|e| e["cursor"].as_str())
                .map(str::to_owned);
            if page["pageInfo"]["hasNextPage"] != true || after.is_none() {
                return Ok(entries);
            }
            if read > MAX_ENTRIES {
                return Err(Fault::new(
                    Problem::Unreachable,
                    "Arweave gateway: the list does not end",
                ));
            }
        }
    }

    /// A GraphQL node as an [`Entry`] of this election; `None` if its tags say anything else.
    fn entry(&self, node: &Value) -> Option<Entry> {
        let tags = node["tags"].as_array()?;
        // A name given twice is ambiguous: such an item is not ours.
        let value = |name: &str| -> Option<&str> {
            let mut found = tags.iter().filter(|t| t["name"] == name);
            let value = found.next()?["value"].as_str();
            found.next().is_none().then_some(value).flatten()
        };
        let ours = value(tag::APP_NAME)? == APP_NAME
            && value(tag::FORMAT)? == ITEM_FORMAT
            && value(tag::ELECTION_ID)? == self.election
            && value(tag::TYPE)? == tag::TYPE_INDEX;
        let kind = Kind::from_tag(value(tag::KIND)?)?;
        let part = Part::read(kind, value(tag::PROOF_ID), value(tag::LAYER))?;
        ours.then_some(Entry {
            // It becomes part of an address.
            id: node["id"].as_str().filter(|id| is_item_id(id))?.to_owned(),
            owner: node["owner"]["address"].as_str()?.to_owned(),
            kind,
            part,
            sha256: value(tag::SHA256)?.to_owned(),
        })
    }

    /// The item's bytes: its index, then every chunk, each digest checked, joined.
    pub async fn fetch(&self, entry: &Entry) -> Result<Vec<u8>, Fault> {
        let what = entry.kind;
        let unreachable = |e: String| {
            Fault::new(
                Problem::Unreachable,
                format!("{what}: Arweave gateway: {e}"),
            )
        };
        let malformed = |why: &str| Fault::new(Problem::Malformed, format!("{what}: {why}"));
        let mismatch = |why: &str| Fault::new(Problem::Mismatch, format!("{what}: {why}"));

        let raw = self.transport.item(&entry.id).await.map_err(unreachable)?;
        if raw.len() > MAX_INDEX_BYTES {
            return Err(malformed("the index is too large"));
        }
        let index: ItemIndex =
            serde_json::from_slice(&raw).map_err(|_| malformed("the index is not readable"))?;
        index.check().map_err(|e| malformed(&e.to_string()))?;
        if index.size > MAX_ITEM_BYTES {
            return Err(malformed("the item is too large"));
        }
        if index.kind != entry.kind
            || index.part() != Some(entry.part)
            || index.election_id != self.election
            || index.sha256 != entry.sha256
        {
            return Err(mismatch("the index and its tags disagree"));
        }
        // Chunks arrive in order, a few at a time.
        let chunks: Vec<Vec<u8>> = stream::iter(&index.chunks)
            .map(|c| async move {
                let data = self.transport.item(&c.id).await.map_err(unreachable)?;
                if data.len() as u64 != c.size || hex::encode(sha256(&data)) != c.sha256 {
                    return Err(mismatch("a chunk does not match its digest"));
                }
                Ok(data)
            })
            .buffered(CHUNKS_AT_ONCE)
            .try_collect()
            .await?;
        let bytes = chunks.concat();
        if hex::encode(sha256(&bytes)) != index.sha256 {
            return Err(mismatch("the joined chunks do not match the digest"));
        }
        Ok(bytes)
    }
}

/// One publisher's entries by what they are.
#[derive(Clone, Debug, Default)]
pub struct Catalog(BTreeMap<(Kind, Part), Vec<Entry>>);

impl Catalog {
    pub fn new(entries: Vec<Entry>) -> Self {
        let mut map: BTreeMap<_, Vec<Entry>> = BTreeMap::new();
        for e in entries {
            let same = map.entry((e.kind, e.part)).or_default();
            // The same bytes posted twice (an upload repeated after a lost answer) are one record.
            if same.iter().all(|s| s.sha256 != e.sha256) {
                same.push(e);
            }
        }
        Self(map)
    }

    /// The entry of this item: not found, or in conflict when the publisher posted different contents.
    pub fn get(&self, kind: Kind, part: Part) -> Result<&Entry, Fault> {
        match self.0.get(&(kind, part)).map(Vec::as_slice) {
            None | Some([]) => Err(Fault::new(
                Problem::NotFound,
                format!("{kind}: not found on Arweave"),
            )),
            Some([one]) => Ok(one),
            Some(several) => Err(Fault::new(
                Problem::Conflict,
                format!("{kind}: published {} times, differently", several.len()),
            )),
        }
    }

    pub fn has(&self, kind: Kind, part: Part) -> bool {
        self.0.contains_key(&(kind, part))
    }

    /// Every item in the catalog.
    pub fn items(&self) -> impl Iterator<Item = (Kind, Part)> + '_ {
        self.0.keys().copied()
    }
}
