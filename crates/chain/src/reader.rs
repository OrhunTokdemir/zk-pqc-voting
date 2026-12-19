// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reading back, with nothing taken on trust: the packet's bytes must have the registered length and
//! SHA-256 and decode as a canonical packet of the asked election ([`AnyPacket`]: the BabyBear⁴ profile's
//! `ChainPacket` or the BabyBear⁸ profile's `ResultPacket`, by its version byte); a nullifier list must give the
//! registered count and SHA-256 chain. Only the given writer's records are read (the institution's address
//! from the signed manifest), so records others wrote under the same election id are never mixed in.

use alloy::primitives::{Address, B256, FixedBytes};
use alloy::providers::Provider;
use alloy::rpc::types::Filter;
use alloy::sol_types::SolEvent;
use zkv_core::{AnyPacket, ElectionId};

use crate::Error;
use crate::client::Chain;
use crate::contracts::Contracts;
use crate::contracts::bindings::{INullifierRegistry, IProofRegistry};
use crate::writer::{
    LOG_WINDOW, election_key, logs, packet_sha256, sha256_chain, sort_nullifiers, view,
};

/// A packet read back and checked.
#[derive(Clone, Debug)]
pub struct PacketRead {
    /// Either profile's packet (docs/decisions.md, "Faz 11b", "Zincir").
    pub packet: AnyPacket,
    pub bytes: Vec<u8>,
    pub record: IProofRegistry::Record,
}

/// Reads `writer`'s packet for `election`.
pub async fn read_packet(
    chain: &Chain,
    contracts: &Contracts,
    writer: Address,
    election: &ElectionId,
) -> Result<PacketRead, Error> {
    let record = view(
        chain,
        contracts.proof_registry,
        &IProofRegistry::getCall {
            writer,
            electionId: election_key(election),
        },
    )
    .await?;
    if record.createdAt == 0 {
        return Err(Error::NotFound(format!(
            "no packet registered by {writer} for election {election}"
        )));
    }
    let mut bytes = Vec::with_capacity(record.totalLength as usize);
    for pointer in &record.pointers {
        let code = chain
            .provider()
            .get_code_at(*pointer)
            .await
            .map_err(|e| chain.rpc(e))?;
        match code.split_first() {
            Some((0, data)) => bytes.extend_from_slice(data),
            _ => {
                return Err(Error::Mismatch(format!(
                    "pointer {pointer} holds no SSTORE2 data"
                )));
            }
        }
    }
    if bytes.len() != record.totalLength as usize {
        return Err(Error::Mismatch(format!(
            "length {} differs from the registered {}",
            bytes.len(),
            record.totalLength
        )));
    }
    if packet_sha256(&bytes) != record.packetSha256 {
        return Err(Error::Mismatch(
            "SHA-256 differs from the registered one".into(),
        ));
    }
    let packet = AnyPacket::from_bytes(&bytes)
        .map_err(|e| Error::Mismatch(format!("the packet does not decode: {e}")))?;
    if packet.election_id() != election {
        return Err(Error::Mismatch("the packet names another election".into()));
    }
    Ok(PacketRead {
        packet,
        bytes,
        record,
    })
}

/// `writer`'s nullifier record for `election`.
pub async fn nullifier_state(
    chain: &Chain,
    contracts: &Contracts,
    writer: Address,
    election: &ElectionId,
) -> Result<INullifierRegistry::Election, Error> {
    view(
        chain,
        contracts.nullifier_registry,
        &INullifierRegistry::getCall {
            writer,
            electionId: election_key(election),
        },
    )
    .await
}

/// Checks a full list (from the result or from Arweave) against the closed record: same count, same
/// SHA-256 chain. Works in both modes.
pub async fn verify_nullifiers(
    chain: &Chain,
    contracts: &Contracts,
    writer: Address,
    election: &ElectionId,
    list: &[[u8; 32]],
) -> Result<(), Error> {
    let e = nullifier_state(chain, contracts, writer, election).await?;
    if !e.closed {
        return Err(Error::NotFound("the nullifier list is not closed".into()));
    }
    let sorted = sort_nullifiers(list)?;
    if e.count as usize != sorted.len() {
        return Err(Error::Mismatch(format!(
            "{} nullifiers recorded, the list has {}",
            e.count,
            sorted.len()
        )));
    }
    if sha256_chain(B256::ZERO, &sorted) != e.chain {
        return Err(Error::Mismatch("the SHA-256 chain differs".into()));
    }
    Ok(())
}

