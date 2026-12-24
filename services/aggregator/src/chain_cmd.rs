// SPDX-License-Identifier: MIT OR Apache-2.0

//! `aggregator chain …`: publishes a result folder on Ethereum, reads it back, or previews the cost
//! (docs/decisions.md, "Faz 7").
//!
//! ```text
//! aggregator chain write   --network <anvil|sepolia|mainnet> [--budget ETH] [--max-gas-price GWEI] [--yes] <result>
//! aggregator chain read    --network <anvil|sepolia|mainnet> --writer <0x…> --election <hex> [--out <file>]
//! aggregator chain preview <result>
//! ```
//!
//! The result folder is the one `circuits::publish` writes, plus `result.bin` (the administration-signed
//! [`ElectionResult`], canonical bytes) and, when present, `nullifiers.bin` (the election's N_e, 32 bytes
//! each); the aggregation loop of phase 8 writes both. An election without a counted ballot has neither a
//! proof nor a nullifier list: only its packet goes to the chain. Before anything is sent, the folder must hold
//! together: the manifest and the result are signed by the manifest's admin key, the result names the
//! manifest's election, `final.json` is `election.json`'s statement, and the manifest's chain id,
//! contract addresses and institution address are the network's, the deployment's and the signer's: the
//! verifier reads exactly that account's records in exactly those contracts.
//!
//! A **BabyBear⁸** election's folder (docs/decisions.md, "Faz 11b"; written by [`crate::recount`]) has no
//! proof: `manifest.bin`, `voting-root.bin`, `ballot-list.bin`, `result.bin` (the signed BabyBear⁸ result)
//! and, if a ballot was counted, `nullifiers.bin` (the SHA-256 of each N_e). Its packet is the proofless
//! `zkv_core::ResultPacket`. Before anything is sent, the signed result must be the ballot list's (tally,
//! count, receipt commitment) and `nullifiers.bin` the list's SHA-256 record.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use sqlx::PgPool;
use zkv_chain::alloy::primitives::Address;
use zkv_chain::client::Spent;
use zkv_chain::guard::{Confirm, Policy, margin};
use zkv_chain::preview::{self, PreviewInput};
use zkv_chain::{Chain, Contracts, Flags, Settings, reader, units, writer};
pub use zkv_circuits::publish::SIGNED_RESULT;
use zkv_circuits::publish::{ELECTION, ElectionFile, FINAL, FORMAT, MANIFEST};
use zkv_core::codec::from_canonical_bytes;
use zkv_core::manifest::{Manifest, SignedManifest};
use zkv_core::profile::EthProfile;
use zkv_core::statement::{ElectionResult, Signed};
use zkv_core::{
    AnyPacket, CHAIN_PACKET_VERSION, ChainPacket, ElectionId, RESULT_PACKET_VERSION, ResultPacket,
};
use zkv_db::progress::{Noter, event};
use zkv_db::spending::ChainTx;

/// The election's nullifiers, 32 bytes each, in any order.
pub const NULLIFIERS: &str = "nullifiers.bin";

pub const USAGE: &str = "usage:
  aggregator chain write   --network <anvil|sepolia|mainnet> [--budget ETH] [--max-gas-price GWEI] [--yes] <result folder>
  aggregator chain read    --network <anvil|sepolia|mainnet> --writer <0x address> --election <hex id> [--out <file>]
  aggregator chain preview <result folder>
mainnet: only the project owner runs it; it needs MAINNET_BUDGET_ETH and MAINNET_MAX_GAS_GWEI in .env,
--budget and --max-gas-price within them, a terminal and the word \"mainnet\". It signs through Foundry's
cast with MAINNET_KEYSTORE_PATH (cast asks for the password, or reads the file named by ETH_PASSWORD) or a
Ledger.";

/// A parsed command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Write {
        network: EthProfile,
        flags: Flags,
        dir: PathBuf,
    },
    Read {
        network: EthProfile,
        writer: String,
        election: String,
        out: Option<PathBuf>,
    },
    Preview {
        dir: PathBuf,
    },
}

