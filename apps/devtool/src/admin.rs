// SPDX-License-Identifier: MIT OR Apache-2.0

//! The administration's part of a scenario, with the development admin key (`make keys-dev`): the
//! manifest, its publication to e-Devlet and the voting server, the voting root and the result. Each
//! signature comes only after the same checks the administration's tool makes:
//!
//! - **voting root:** the draft tree's leaves are sorted, carry e-Devlet's permits and rebuild the root
//!   ([`check_voting_tree`]); every commitment this run saw accepted is a leaf;
//! - **result:** verifier-cli accepts the aggregator's result folder from scratch, and the draft is
//!   exactly the folder's statement (tally, receipt commitment, count).

use std::path::Path;
use std::time::{Duration, Instant};

use zkv_api::admin::PublishElectionRequest;
use zkv_api::edevlet::EligibilityRequest;
use zkv_api::images::CandidateImage;
use zkv_api::voting::{
    ElectionInfo, ElectionPhase, ResultDraft, ResultRequest, VotingRootRequest, VotingTreeDraft,
    check_voting_tree,
};
use zkv_api::{API_VERSION, ImageBytes};
use zkv_config::Config;
use zkv_core::manifest::{
    ArweaveSettings, Candidate, EthAddress, EthereumSettings, FORMAT_VERSION, ImageDigest,
    Manifest, ManifestKeys, NamedAddress, Schedule, SignedManifest, SolanaAddress, VoterCriteria,
};
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::statement::{ElectionResult, Signed};
use zkv_core::{Commitment, ElectionId};
use zkv_pq_crypto::mldsa::{PublicKey, Seed, SigningKey};

use crate::net::Net;

/// The keys of a development run: the administration's signing key and the public keys of e-Devlet
/// and the voting server, all from `make keys-dev` seeds (read with the 0600 check, never printed).
pub struct Keys {
    pub admin: SigningKey,
    pub edevlet: PublicKey,
    pub server: PublicKey,
}

/// The ML-DSA-65 key whose 32-byte seed (FIPS 204 ξ) is in the file named by `key`. The config refuses
/// a seed file other users can read; errors name the key, never the bytes.
fn seed_key(config: &Config, key: &str) -> Result<SigningKey, String> {
    let bytes = config
        .read_secret_file(key)
        .map_err(|e| e.message().to_owned())?;
    let seed = Seed::from_slice(&bytes).map_err(|_| format!("{key}: not a 32-byte seed"))?;
    SigningKey::from_seed(&seed).map_err(|_| format!("{key}: unusable seed"))
}

impl Keys {
    /// Loads the three development keys. Only the administration's signing key is kept as a signing
    /// key; for e-Devlet and the voting server devtool needs only their public keys, to check their
    /// signatures (the services sign with their own copies of the same seeds).
    pub fn load(config: &Config) -> Result<Self, String> {
        Ok(Self {
            admin: seed_key(config, "DEV_ADMIN_MLDSA_SEED_FILE")?,
            edevlet: seed_key(config, "EDEVLET_MLDSA_SEED_FILE")?
                .public_key()
                .clone(),
            server: seed_key(config, "SERVER_MLDSA_SEED_FILE")?
                .public_key()
                .clone(),
        })
    }
}

/// What a scenario's manifest is made of.
pub struct ManifestSpec {
    pub id: ElectionId,
    pub candidates: usize,
    pub tree_depth: u8,
    pub group_size: u16,
    pub schedule: Schedule,
    pub contracts: Vec<NamedAddress>,
    pub institution: EthAddress,
    pub arweave: ArweaveProfile,
    pub publisher: SolanaAddress,
    /// The fake voters' province (plate code) and the youngest age, for the voter criteria.
    pub province: u8,
}

/// The test picture of candidate `n`: the project owner's cats. Not every candidate has one, so that the
/// screens are seen with and without.
fn picture(n: usize) -> Option<&'static [u8]> {
    match n {
        1 => Some(include_bytes!(
            "../../../crates/api/fixtures/cat-orange.jpg"
        )),
        3 => Some(include_bytes!(
            "../../../crates/api/fixtures/cat-yawning.png"
        )),
        4 => Some(include_bytes!(
            "../../../crates/api/fixtures/cat-wide-yawn.jpg"
        )),
        _ => None,
    }
}