/// Batch mode: the list itself, rebuilt from `NullifierBatch` events and checked against the closed
/// record (contiguous batches, count, SHA-256 chain).
pub async fn read_nullifier_batches(
    chain: &Chain,
    contracts: &Contracts,
    writer: Address,
    election: &ElectionId,
) -> Result<Vec<B256>, Error> {
    let e = nullifier_state(chain, contracts, writer, election).await?;
    if e.mode != INullifierRegistry::Mode::Batch || !e.closed {
        return Err(Error::NotFound(
            "no closed nullifier batches for this election".into(),
        ));
    }
    let found = logs(
        chain,
        contracts.nullifier_registry,
        INullifierRegistry::NullifierBatch::SIGNATURE_HASH,
        writer,
        election_key(election),
        contracts.from_block,
    )
    .await?;
    let mut batches: Vec<(u32, Vec<B256>)> = found
        .iter()
        .filter_map(|l| l.log_decode::<INullifierRegistry::NullifierBatch>().ok())
        .map(|ev| (ev.inner.data.firstIndex, ev.inner.data.nullifiers))
        .collect();
    batches.sort_by_key(|(first, _)| *first);
    let mut list = Vec::with_capacity(e.count as usize);
    for (first, items) in batches {
        if first as usize != list.len() {
            return Err(Error::Mismatch("the batches are not contiguous".into()));
        }
        list.extend(items);
    }
    if list.len() != e.count as usize || sha256_chain(B256::ZERO, &list) != e.chain {
        return Err(Error::Mismatch(
            "the batches do not give the recorded count and chain".into(),
        ));
    }
    Ok(list)
}

/// A transaction of a writer with our contracts, found by the events it left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriterTx {
    pub hash: B256,
    pub block: u64,
    /// The election named by its events.
    pub election: Option<ElectionId>,
    /// Gas used × price; `None` if the node does not give the receipt.
    pub fee_wei: Option<u128>,
}

/// How many windows of [`LOG_WINDOW`] blocks [`recent_transactions`] looks back (about a week on
/// Sepolia): a screen that is refreshed often must not read the whole chain.
const RECENT_WINDOWS: u64 = 5;

/// `writer`'s latest transactions with the contracts, newest first, at most `limit`. Only this system's
/// own writes are seen: an ordinary transfer leaves no event.
pub async fn recent_transactions(
    chain: &Chain,
    contracts: &Contracts,
    writer: Address,
    limit: usize,
) -> Result<Vec<WriterTx>, Error> {
    let provider = chain.provider();
    let latest = provider
        .get_block_number()
        .await
        .map_err(|e| chain.rpc(e))?;
    let addresses: Vec<Address> = contracts.named().iter().map(|(_, a)| *a).collect();
    let mut found: Vec<WriterTx> = Vec::new();
    let mut end = latest;
    for _ in 0..RECENT_WINDOWS {
        let start = end.saturating_sub(LOG_WINDOW - 1).max(contracts.from_block);
        let filter = Filter::new()
            .address(addresses.clone())
            // Every event of the three contracts has the writer as its first indexed field.
            .topic1(writer.into_word())
            .from_block(start)
            .to_block(end);
        let logs = provider.get_logs(&filter).await.map_err(|e| chain.rpc(e))?;
        for log in logs.iter().rev() {
            let (Some(hash), Some(block)) = (log.transaction_hash, log.block_number) else {
                continue;
            };
            if !found.iter().any(|t| t.hash == hash) {
                found.push(WriterTx {
                    hash,
                    block,
                    election: log.topics().get(2).and_then(election_of_topic),
                    fee_wei: None,
                });
            }
        }
        if found.len() >= limit || start <= contracts.from_block {
            break;
        }
        end = start - 1;
    }
    found.truncate(limit);
    for tx in &mut found {
        let receipt = provider
            .get_transaction_receipt(tx.hash)
            .await
            .map_err(|e| chain.rpc(e))?;
        tx.fee_wei = receipt.map(|r| u128::from(r.gas_used) * r.effective_gas_price);
    }
    Ok(found)
}

/// The election of an event's second indexed field (`bytes28`, left-aligned in the topic).
fn election_of_topic(topic: &B256) -> Option<ElectionId> {
    let key = FixedBytes::<28>::from_slice(&topic[..28]);
    ElectionId::from_bytes(key.as_slice()).ok()
}