/// Parses `chain …` (the arguments after `chain`). Unknown flags are errors: a typo must not drop a limit.
pub fn parse(args: &[String]) -> Result<Command, String> {
    let mut it = args.iter();
    let sub = it.next().map(String::as_str).ok_or("missing subcommand")?;
    let mut network = None;
    let mut flags = Flags::default();
    let (mut writer, mut election, mut out, mut dir) = (None, None, None, None);
    while let Some(a) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .filter(|v| !v.starts_with("--"))
                .cloned()
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match a.as_str() {
            "--network" => {
                let v = value("--network")?;
                network = Some(
                    v.parse::<EthProfile>()
                        .map_err(|e| format!("--network: {e}"))?,
                );
            }
            "--budget" => {
                let v = value("--budget")?;
                flags.budget_wei = Some(
                    units::parse(&v, units::ETH)
                        .ok_or("--budget: expected an ETH amount like 0.05")?,
                );
            }
            "--max-gas-price" => {
                let v = value("--max-gas-price")?;
                flags.max_fee_wei = Some(
                    units::parse(&v, units::GWEI)
                        .ok_or("--max-gas-price: expected gwei like 2.5")?,
                );
            }
            "--yes" => flags.yes = true,
            "--writer" => writer = Some(value("--writer")?),
            "--election" => election = Some(value("--election")?),
            "--out" => out = Some(PathBuf::from(value("--out")?)),
            s if s.starts_with("--") => return Err(format!("unknown flag {s}")),
            s if dir.is_none() => dir = Some(PathBuf::from(s)),
            s => return Err(format!("unexpected argument {s}")),
        }
    }
    let need_network = || network.ok_or_else(|| "--network is required".to_owned());
    match sub {
        "write" => Ok(Command::Write {
            network: need_network()?,
            flags,
            dir: dir.ok_or("missing result folder")?,
        }),
        "read" => Ok(Command::Read {
            network: need_network()?,
            writer: writer.ok_or("--writer is required")?,
            election: election.ok_or("--election is required")?,
            out,
        }),
        "preview" => Ok(Command::Preview {
            dir: dir.ok_or("missing result folder")?,
        }),
        other => Err(format!("unknown subcommand {other}")),
    }
}

/// What a result folder gives the chain.
#[derive(Clone, Debug)]
pub struct Folder {
    pub manifest: Manifest,
    pub election: ElectionId,
    /// The canonical [`ChainPacket`].
    pub packet: Vec<u8>,
    pub nullifiers: Option<Vec<[u8; 32]>>,
}

fn read(dir: &Path, name: &str) -> Result<Vec<u8>, String> {
    std::fs::read(dir.join(name)).map_err(|e| format!("{name}: {e}"))
}

