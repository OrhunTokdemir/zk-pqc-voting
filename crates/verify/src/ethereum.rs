// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reading the institution's records from Ethereum: the result packet (`ProofRegistry` and the SSTORE2
//! contracts it points to) and the record of the N_e (`NullifierRegistry`).
//!
//! The chain, the contracts and the account come from the signed manifest, never from the node or the
//! caller. Only that account's records are read: anyone can register something for the same election id, but
//! only under their own address.
//!
//! The node's answers are not proven to be the chain's (that would take a light client): a dishonest node can
//! show an older or an invented state. What it shows must still carry the administration's signature and the
//! digests below, so it can hide a result but not make one up.

use alloy_primitives::{Address, FixedBytes};
use alloy_sol_types::SolCall;
use serde_json::{Value, json};
use zkv_core::manifest::{EthereumSettings, contract};
use zkv_core::{ElectionId, Nullifier};
use zkv_pq_crypto::hash::sha256;

use crate::{Fault, Problem, Transport};

/// Generated from the interface files, as in `crates/chain`.
mod bindings {
    alloy_sol_types::sol!("../../contracts/src/interfaces/IProofRegistry.sol");
    alloy_sol_types::sol!("../../contracts/src/interfaces/INullifierRegistry.sol");
}
use bindings::{INullifierRegistry, IProofRegistry};

/// Largest packet read (a 32-choice election's is ~0.4 MB; a BabyBear⁸ election's, without a proof, ~3.4 KB).
const MAX_PACKET_BYTES: usize = 8 << 20;
/// Most pointers followed: a packet of [`MAX_PACKET_BYTES`] in chunks of one contract's size (24 KiB).
const MAX_POINTERS: usize = 400;

/// What the registry holds about the N_e of an election.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NullifierRecord {
    /// Nothing can be added any more.
    pub closed: bool,
    pub count: u32,
    /// The SHA-256 chain over the N_e in the order they were recorded (ascending).
    pub chain: [u8; 32],
}

/// The chain `NullifierRegistry` keeps, over a BabyBear⁴ election's `nullifiers` sorted as the writer records
/// them (ascending as 32-byte numbers): acc₀ = 0, accᵢ = SHA-256(accᵢ₋₁ ‖ Nᵢ).
pub fn nullifier_chain(nullifiers: impl Iterator<Item = Nullifier>) -> [u8; 32] {
    record_chain(nullifiers.map(|n| n.0.to_bytes()))
}

/// The same chain over any 32-byte values, sorted ascending first. A BabyBear⁸ election records the SHA-256 of
/// each N_e (`zkv_api::wide::nullifier_record`): its chain is this one over those values.
pub fn record_chain(values: impl IntoIterator<Item = [u8; 32]>) -> [u8; 32] {
    let mut sorted: Vec<[u8; 32]> = values.into_iter().collect();
    sorted.sort_unstable();
    sorted.iter().fold([0; 32], |acc, n| {
        let mut block = [0u8; 64];
        block[..32].copy_from_slice(&acc);
        block[32..].copy_from_slice(n);
        sha256(&block)
    })
}

/// Reads one election's records through a [`Transport`].
pub struct Reader<'t, T> {
    transport: &'t T,
    settings: &'t EthereumSettings,
    key: FixedBytes<28>,
    writer: Address,
}

impl<'t, T: Transport> Reader<'t, T> {
    /// `settings` are the signed manifest's.
    pub fn new(transport: &'t T, settings: &'t EthereumSettings, election: &ElectionId) -> Self {
        Self {
            transport,
            settings,
            key: FixedBytes(election.to_bytes()),
            writer: Address::from(settings.institution_address.0),
        }
    }

    /// The node answers for the manifest's chain.
    pub async fn check_chain(&self) -> Result<(), Fault> {
        let id = self.rpc("eth_chainId", json!([])).await?;
        let id = id
            .as_str()
            .and_then(|s| u64::from_str_radix(s.strip_prefix("0x")?, 16).ok())
            .ok_or_else(|| unreadable("eth_chainId"))?;
        if id != self.settings.chain_id {
            return Err(Fault::new(
                Problem::OtherChain,
                format!(
                    "the Ethereum node is on chain {id}, the manifest names chain {}",
                    self.settings.chain_id
                ),
            ));
        }
        Ok(())
    }

