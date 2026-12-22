// SPDX-License-Identifier: MIT OR Apache-2.0

//! Writing the result packet and the nullifier list.
//!
//! Each write is planned first ([`plan_packet`], [`plan_nullifiers`]): what is already on chain, which
//! transactions remain and their gas estimates. Nothing is sent while planning, so the plan's cost can be
//! shown and checked against the budget before the first transaction. A write that was cut off (a crash,
//! a refused price) resumes from what the chain holds:
//!
//! - packet: pointers already created for this writer and election are found from `PointerCreated` events
//!   and kept only if their code is exactly `0x00 ‖ chunk`; the remaining chunks are written; a record that
//!   already holds the same SHA-256 and length means the work is done. The events are searched from the newest
//!   block back: public nodes drop old ones (the free Sepolia endpoint keeps about 10,000 blocks, 33 hours).
//!   What is older than the node's history is not found, and its chunks would be written (and paid for) again:
//!   the plan says so ([`PacketPlan::history_from`]) before anything is sent.
//! - nullifiers: the list is sorted (byte order, i.e. as `uint256`); the registry's count, last value and
//!   SHA-256 chain must match the list's first `count` entries; the rest is recorded, then closed.

use std::collections::BTreeMap;
use std::ops::Range;

use alloy::network::TransactionBuilder;
use alloy::primitives::{Address, B256, Bytes, FixedBytes};
use alloy::providers::Provider;
use alloy::rpc::types::{Filter, TransactionRequest};
use alloy::sol_types::{SolCall, SolEvent};
use alloy::transports::{RpcError, TransportErrorKind};
use sha2::{Digest, Sha256};
use zkv_core::ElectionId;

use crate::Error;
use crate::client::{Chain, Spent};
use crate::contracts::Contracts;
use crate::contracts::bindings::{INullifierRegistry, IProofRegistry, ISSTORE2Store};
use crate::guard::Policy;
use crate::plan;
use crate::profile::{Fork, NullifierMode};

/// Blocks per `eth_getLogs` request: public endpoints refuse wide ranges.
pub const LOG_WINDOW: u64 = 10_000;

/// The election id as the contracts take it (`bytes28`).
pub fn election_key(id: &ElectionId) -> FixedBytes<28> {
    FixedBytes::from(id.to_bytes())
}

/// An indexed `bytes28` as it appears in a log topic (left-aligned, zero-padded).
pub fn election_topic(key: FixedBytes<28>) -> B256 {
    B256::right_padding_from(key.as_slice())
}

/// `acc_0 = 0`, `acc_i = SHA-256(acc_{i-1} ‖ N_i)`: what `NullifierRegistry` keeps, from `start`.
pub fn sha256_chain(start: B256, items: &[B256]) -> B256 {
    items.iter().fold(start, |acc, n| {
        let mut h = Sha256::new();
        h.update(acc);
        h.update(n);
        B256::from_slice(&h.finalize())
    })
}

/// SHA-256 of the packet, as registered.
pub fn packet_sha256(bytes: &[u8]) -> B256 {
    B256::from_slice(&Sha256::digest(bytes))
}

/// An `eth_call` of one of our contracts' view functions.
pub(crate) async fn view<C: SolCall>(
    chain: &Chain,
    to: Address,
    call: &C,
) -> Result<C::Return, Error> {
    let tx = TransactionRequest::default()
        .with_to(to)
        .with_input(call.abi_encode());
    let out = chain.provider().call(tx).await.map_err(|e| chain.rpc(e))?;
    C::abi_decode_returns(&out).map_err(|e| Error::Rpc(format!("unexpected return data: {e}")))
}

/// Logs of `event` from `address` with topics 1–2 = (writer, election), from `from_block` to the latest
/// block, in windows of [`LOG_WINDOW`] blocks.
pub(crate) async fn logs(
    chain: &Chain,
    address: Address,
    event: B256,
    writer: Address,
    key: FixedBytes<28>,
    from_block: u64,
) -> Result<Vec<alloy::rpc::types::Log>, Error> {
    let latest = chain
        .provider()
        .get_block_number()
        .await
        .map_err(|e| chain.rpc(e))?;
    let mut out = Vec::new();
    let mut start = from_block;
    while start <= latest {
        let end = (start + LOG_WINDOW - 1).min(latest);
        let filter = Filter::new()
            .address(address)
            .event_signature(event)
            .topic1(writer.into_word())
            .topic2(election_topic(key))
            .from_block(start)
            .to_block(end);
        out.extend(
            chain
                .provider()
                .get_logs(&filter)
                .await
                .map_err(|e| chain.rpc(e))?,
        );
        start = end + 1;
    }
    Ok(out)
}