/// The manifest of a scenario, signed by the administration.
///
/// Candidates are named "Aday 1", "Aday 2", …; a blank vote is always offered (the last choice). Voters
/// must be at least 18 on the cutoff date and live in `province` (all fake voters do). The Ethereum
/// part names the local Anvil (chain id 31337), the deployed contracts and the institution's account;
/// the Arweave part names the profile and the publisher's Solana address. The three public keys let
/// anyone check every later signature against this one document.
pub fn manifest(spec: &ManifestSpec, keys: &Keys) -> Result<SignedManifest, String> {
    let m = Manifest {
        format_version: FORMAT_VERSION,
        election_id: spec.id,
        name: "devtool sahte seçmen senaryosu".into(),
        candidates: (1..=spec.candidates)
            .map(|n| Candidate {
                number: n as u32,
                name: format!("Aday {n}"),
                description: String::new(),
                image: picture(n).map(ImageDigest::of),
            })
            .collect(),
        blank_vote: true,
        voter_criteria: VoterCriteria {
            min_age: 18,
            max_age: None,
            provinces: vec![spec.province],
        },
        schedule: spec.schedule,
        tree_depth: spec.tree_depth,
        group_size: spec.group_size,
        ethereum: EthereumSettings {
            profile: EthProfile::Anvil,
            chain_id: 31_337,
            contracts: spec.contracts.clone(),
            institution_address: spec.institution,
        },
        arweave: ArweaveSettings {
            profile: spec.arweave,
            publisher: spec.publisher,
        },
        keys: ManifestKeys {
            e_devlet: keys.edevlet.clone(),
            admin: keys.admin.public_key().clone(),
            server: keys.server.clone(),
        },
    };
    m.sign(&keys.admin).map_err(|e| format!("manifest: {e}"))
}

/// Asks e-Devlet for the eligibility tree and publishes the election on the voting server.
///
/// Both are the administration's own requests, sent directly (not through the relay). Each service
/// checks the administration's signature itself; e-Devlet will build the tree at the cutoff, the voting
/// server takes the election into its schedule and publishes the manifest on Arweave. The candidates'
/// pictures go to the voting server only.
pub async fn publish(net: &Net, signed: &SignedManifest) -> Result<(), String> {
    let a = net
        .direct_post(
            &net.edevlet_identified,
            "/v1/elections",
            &EligibilityRequest {
                v: API_VERSION,
                manifest: signed.clone(),
            },
        )
        .await?;
    if !a.ok() {
        return Err(format!("e-Devlet refused the election: {}", a.code()));
    }
    let a = net
        .direct_post(
            &net.voting,
            "/v1/elections",
            &PublishElectionRequest {
                v: API_VERSION,
                manifest: signed.clone(),
                images: signed
                    .manifest
                    .candidates
                    .iter()
                    .filter_map(|c| {
                        Some(CandidateImage {
                            number: c.number,
                            data: ImageBytes(picture(c.number as usize)?.to_vec()),
                        })
                    })
                    .collect(),
            },
        )
        .await?;
    if !a.ok() {
        return Err(format!(
            "the voting server refused the election: {}",
            a.code()
        ));
    }
    Ok(())
}

/// The election's phase now.
pub async fn phase(net: &Net, id: &ElectionId) -> Result<ElectionPhase, String> {
    let a = Net::get(&net.voting, &format!("/v1/elections/{}", id.to_hex())).await?;
    if !a.ok() {
        return Err(format!("election: {}", a.code()));
    }
    Ok(a.json::<ElectionInfo>()?.phase)
}