    /// The packet's bytes: every pointer's data joined, with the registered length and SHA-256.
    pub async fn packet(&self) -> Result<Vec<u8>, Fault> {
        let record = self
            .call(
                contract::PROOF_REGISTRY,
                &IProofRegistry::getCall {
                    writer: self.writer,
                    electionId: self.key,
                },
            )
            .await?;
        if record.createdAt == 0 {
            return Err(Fault::new(
                Problem::NotFound,
                "the institution has not written a result for this election on Ethereum",
            ));
        }
        let length = record.totalLength as usize;
        if length > MAX_PACKET_BYTES || record.pointers.len() > MAX_POINTERS {
            return Err(Fault::new(Problem::Malformed, "the packet is too large"));
        }
        let mut bytes = Vec::with_capacity(length);
        for pointer in &record.pointers {
            let code = self
                .rpc("eth_getCode", json!([address_hex(pointer), "latest"]))
                .await?;
            // SSTORE2: the data follows a STOP byte, so that it can never run as code.
            match hex_bytes(&code)
                .ok_or_else(|| unreadable("eth_getCode"))?
                .split_first()
            {
                Some((0, data)) => bytes.extend_from_slice(data),
                _ => {
                    return Err(Fault::new(
                        Problem::Malformed,
                        "a pointer of the packet holds no data",
                    ));
                }
            }
        }
        if bytes.len() != length || sha256(&bytes) != record.packetSha256.0 {
            return Err(Fault::new(
                Problem::Mismatch,
                "the packet does not have the registered length and SHA-256",
            ));
        }
        Ok(bytes)
    }

    /// The record of the N_e (all zero if there is none).
    pub async fn nullifiers(&self) -> Result<NullifierRecord, Fault> {
        let e = self
            .call(
                contract::NULLIFIER_REGISTRY,
                &INullifierRegistry::getCall {
                    writer: self.writer,
                    electionId: self.key,
                },
            )
            .await?;
        Ok(NullifierRecord {
            closed: e.closed,
            count: e.count,
            chain: e.chain.0,
        })
    }

    /// An `eth_call` of a view function of the manifest's contract `name`.
    async fn call<C: SolCall>(&self, name: &str, call: &C) -> Result<C::Return, Fault> {
        let address = self
            .settings
            .contracts
            .iter()
            .find(|c| c.name == name)
            .map(|c| Address::from(c.address.0))
            .ok_or_else(|| {
                Fault::new(
                    Problem::Malformed,
                    format!("the manifest names no {name} contract"),
                )
            })?;
        let data = format!("0x{}", hex::encode(call.abi_encode()));
        let out = self
            .rpc(
                "eth_call",
                json!([{ "to": address_hex(&address), "input": data }, "latest"]),
            )
            .await?;
        let out = hex_bytes(&out).ok_or_else(|| unreadable("eth_call"))?;
        if out.is_empty() {
            // No code at the address: the node's chain is not the one the contracts are on.
            return Err(Fault::new(
                Problem::NotFound,
                format!("there is no {name} contract at the manifest's address"),
            ));
        }
        C::abi_decode_returns(&out).map_err(|_| unreadable("eth_call"))
    }

    async fn rpc(&self, method: &str, params: Value) -> Result<Value, Fault> {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let answer = self
            .transport
            .rpc(&body.to_string())
            .await
            .map_err(|e| Fault::new(Problem::Unreachable, format!("Ethereum node: {e}")))?;
        let mut answer: Value = serde_json::from_slice(&answer).map_err(|_| unreadable(method))?;
        if let Some(code) = answer["error"]["code"].as_i64() {
            return Err(Fault::new(
                Problem::Unreachable,
                format!("Ethereum node: {method} was refused (code {code})"),
            ));
        }
        match answer["result"].take() {
            Value::Null => Err(unreadable(method)),
            result => Ok(result),
        }
    }
}

fn unreadable(method: &str) -> Fault {
    Fault::new(
        Problem::Unreachable,
        format!("Ethereum node: {method}: unreadable answer"),
    )
}

/// Lower case, as nodes accept it (the checksummed spelling is only for people).
fn address_hex(a: &Address) -> String {
    format!("0x{}", hex::encode(a))
}

/// `"0x…"` as bytes.
fn hex_bytes(value: &Value) -> Option<Vec<u8>> {
    hex::decode(value.as_str()?.strip_prefix("0x")?).ok()
}