/// Whether the node refused because it no longer keeps the asked blocks' events (EIP-4444: code 4444, "pruned
/// history unavailable"), as opposed to a failure that a later try may not have.
fn history_gone(e: &RpcError<TransportErrorKind>) -> bool {
    e.as_error_resp()
        .is_some_and(|p| p.code == 4444 || p.message.contains("pruned"))
}

/// The smallest window asked again when a node has only the newer part of one.
const MIN_WINDOW: u64 = 500;

/// The events of `filter` in the window of at most [`LOG_WINDOW`] blocks that ends at `end` (not before
/// `lowest`), and the block the window starts from. Public nodes drop old events: when the window reaches behind
/// the node's history, its newer half is asked, and so on; `None` when the node has nothing (more than
/// [`MIN_WINDOW`] blocks) before `end`. A node without the newest blocks' events (`end` = `latest`) is an error.
pub(crate) async fn kept_window(
    chain: &Chain,
    filter: &Filter,
    lowest: u64,
    end: u64,
    latest: u64,
) -> Result<Option<(Vec<alloy::rpc::types::Log>, u64)>, Error> {
    let mut start = end.saturating_sub(LOG_WINDOW - 1).max(lowest);
    loop {
        let window = filter.clone().from_block(start).to_block(end);
        match chain.provider().get_logs(&window).await {
            Ok(logs) => return Ok(Some((logs, start))),
            Err(e) if history_gone(&e) && end - start >= MIN_WINDOW => {
                start = end - (end - start) / 2;
            }
            Err(e) if history_gone(&e) && end < latest => return Ok(None),
            Err(e) => return Err(chain.rpc(e)),
        }
    }
}

/// Like [`logs`], but from the latest block back to `from_block`, and content with what the node still has:
/// when it no longer keeps the older events, the search ends there and the second value is the first block it
/// answered for. `None` = the whole range was searched.
async fn logs_kept(
    chain: &Chain,
    address: Address,
    event: B256,
    writer: Address,
    key: FixedBytes<28>,
    from_block: u64,
) -> Result<(Vec<alloy::rpc::types::Log>, Option<u64>), Error> {
    let latest = chain
        .provider()
        .get_block_number()
        .await
        .map_err(|e| chain.rpc(e))?;
    let filter = Filter::new()
        .address(address)
        .event_signature(event)
        .topic1(writer.into_word())
        .topic2(election_topic(key));
    let mut out = Vec::new();
    let mut end = latest;
    while from_block <= end {
        let Some((found, start)) = kept_window(chain, &filter, from_block, end, latest).await?
        else {
            return Ok((out, Some(end + 1)));
        };
        out.extend(found);
        if start == 0 {
            break;
        }
        end = start - 1;
    }
    Ok((out, None))
}

// --- Packet ------------------------------------------------------------------------------------------

/// What remains to write of one packet.
#[derive(Clone, Debug)]
pub struct PacketPlan {
    pub election: FixedBytes<28>,
    pub sha256: B256,
    pub length: u32,
    /// Byte ranges of the chunks.
    pub chunks: Vec<Range<usize>>,
    /// Pointers already on chain whose code matched their chunk, by chunk index.
    pub found: BTreeMap<u32, Address>,
    /// `SSTORE2Store.write` calls still to send: chunk indices and the gas estimate.
    pub batches: Vec<(Range<u32>, u64)>,
    /// Upper bound of the registration's gas; `None` when the same packet is already registered.
    pub register_gas: Option<u64>,
    /// The first block whose events the node still had, when it no longer keeps all of them since the
    /// deployment: chunks written before that block are not in `found`.
    pub history_from: Option<u64>,
    bytes: Vec<u8>,
}

impl PacketPlan {
    /// Estimated gas of everything still to send.
    pub fn gas(&self) -> u64 {
        self.batches.iter().map(|(_, g)| g).sum::<u64>() + self.register_gas.unwrap_or(0)
    }