/// Reads and checks a result folder, and builds the packet.
pub fn load_folder(dir: &Path) -> Result<Folder, String> {
    let signed_manifest = SignedManifest::from_canonical_bytes(&read(dir, MANIFEST)?)
        .map_err(|e| format!("{MANIFEST}: {e}"))?;
    let admin = signed_manifest.manifest.keys.admin.clone();
    let manifest = signed_manifest
        .verify(&admin)
        .map_err(|e| format!("{MANIFEST}: {e}"))?
        .clone();
    if manifest.proof_profile == zkv_core::manifest::ProofProfile::BabyBear8 {
        return load_wide_folder(dir, manifest);
    }
    let result: Signed<ElectionResult> = from_canonical_bytes(&read(dir, SIGNED_RESULT)?)
        .map_err(|e| format!("{SIGNED_RESULT}: {e}"))?;
    result
        .verify(&manifest.keys.admin)
        .map_err(|_| format!("{SIGNED_RESULT}: not signed by the manifest's admin key"))?;
    if result.statement.election_id != manifest.election_id {
        return Err(format!(
            "{SIGNED_RESULT}: names another election than the manifest"
        ));
    }
    let e: ElectionFile =
        serde_json::from_slice(&read(dir, ELECTION)?).map_err(|e| format!("{ELECTION}: {e}"))?;
    if e.format != FORMAT {
        return Err(format!("{ELECTION}: unknown format {}", e.format));
    }
    // Without a counted ballot there is no proof; then the signed result must say so too.
    let empty = e
        .is_empty_election()
        .ok_or_else(|| format!("{ELECTION}: zero groups with a statement or group roots"))?;
    if empty != result.statement.is_empty() {
        return Err(format!(
            "{SIGNED_RESULT} and {ELECTION} disagree on whether any ballot was counted"
        ));
    }
    let (statement, proof) = if empty {
        (Vec::new(), Vec::new())
    } else {
        let statement: Vec<u32> = serde_json::from_slice(&read(dir, &format!("{FINAL}.json"))?)
            .map_err(|e| format!("{FINAL}.json: {e}"))?;
        if statement != e.statement {
            return Err(format!("{FINAL}.json is not {ELECTION}'s statement"));
        }
        (statement, read(dir, &format!("{FINAL}.bin"))?)
    };
    let packet = ChainPacket {
        version: CHAIN_PACKET_VERSION,
        result,
        group_depth: u8::try_from(e.group_depth).map_err(|_| format!("{ELECTION}: group_depth"))?,
        groups: u32::try_from(e.groups).map_err(|_| format!("{ELECTION}: groups"))?,
        statement,
        proof,
    }
    .to_bytes()
    .map_err(|e| format!("packet: {e}"))?;
    let nullifiers = match std::fs::read(dir.join(NULLIFIERS)) {
        Ok(b) if b.len() % 32 == 0 => Some(
            b.chunks(32)
                .map(|c| c.try_into().expect("32 bytes"))
                .collect(),
        ),
        Ok(_) => {
            return Err(format!(
                "{NULLIFIERS}: not a whole number of 32-byte values"
            ));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{NULLIFIERS}: {e}")),
    };
    if empty && nullifiers.is_some() {
        return Err(format!(
            "{NULLIFIERS}: an election without a ballot has no list"
        ));
    }
    Ok(Folder {
        election: manifest.election_id,
        manifest,
        packet,
        nullifiers,
    })
}

/// A BabyBear⁸ election's folder (module docs): checked against its own ballot list, then the proofless
/// packet and the SHA-256 record of the N_e.
fn load_wide_folder(dir: &Path, manifest: Manifest) -> Result<Folder, String> {
    use zkv_circuits::publish::BALLOT_LIST;
    let result: Signed<zkv_core::statement::wide::ElectionResult> =
        from_canonical_bytes(&read(dir, SIGNED_RESULT)?)
            .map_err(|e| format!("{SIGNED_RESULT}: {e}"))?;
    result
        .verify(&manifest.keys.admin)
        .map_err(|_| format!("{SIGNED_RESULT}: not signed by the manifest's admin key"))?;
    let r = &result.statement;
    if r.election_id != manifest.election_id {
        return Err(format!(
            "{SIGNED_RESULT}: names another election than the manifest"
        ));
    }
    let list = zkv_api::wide::BallotList::from_bytes(&read(dir, BALLOT_LIST)?)
        .map_err(|e| format!("{BALLOT_LIST}: {e}"))?;
    if list.election_id != manifest.election_id {
        return Err(format!(
            "{BALLOT_LIST}: names another election than the manifest"
        ));
    }
    // The signed result is the list's: one count per choice, the counts add up, the receipt commitment.
    let mut tally = vec![0u32; manifest.choice_count() as usize];
    for e in &list.entries {
        *tally
            .get_mut(e.vote.0 as usize)
            .ok_or_else(|| format!("{BALLOT_LIST}: a vote outside the choices"))? += 1;
    }
    let pairs: Vec<_> = list.entries.iter().map(|e| (e.nullifier, e.vote)).collect();
    if r.tally != tally
        || usize::try_from(r.valid_ballots).ok() != Some(pairs.len())
        || r.receipt_commitment != zkv_circuits::receipts::wide_receipt_commitment(&pairs)
    {
        return Err(format!("{SIGNED_RESULT} is not {BALLOT_LIST}'s result"));
    }
    // The Ethereum record is the SHA-256 of each listed N_e, ascending.
    let nullifiers: Vec<_> = pairs.iter().map(|p| p.0).collect();
    let record = crate::recount::nullifier_record(&nullifiers);
    let nullifiers = match std::fs::read(dir.join(NULLIFIERS)) {
        Ok(b) if b == record.concat() && !record.is_empty() => Some(record),
        Ok(_) => {
            return Err(format!(
                "{NULLIFIERS} is not {BALLOT_LIST}'s SHA-256 record"
            ));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && record.is_empty() => None,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!("{NULLIFIERS}: missing"));
        }
        Err(e) => return Err(format!("{NULLIFIERS}: {e}")),
    };
    let packet = ResultPacket {
        version: RESULT_PACKET_VERSION,
        result,
    }
    .to_bytes()
    .map_err(|e| format!("packet: {e}"))?;
    Ok(Folder {
        election: manifest.election_id,
        manifest,
        packet,
        nullifiers,
    })
}