/// Waits until the election reaches `want` (or a later phase), checking every second.
pub async fn wait_for(
    net: &Net,
    id: &ElectionId,
    want: ElectionPhase,
    limit: Duration,
) -> Result<(), String> {
    // The phases are declared in their order (registration … final), so their numbers compare.
    let order = |p: ElectionPhase| p as u8;
    let started = Instant::now();
    loop {
        let now = phase(net, id).await?;
        if order(now) >= order(want) {
            return Ok(());
        }
        if started.elapsed() > limit {
            return Err(format!(
                "the election stayed in {} (waited {} s for {})",
                now.as_str(),
                limit.as_secs(),
                want.as_str()
            ));
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Fetches `path` until it answers 200 (the voting server answers `wrong_phase` until it is ready).
async fn poll(net: &Net, path: &str, limit: Duration) -> Result<crate::net::Answer, String> {
    let started = Instant::now();
    loop {
        let a = Net::get(&net.voting, path).await?;
        if a.ok() {
            return Ok(a);
        }
        if started.elapsed() > limit {
            return Err(format!(
                "{path}: not ready after {} s ({})",
                limit.as_secs(),
                a.code()
            ));
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Checks the frozen voting tree and signs its root. Returns the number of leaves.
pub async fn sign_voting_root(
    net: &Net,
    keys: &Keys,
    id: &ElectionId,
    depth: u8,
    accepted: &[Commitment],
    limit: Duration,
) -> Result<usize, String> {
    let hex = id.to_hex();
    let a = poll(
        net,
        &format!("/v1/elections/{hex}/voting-tree/draft"),
        limit,
    )
    .await?;
    let draft: VotingTreeDraft = a.json()?;
    // The draft's leaves must be sorted and unique, each with a valid e-Devlet permit for this election,
    // and must rebuild the drafted root at the manifest's depth.
    check_voting_tree(&draft.root, &draft.leaves, id, depth, &keys.edevlet)
        .map_err(|e| format!("voting tree draft refused: {e}"))?;
    // No accepted commitment may be left out (the leaves are sorted, so a binary search finds each).
    let missing = accepted
        .iter()
        .filter(|c| {
            draft
                .leaves
                .binary_search_by(|l| l.commitment.digest().cmp(c.digest()))
                .is_err()
        })
        .count();
    if missing > 0 {
        return Err(format!(
            "{missing} accepted commitment(s) missing from the voting tree"
        ));
    }
    // Only now the root is signed and sent back; the server checks the signature and opens voting.
    let root = Signed::sign(draft.root.clone(), &keys.admin).map_err(|e| e.to_string())?;
    let a = net
        .direct_post(
            &net.voting,
            &format!("/v1/elections/{hex}/voting-root"),
            &VotingRootRequest {
                v: API_VERSION,
                root,
            },
        )
        .await?;
    if !a.ok() {
        return Err(format!("voting root refused: {}", a.code()));
    }
    Ok(draft.leaves.len())
}

/// Checks the aggregator's folder with verifier-cli and the draft against it, then signs the result.
/// Returns the signed result and the verifier's check lines.
pub async fn sign_result(
    net: &Net,
    keys: &Keys,
    id: &ElectionId,
    folder: &Path,
    limit: Duration,
) -> Result<(Signed<ElectionResult>, Vec<String>), String> {
    let hex = id.to_hex();
    let a = poll(net, &format!("/v1/elections/{hex}/result/draft"), limit).await?;
    let draft: ResultDraft = a.json()?;
    // verifier-cli checks the whole folder from scratch (manifest signature, every group and merge proof,
    // the final proof's statement against the manifest and the voting root). It is CPU work, so it runs
    // off the async threads.
    let admin_pk = keys.admin.public_key().clone();
    let dir = folder.to_path_buf();
    let report = tokio::task::spawn_blocking(move || {
        zk_pqc_voting_verifier_cli::verify_result(&dir, Some(&admin_pk), &mut |_| {})
    })
    .await
    .map_err(|_| "verifier task failed")??;
    let lines: Vec<String> = report
        .checks
        .iter()
        .map(|(what, ok, detail)| format!("{} {what} {detail}", if *ok { "ok  " } else { "FAIL" }))
        .collect();
    if !report.valid() {
        return Err(format!(
            "verifier-cli refused the result folder:\n{}",
            lines.join("\n")
        ));
    }
    // The server's draft must say exactly what the proof proves: same election, same tally, same receipt
    // commitment, and a valid-ballot count that is the tally's sum. Otherwise nothing is signed.
    let statement = report.statement.ok_or("verifier-cli: no statement")?;
    let r = &draft.result;
    if r.election_id != *id
        || r.tally != statement.tally()
        || r.receipt_commitment != statement.receipt_commitment()
        || r.valid_ballots as usize != r.tally.iter().map(|&t| t as usize).sum::<usize>()
    {
        return Err("the result draft is not the folder's proven result".into());
    }
    let signed = Signed::sign(draft.result.clone(), &keys.admin).map_err(|e| e.to_string())?;
    let a = net
        .direct_post(
            &net.voting,
            &format!("/v1/elections/{hex}/result"),
            &ResultRequest {
                v: API_VERSION,
                result: signed.clone(),
            },
        )
        .await?;
    if !a.ok() {
        return Err(format!("result signature refused: {}", a.code()));
    }
    Ok((signed, lines))
}