    /// Transactions still to send.
    pub fn txs(&self) -> usize {
        self.batches.len() + usize::from(self.register_gas.is_some())
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    fn chunk(&self, i: u32) -> &[u8] {
        &self.bytes[self.chunks[i as usize].clone()]
    }
}

/// An upper bound of `ProofRegistry.register` for `chunks` pointers, before the pointers exist (the node
/// cannot simulate it yet): the record's 4 + `chunks` new storage slots, a code-size check per pointer,
/// calldata and overhead. The real estimate is taken right before sending.
pub fn register_gas_bound(chunks: usize, fork: Fork) -> u64 {
    let per_slot: u64 = match fork {
        Fork::Osaka => 22_100,
        Fork::Amsterdam => 97_920 + 10_000,
    };
    let n = chunks as u64;
    60_000 + (4 + n) * per_slot + n * (2_600 + 32 * 16)
}

/// Plans writing `packet` for `election` from the chain's signer. Sends nothing.
pub async fn plan_packet(
    chain: &Chain,
    contracts: &Contracts,
    election: &ElectionId,
    packet: Vec<u8>,
) -> Result<PacketPlan, Error> {
    let writer = chain.sender()?;
    let key = election_key(election);
    let length = u32::try_from(packet.len())
        .ok()
        .filter(|&l| l > 0)
        .ok_or_else(|| Error::Input("the packet must be 1 byte to 4 GiB long".into()))?;
    let sha256 = packet_sha256(&packet);
    let chunks = plan::chunks(packet.len());
    let mut p = PacketPlan {
        election: key,
        sha256,
        length,
        chunks,
        found: BTreeMap::new(),
        batches: Vec::new(),
        register_gas: None,
        history_from: None,
        bytes: packet,
    };

    // Already registered?
    let record = view(
        chain,
        contracts.proof_registry,
        &IProofRegistry::getCall {
            writer,
            electionId: key,
        },
    )
    .await?;
    if record.createdAt != 0 {
        if record.packetSha256 == sha256 && record.totalLength == length {
            return Ok(p);
        }
        return Err(Error::Mismatch(
            "another packet is already registered for this election by this writer".into(),
        ));
    }

    // Pointers from an earlier, cut-off run.
    let (found, history_from) = logs_kept(
        chain,
        contracts.sstore2_store,
        ISSTORE2Store::PointerCreated::SIGNATURE_HASH,
        writer,
        key,
        contracts.from_block,
    )
    .await?;
    p.history_from = history_from;
    for log in found {
        let Ok(ev) = log.log_decode::<ISSTORE2Store::PointerCreated>() else {
            continue;
        };
        let (index, pointer) = (ev.inner.data.index, ev.inner.data.pointer);
        if index as usize >= p.chunks.len() || p.found.contains_key(&index) {
            continue;
        }
        let code = chain
            .provider()
            .get_code_at(pointer)
            .await
            .map_err(|e| chain.rpc(e))?;
        if code.first() == Some(&0) && &code[1..] == p.chunk(index) {
            p.found.insert(index, pointer);
        }
    }

    let missing: Vec<u32> = (0..p.chunks.len() as u32)
        .filter(|i| !p.found.contains_key(i))
        .collect();
    for range in plan::batches(&missing, chain.fork().chunks_per_tx()) {
        let gas = chain
            .estimate(contracts.sstore2_store, write_call(&p, &range))
            .await?;
        p.batches.push((range, gas));
    }
    p.register_gas = Some(register_gas_bound(p.chunks.len(), chain.fork()));
    Ok(p)
}

fn write_call(p: &PacketPlan, range: &Range<u32>) -> Bytes {
    ISSTORE2Store::writeCall {
        electionId: p.election,
        firstIndex: range.start,
        chunks: range
            .clone()
            .map(|i| Bytes::copy_from_slice(p.chunk(i)))
            .collect(),
    }
    .abi_encode()
    .into()
}

/// Sends what `plan` still needs: the chunks, then the registration.
pub async fn write_packet(
    chain: &Chain,
    contracts: &Contracts,
    plan: PacketPlan,
    policy: &Policy,
) -> Result<Spent, Error> {
    let mut spent = Spent::default();
    write_packet_into(chain, contracts, plan, policy, &mut spent).await?;
    Ok(spent)
}

/// [`write_packet`], adding every mined transaction to `spent` as it comes: when a later one fails, the
/// caller still has those that were paid for (to record them; docs/decisions.md, "Harcamaların kaydı").
pub async fn write_packet_into(
    chain: &Chain,
    contracts: &Contracts,
    mut plan: PacketPlan,
    policy: &Policy,
    spent: &mut Spent,
) -> Result<(), Error> {
    if plan.register_gas.is_none() {
        return Ok(());
    }
    let batches = std::mem::take(&mut plan.batches);
    for (range, gas) in batches {
        let receipt = chain
            .send(
                format!("sstore2 write {}..{}", range.start, range.end),
                contracts.sstore2_store,
                write_call(&plan, &range),
                gas,
                policy,
                spent,
            )
            .await?;
        for log in receipt.logs() {
            if log.address() != contracts.sstore2_store {
                continue;
            }
            if let Ok(ev) = log.log_decode::<ISSTORE2Store::PointerCreated>() {
                plan.found
                    .insert(ev.inner.data.index, ev.inner.data.pointer);
            }
        }
    }
    let pointers = (0..plan.chunks.len() as u32)
        .map(|i| plan.found.get(&i).copied())
        .collect::<Option<Vec<Address>>>()
        .ok_or_else(|| Error::Mismatch("a chunk has no pointer after writing".into()))?;
    let call: Bytes = IProofRegistry::registerCall {
        electionId: plan.election,
        store: contracts.sstore2_store,
        packetSha256: plan.sha256,
        totalLength: plan.length,
        pointers,
    }
    .abi_encode()
    .into();
    let gas = chain
        .estimate(contracts.proof_registry, call.clone())
        .await?;
    chain
        .send(
            "register",
            contracts.proof_registry,
            call,
            gas,
            policy,
            spent,
        )
        .await?;
    Ok(())
}

// --- Nullifiers --------------------------------------------------------------------------------------

/// What remains to record of one nullifier list.
#[derive(Clone, Debug)]
pub struct NullifierPlan {
    pub election: FixedBytes<28>,
    pub mode: NullifierMode,
    /// The list, ascending.
    pub sorted: Vec<B256>,
    /// Entries the registry already holds (a prefix of `sorted`).
    pub recorded: usize,
    /// Calls still to send: index ranges of `sorted` and their gas estimates.
    pub batches: Vec<(Range<usize>, u64)>,
    /// Upper bound of `close`; `None` when the list is already closed.
    pub close_gas: Option<u64>,
}

impl NullifierPlan {
    pub fn gas(&self) -> u64 {
        self.batches.iter().map(|(_, g)| g).sum::<u64>() + self.close_gas.unwrap_or(0)
    }