fn eth(wei: u128) -> String {
    format!("{} ETH", units::format(wei, units::ETH))
}

fn gwei(wei: u128) -> String {
    format!("{} gwei", units::format(wei, units::GWEI))
}

fn print_spent(out: &mut dyn Write, what: &str, s: &Spent) -> std::io::Result<()> {
    writeln!(
        out,
        "{what}: {} transactions, {} gas, {}",
        s.txs.len(),
        s.gas(),
        eth(s.wei())
    )?;
    for t in &s.txs {
        writeln!(out, "  {} {} gas {}", t.hash, t.gas_used, t.what)?;
    }
    Ok(())
}

/// Records `spent` as `election`'s spending in `ledger` (when there is one). Transactions of the preview's
/// local copy are never recorded; one the database refuses is a warning.
async fn record(
    ledger: Option<&PgPool>,
    election: &ElectionId,
    spent: &Spent,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    let Some(pool) = ledger else {
        return Ok(());
    };
    let key = election.to_bytes();
    for t in &spent.txs {
        if !matches!(t.profile, "anvil" | "sepolia" | "mainnet") {
            continue;
        }
        let tx = ChainTx {
            profile: t.profile.to_owned(),
            kind: t.kind.to_owned(),
            tx_hash: t.hash.0,
            gas_used: t.gas_used,
            gas_price_wei: t.gas_price_wei,
            fee_wei: t.fee_wei,
        };
        if let Err(e) = zkv_db::spending::record_chain_tx(pool, &key, &tx).await {
            writeln!(
                out,
                "warning: transaction {} is not recorded in the database: {e}",
                t.hash
            )?;
        }
    }
    Ok(())
}

/// Where the repository keeps what the chain commands need.
#[derive(Clone, Debug)]
pub struct Paths {
    /// `contracts/deployments`.
    pub deployments: PathBuf,
    /// `contracts/out` (Foundry's build output; the preview deploys from it).
    pub artifacts: PathBuf,
}

impl Paths {
    pub fn in_repo(root: &Path) -> Self {
        Self {
            deployments: root.join("contracts/deployments"),
            artifacts: root.join("contracts/out"),
        }
    }
}

/// Why a command did not finish.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub text: String,
    /// Set when the writes that remain would pass the spending limit: their estimated cost, wei. What was sent
    /// before that is on the chain and recorded.
    pub over_limit: Option<u128>,
}

impl core::fmt::Display for Failed {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.text)
    }
}

impl From<String> for Failed {
    fn from(text: String) -> Self {
        Self {
            text,
            over_limit: None,
        }
    }
}

impl From<zkv_chain::Error> for Failed {
    fn from(e: zkv_chain::Error) -> Self {
        Self {
            text: e.to_string(),
            over_limit: match e {
                zkv_chain::Error::OverBudget { needed_wei, .. } => Some(needed_wei),
                _ => None,
            },
        }
    }
}

/// Runs a command. Messages for the operator go to `out`; errors come back as text. Records nothing in a
/// database: [`run_recording`] does.
pub async fn run(
    cmd: Command,
    settings: &Settings,
    paths: &Paths,
    confirm: &mut dyn Confirm,
    out: &mut dyn Write,
) -> Result<(), String> {
    run_recording(cmd, settings, paths, None, confirm, out)
        .await
        .map_err(|e| e.text)
}

/// Writes the result folder `dir` to the network of `policy` within its limits: every check first, then the
/// packet and the N_e list, then both read back from the chain and compared. See [`run_recording`] for `ledger`.
/// `notes` are told how many transactions there are to send, each one that is mined, and the reading back.
#[allow(clippy::too_many_arguments)] // two callers, and each argument is something else
pub async fn write(
    policy: &Policy,
    dir: &Path,
    settings: &Settings,
    paths: &Paths,
    ledger: Option<&PgPool>,
    notes: Option<Noter>,
    confirm: &mut dyn Confirm,
    out: &mut dyn Write,
) -> Result<(), Failed> {
    let io = |e: std::io::Error| Failed::from(e.to_string());
    let err = Failed::from;
    let network = policy.profile;
    let folder = load_folder(dir)?;
    let target = settings.target(network).map_err(err)?;
    if folder.manifest.ethereum.chain_id != target.chain_id {
        return Err(format!(
            "the manifest is for chain {}, {} is chain {}",
            folder.manifest.ethereum.chain_id,
            network.as_str(),
            target.chain_id
        )
        .into());
    }
    let chain = Chain::connect(&target).await.map_err(err)?;
    let sender = chain.sender().map_err(err)?;
    if sender.0.0 != folder.manifest.ethereum.institution_address.0 {
        return Err(format!(
            "the signer {sender} is not the manifest's institution address {}",
            folder
                .manifest
                .ethereum
                .institution_address
                .to_checksummed()
        )
        .into());
    }
    let contracts = Contracts::load(
        &paths.deployments,
        target.chain_id,
        settings.address_overrides,
    )
    .map_err(err)?;
    contracts.check_code(&chain).await.map_err(err)?;
    let waiting = chain.waiting_transactions().await.map_err(err)?;
    if waiting > 0 {
        return Err(format!(
            "{waiting} transactions of {sender} still wait to be mined; nothing is sent before they are"
        )
        .into());
    }
    // The verifier reads the contracts the signed manifest names: they must be these.
    for named in &folder.manifest.ethereum.contracts {
        let ours = contracts
            .named()
            .into_iter()
            .find(|(n, _)| *n == named.name);
        if ours.map(|(_, a)| a.0.0) != Some(named.address.0) {
            return Err(format!(
                "the manifest's {} is {}, not the deployed contract",
                named.name,
                named.address.to_checksummed()
            )
            .into());
        }
    }

    let packet_plan =
        writer::plan_packet(&chain, &contracts, &folder.election, folder.packet.clone())
            .await
            .map_err(err)?;
    let null_plan = match &folder.nullifiers {
        Some(list) => Some(
            writer::plan_nullifiers(
                &chain,
                &contracts,
                &folder.election,
                list,
                settings.nullifier_mode,
            )
            .await
            .map_err(err)?,
        ),
        None => None,
    };
    if let Some(block) = packet_plan.history_from {
        // Public nodes drop old events; a chunk written before that block would be written, and paid for, again.
        writeln!(
            out,
            "note: this node has no events before block {block}; of an earlier, interrupted write only what came \
             later is found ({} of {} chunks)",
            packet_plan.found.len(),
            packet_plan.chunks.len()
        )
        .map_err(io)?;
    }
    let gas = packet_plan.gas() + null_plan.as_ref().map_or(0, |p| p.gas());
    let txs = packet_plan.txs() + null_plan.as_ref().map_or(0, |p| p.txs());
    if txs == 0 {
        writeln!(out, "nothing to send: the chain already holds this result").map_err(io)?;
    } else {
        // The whole plan must fit before the first transaction ("Tahmin bütçeyi aşarsa iş hiç başlamaz").
        let price = chain.fees().await.map_err(err)?.price_wei;
        policy.check_price(price).map_err(err)?;
        policy.check_cost(gas, price, 0).map_err(err)?;
        let summary = format!(
            "{} on chain {}: {} bytes in {} chunks, {}; {txs} transactions, ~{gas} gas at {} = ~{} \
             (with 20% margin)",
            network.as_str(),
            target.chain_id,
            folder.packet.len(),
            packet_plan.chunks.len(),
            folder
                .nullifiers
                .as_ref()
                .map_or("no nullifiers".to_owned(), |n| format!(
                    "{} nullifiers ({})",
                    n.len(),
                    settings.nullifier_mode.as_str()
                )),
            gwei(price),
            eth(margin(u128::from(gas) * price)),
        );
        writeln!(out, "{summary}").map_err(io)?;
        policy.confirm(&summary, confirm).map_err(err)?;
        let chain = match notes.clone() {
            None => chain.clone(),
            Some(notes) => {
                let all = u32::try_from(txs).unwrap_or(u32::MAX);
                notes.add(event::STARTED, Some((0, all)));
                let mined = AtomicU32::new(0);
                chain.clone().on_mined(move || {
                    let n = mined.fetch_add(1, Ordering::SeqCst) + 1;
                    notes.part(event::TRANSACTION, n.min(all), all);
                })
            }
        };
        // What was mined is printed and recorded before an error is returned: it was paid for.
        let mut spent = Spent::default();
        let written =
            writer::write_packet_into(&chain, &contracts, packet_plan, policy, &mut spent).await;
        print_spent(out, "packet", &spent).map_err(io)?;
        record(ledger, &folder.election, &spent, out)
            .await
            .map_err(io)?;
        written.map_err(err)?;
        if let Some(plan) = null_plan {
            // One budget for both: the list gets what the packet left.
            let policy = &policy.after(spent.wei());
            let mut spent = Spent::default();
            let written =
                writer::write_nullifiers_into(&chain, &contracts, &plan, policy, &mut spent).await;
            print_spent(out, "nullifiers", &spent).map_err(io)?;
            record(ledger, &folder.election, &spent, out)
                .await
                .map_err(io)?;
            written.map_err(err)?;
        }
    }
    // Read back from the chain and compare.
    if let Some(notes) = &notes {
        notes.add(event::READING_BACK, None);
    }
    let back = reader::read_packet(&chain, &contracts, sender, &folder.election)
        .await
        .map_err(err)?;
    if back.bytes != folder.packet {
        return Err(
            "read back: the chain holds other bytes than the folder's packet"
                .to_owned()
                .into(),
        );
    }
    if let Some(list) = &folder.nullifiers {
        reader::verify_nullifiers(&chain, &contracts, sender, &folder.election, list)
            .await
            .map_err(err)?;
    }
    writeln!(
        out,
        "read back: identical (SHA-256 {})",
        back.record.packetSha256
    )
    .map_err(io)?;
    Ok(())
}