    pub fn txs(&self) -> usize {
        self.batches.len() + usize::from(self.close_gas.is_some())
    }
}

/// Upper bound of `NullifierRegistry.close` (one slot updated, one event).
pub const CLOSE_GAS_BOUND: u64 = 80_000;

/// The list sorted ascending; refuses repeats and zero (the registry would revert on both).
pub fn sort_nullifiers(list: &[[u8; 32]]) -> Result<Vec<B256>, Error> {
    let mut sorted: Vec<B256> = list.iter().map(|n| B256::from(*n)).collect();
    sorted.sort_unstable();
    if sorted.first() == Some(&B256::ZERO) {
        return Err(Error::Input("a nullifier is zero".into()));
    }
    if sorted.windows(2).any(|w| w[0] == w[1]) {
        return Err(Error::Input("the nullifier list repeats a value".into()));
    }
    if sorted.is_empty() {
        return Err(Error::Input("the nullifier list is empty".into()));
    }
    Ok(sorted)
}

fn record_call(mode: NullifierMode, key: FixedBytes<28>, items: &[B256]) -> Bytes {
    let nullifiers = items.to_vec();
    match mode {
        NullifierMode::Batch => INullifierRegistry::recordBatchCall {
            electionId: key,
            nullifiers,
        }
        .abi_encode(),
        NullifierMode::Slots => INullifierRegistry::recordEachCall {
            electionId: key,
            nullifiers,
        }
        .abi_encode(),
    }
    .into()
}

fn mode_of(m: INullifierRegistry::Mode) -> Option<NullifierMode> {
    match m {
        INullifierRegistry::Mode::Slots => Some(NullifierMode::Slots),
        INullifierRegistry::Mode::Batch => Some(NullifierMode::Batch),
        _ => None,
    }
}

/// Plans recording `list` for `election` in `mode`. Sends nothing.
pub async fn plan_nullifiers(
    chain: &Chain,
    contracts: &Contracts,
    election: &ElectionId,
    list: &[[u8; 32]],
    mode: NullifierMode,
) -> Result<NullifierPlan, Error> {
    let writer = chain.sender()?;
    let key = election_key(election);
    let sorted = sort_nullifiers(list)?;
    let e = view(
        chain,
        contracts.nullifier_registry,
        &INullifierRegistry::getCall {
            writer,
            electionId: key,
        },
    )
    .await?;
    if let Some(m) = mode_of(e.mode)
        && m != mode
    {
        return Err(Error::Mismatch(format!(
            "this election's nullifiers are already recorded in {} mode",
            m.as_str()
        )));
    }
    let recorded = e.count as usize;
    if recorded > sorted.len()
        || (recorded > 0
            && (sorted[recorded - 1] != e.last
                || sha256_chain(B256::ZERO, &sorted[..recorded]) != e.chain))
    {
        return Err(Error::Mismatch(
            "the recorded nullifiers are not the start of this list".into(),
        ));
    }
    let mut p = NullifierPlan {
        election: key,
        mode,
        sorted,
        recorded,
        batches: Vec::new(),
        close_gas: None,
    };
    if e.closed {
        if recorded != p.sorted.len() {
            return Err(Error::Mismatch(
                "the list was closed with fewer entries".into(),
            ));
        }
        return Ok(p);
    }
    let per_tx = plan::nullifiers_per_tx(mode, chain.fork());
    let mut start = recorded;
    while start < p.sorted.len() {
        let end = (start + per_tx).min(p.sorted.len());
        let gas = chain
            .estimate(
                contracts.nullifier_registry,
                record_call(mode, key, &p.sorted[start..end]),
            )
            .await?;
        p.batches.push((start..end, gas));
        start = end;
    }
    p.close_gas = Some(CLOSE_GAS_BOUND);
    Ok(p)
}

/// Sends what `plan` still needs: the batches, then `close`.
pub async fn write_nullifiers(
    chain: &Chain,
    contracts: &Contracts,
    plan: &NullifierPlan,
    policy: &Policy,
) -> Result<Spent, Error> {
    let mut spent = Spent::default();
    write_nullifiers_into(chain, contracts, plan, policy, &mut spent).await?;
    Ok(spent)
}

/// [`write_nullifiers`], adding every mined transaction to `spent` as it comes (see [`write_packet_into`]).
pub async fn write_nullifiers_into(
    chain: &Chain,
    contracts: &Contracts,
    plan: &NullifierPlan,
    policy: &Policy,
    spent: &mut Spent,
) -> Result<(), Error> {
    if plan.close_gas.is_none() {
        return Ok(());
    }
    for (range, gas) in &plan.batches {
        chain
            .send(
                format!(
                    "nullifiers {} {}..{}",
                    plan.mode.as_str(),
                    range.start,
                    range.end
                ),
                contracts.nullifier_registry,
                record_call(plan.mode, plan.election, &plan.sorted[range.clone()]),
                *gas,
                policy,
                spent,
            )
            .await?;
    }
    let count = u32::try_from(plan.sorted.len())
        .map_err(|_| Error::Input("more than 2^32 nullifiers".into()))?;
    let call: Bytes = INullifierRegistry::closeCall {
        electionId: plan.election,
        expectedCount: count,
    }
    .abi_encode()
    .into();
    let gas = chain
        .estimate(contracts.nullifier_registry, call.clone())
        .await?;
    chain
        .send(
            "nullifiers close",
            contracts.nullifier_registry,
            call,
            gas,
            policy,
            spent,
        )
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_matches_the_contract_definition() {
        // acc_1 = SHA-256(0^32 ‖ N_1): computed independently.
        let n = B256::repeat_byte(7);
        let mut input = [0u8; 64];
        input[32..].copy_from_slice(n.as_slice());
        assert_eq!(
            sha256_chain(B256::ZERO, &[n]),
            B256::from_slice(&Sha256::digest(input))
        );
        // Chaining is associative over cuts.
        let items: Vec<B256> = (1u8..=5).map(B256::repeat_byte).collect();
        let whole = sha256_chain(B256::ZERO, &items);
        assert_eq!(
            sha256_chain(sha256_chain(B256::ZERO, &items[..2]), &items[2..]),
            whole
        );
    }

    #[test]
    fn sorting_refuses_repeats_zero_and_empty() {
        let a = [1u8; 32];
        let mut b = [0u8; 32];
        b[31] = 2;
        assert_eq!(
            sort_nullifiers(&[a, b]).unwrap(),
            vec![B256::from(b), B256::from(a)]
        );
        assert!(sort_nullifiers(&[a, a]).is_err());
        assert!(sort_nullifiers(&[a, [0; 32]]).is_err());
        assert!(sort_nullifiers(&[]).is_err());
    }

    #[test]
    fn election_topic_is_left_aligned() {
        let key = FixedBytes::<28>::repeat_byte(0xab);
        let t = election_topic(key);
        assert_eq!(&t[..28], key.as_slice());
        assert_eq!(&t[28..], &[0; 4]);
    }

    #[test]
    fn register_bound_grows_with_the_rules() {
        assert!(register_gas_bound(15, Fork::Amsterdam) > register_gas_bound(15, Fork::Osaka));
        assert!(register_gas_bound(15, Fork::Osaka) < 1 << 24);
    }
}