/// [`run`], and `write` records every mined transaction in `ledger`'s `chain_transactions` (the election's
/// spending; docs/decisions.md, "Harcamaların kaydı"), those of a write that fails half-way too. A
/// transaction that cannot be recorded (no such election in that database, …) is a warning on `out`: the
/// chain write goes on.
pub async fn run_recording(
    cmd: Command,
    settings: &Settings,
    paths: &Paths,
    ledger: Option<&PgPool>,
    confirm: &mut dyn Confirm,
    out: &mut dyn Write,
) -> Result<(), Failed> {
    let io = |e: std::io::Error| Failed::from(e.to_string());
    let err = Failed::from;
    match cmd {
        Command::Write {
            network,
            flags,
            dir,
        } => {
            // Everything that needs no network first: the policy, then (in `write`) the folder.
            let policy = Policy::new(settings, network, flags)?;
            write(&policy, &dir, settings, paths, ledger, None, confirm, out).await
        }
        Command::Read {
            network,
            writer: w,
            election,
            out: file,
        } => {
            let writer_address: Address = w
                .parse()
                .map_err(|_| "--writer: not an address".to_owned())?;
            let id = ElectionId::from_hex(&election).map_err(|e| format!("--election: {e}"))?;
            let target = settings.target(network).map_err(err)?;
            let chain = Chain::connect_with(&target.rpc_url, target.chain_id, target.fork, None)
                .await
                .map_err(err)?;
            let contracts = Contracts::load(
                &paths.deployments,
                target.chain_id,
                settings.address_overrides,
            )
            .map_err(err)?;
            let back = reader::read_packet(&chain, &contracts, writer_address, &id)
                .await
                .map_err(err)?;
            // The same fields in both profiles; only a BabyBear⁴ packet has an aggregation shape.
            let (id, tally, eligible, commitments, valid, shape) = match &back.packet {
                AnyPacket::Aggregated(p) => {
                    let r = &p.result.statement;
                    let shape = format!("{} groups of depth {}", p.groups, p.group_depth);
                    (
                        r.election_id,
                        &r.tally,
                        r.eligible,
                        r.commitments,
                        r.valid_ballots,
                        shape,
                    )
                }
                AnyPacket::Result(p) => {
                    let r = &p.result.statement;
                    let shape = "BabyBear⁸, no proof".to_owned();
                    (
                        r.election_id,
                        &r.tally,
                        r.eligible,
                        r.commitments,
                        r.valid_ballots,
                        shape,
                    )
                }
            };
            writeln!(
                out,
                "packet: {} bytes, SHA-256 {}, registered at block {}\nelection {}: tally {:?}, eligible {}, \
                 commitments {}, valid ballots {}; {shape}",
                back.bytes.len(),
                back.record.packetSha256,
                back.record.createdAt,
                id,
                tally,
                eligible,
                commitments,
                valid,
            )
            .map_err(io)?;
            let n = reader::nullifier_state(&chain, &contracts, writer_address, &id)
                .await
                .map_err(err)?;
            writeln!(
                out,
                "nullifiers: {} recorded, closed: {}, chain {}",
                n.count, n.closed, n.chain
            )
            .map_err(io)?;
            if let Some(f) = file {
                std::fs::write(&f, &back.bytes).map_err(|e| format!("{}: {e}", f.display()))?;
                writeln!(out, "written to {}", f.display()).map_err(io)?;
            }
            Ok(())
        }
        Command::Preview { dir } => {
            let folder = load_folder(&dir)?;
            let source = settings.fork_source();
            let report = preview::run(
                &source,
                None,
                PreviewInput {
                    election: &folder.election,
                    packet: folder.packet.clone(),
                    nullifiers: folder
                        .nullifiers
                        .as_deref()
                        .map(|n| (n, settings.nullifier_mode)),
                    artifacts: &paths.artifacts,
                    deployments: &paths.deployments,
                    overrides: settings.address_overrides,
                },
            )
            .await
            .map_err(err)?;
            writeln!(
                out,
                "preview of chain {} ({} rules) from block {}{}",
                report.chain_id,
                report.fork.as_str(),
                report.block,
                if report.deployed_fresh {
                    "; contracts deployed into the copy (not on that chain yet)"
                } else {
                    ""
                }
            )
            .map_err(io)?;
            print_spent(out, "packet", &report.packet).map_err(io)?;
            print_spent(out, "nullifiers", &report.nullifiers).map_err(io)?;
            writeln!(
                out,
                "total {} gas; at the network's {} now: {}",
                report.gas(),
                gwei(report.gas_price_wei),
                eth(report.cost_wei())
            )
            .map_err(io)?;
            if let Some(key) = &settings.etherscan_api_key {
                match zkv_chain::price::Etherscan::new(key.clone())
                    .eth_usd()
                    .await
                {
                    Ok(usd) => writeln!(
                        out,
                        "≈ {:.2} USD at {usd:.2} USD/ETH",
                        report.cost_wei() as f64 * 1e-18 * usd
                    )
                    .map_err(io)?,
                    Err(e) => writeln!(out, "(no USD price: {e})").map_err(io)?,
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn parses_write_with_limits() {
        let c = parse(&args(
            "write --network sepolia --budget 0.02 --max-gas-price 1.5 --yes out/r",
        ))
        .unwrap();
        assert_eq!(
            c,
            Command::Write {
                network: EthProfile::Sepolia,
                flags: Flags {
                    budget_wei: Some(20_000_000_000_000_000),
                    max_fee_wei: Some(1_500_000_000),
                    yes: true
                },
                dir: PathBuf::from("out/r"),
            }
        );
    }

    #[test]
    fn refuses_typos_missing_values_and_bad_amounts() {
        assert!(parse(&args("write --network sepolia --budgte 1 dir")).is_err());
        assert!(parse(&args("write --network sepolia --budget --yes dir")).is_err());
        assert!(parse(&args("write --network sepolia --budget -1 dir")).is_err());
        assert!(parse(&args("write --network mars dir")).is_err());
        assert!(parse(&args("write dir")).is_err());
        assert!(parse(&args("read --network anvil --writer 0x01")).is_err());
        assert!(parse(&args("publish dir")).is_err());
        assert!(parse(&args("write --network anvil a b")).is_err());
    }

    #[test]
    fn parses_read_and_preview() {
        let c = parse(&args(
            "read --network anvil --writer 0xabc --election 00ff --out p.bin",
        ))
        .unwrap();
        assert!(matches!(
            c,
            Command::Read {
                network: EthProfile::Anvil,
                out: Some(_),
                ..
            }
        ));
        assert_eq!(
            parse(&args("preview r")).unwrap(),
            Command::Preview {
                dir: PathBuf::from("r")
            }
        );
    }
}
