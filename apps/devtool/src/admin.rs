// SPDX-License-Identifier: MIT OR Apache-2.0

//! The administration's part of a scenario, with the development admin key (`make keys-dev`): the
//! manifest, its publication to e-Devlet and the voting server, the voting root and the result. Each
//! signature comes only after the checks of the administration's own tool (`apps/admin-cli`, module
//! `sign`):
//!
//! - **voting root:** the draft tree's leaves are sorted, carry e-Devlet's permits and rebuild the root;
//!   here also: every commitment this run saw accepted is a leaf;
//! - **result:** verifier-cli accepts the aggregator's result folder from scratch (in BabyBear⁸ the count's
//!   folder, every ballot proof verified again), and the draft is exactly what it shows (tally, receipt
//!   commitment, counts).
//!
//! In a BabyBear⁸ election the root and the result are the wide statements (docs/decisions.md, "Faz 11b"):
//! the manifest's profile decides which drafts are read, checked and signed.

use std::path::Path;
use std::time::{Duration, Instant};

use zk_pqc_voting_admin_cli::sign::{
    AnyResult, check_result, check_voting_root, check_voting_root_wide,
};
use zkv_api::admin::{PublishElectionRequest, SignedResult};
use zkv_api::edevlet::EligibilityRequest;
use zkv_api::images::CandidateImage;
use zkv_api::voting::{
    ElectionInfo, ElectionPhase, ResultDraft, ResultRequest, VotingRootRequest, VotingTreeDraft,
};
use zkv_api::wide;
use zkv_api::{API_VERSION, ImageBytes};
use zkv_config::Config;
use zkv_core::ElectionId;
use zkv_core::manifest::{
    ArweaveSettings, Candidate, EthAddress, EthereumSettings, FORMAT_VERSION, ImageDigest,
    Manifest, ManifestKeys, NamedAddress, ProofProfile, Schedule, SignedManifest, SolanaAddress,
    VoterCriteria,
};
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::statement::Signed;
use zkv_net::settings::signing_key;
use zkv_pq_crypto::mldsa::{PublicKey, SigningKey};

use crate::net::Net;

/// The keys of a development run: the administration's signing key and the public keys of e-Devlet
/// and the voting server, all from `make keys-dev` seeds (read with the 0600 check, never printed).
pub struct Keys {
    pub admin: SigningKey,
    pub edevlet: PublicKey,
    pub server: PublicKey,
}

impl Keys {
    /// Loads the three development keys. Only the administration's signing key is kept as a signing
    /// key; for e-Devlet and the voting server devtool needs only their public keys, to check their
    /// signatures (the services sign with their own copies of the same seeds).
    pub fn load(config: &Config) -> Result<Self, String> {
        Ok(Self {
            admin: signing_key(config, "DEV_ADMIN_MLDSA_SEED_FILE")?,
            edevlet: signing_key(config, "EDEVLET_MLDSA_SEED_FILE")?
                .public_key()
                .clone(),
            server: signing_key(config, "SERVER_MLDSA_SEED_FILE")?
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
    /// BabyBear⁴ with its group size, or BabyBear⁸.
    pub proof_profile: ProofProfile,
    pub schedule: Schedule,
    /// `anvil` or `sepolia` (args.rs), with that network's chain id.
    pub ethereum: EthProfile,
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
/// part names the network (the local Anvil or Sepolia), the deployed contracts and the institution's account;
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
        proof_profile: spec.proof_profile,
        ethereum: EthereumSettings {
            profile: spec.ethereum,
            chain_id: spec.ethereum.allowed_chain_ids()[0],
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

/// What the voting server publishes about the election now.
pub async fn info(net: &Net, id: &ElectionId) -> Result<ElectionInfo, String> {
    let a = Net::get(&net.voting, &format!("/v1/elections/{}", id.to_hex())).await?;
    if !a.ok() {
        return Err(format!("election: {}", a.code()));
    }
    a.json()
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
        let now = info(net, id).await?.phase;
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
pub async fn poll(net: &Net, path: &str, limit: Duration) -> Result<crate::net::Answer, String> {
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

/// Checks the frozen voting tree and signs its root. `accepted` are the canonical bytes of the C_e this run
/// saw accepted (32 or 60 bytes, the election's profile's): each must be a leaf.
pub async fn sign_voting_root(
    net: &Net,
    keys: &Keys,
    manifest: &Manifest,
    accepted: &[Vec<u8>],
    limit: Duration,
) -> Result<(), String> {
    let id = &manifest.election_id;
    let depth = manifest.tree_depth;
    let hex = id.to_hex();
    let a = poll(
        net,
        &format!("/v1/elections/{hex}/voting-tree/draft"),
        limit,
    )
    .await?;
    // The draft's leaves as bytes, checked with the profile's own rules first; the signed body is the
    // profile's request with the administration's signature on exactly the drafted root.
    let (leaves, body) = if manifest.proof_profile == ProofProfile::BabyBear8 {
        let draft: wide::VotingTreeDraft = a.json()?;
        check_voting_root_wide(&draft, id, depth, &keys.edevlet)?;
        let leaves: Vec<Vec<u8>> = draft
            .leaves
            .iter()
            .map(|l| l.commitment.digest().to_bytes().to_vec())
            .collect();
        let root = Signed::sign(draft.root, &keys.admin).map_err(|e| e.to_string())?;
        let body = serde_json::to_value(wide::VotingRootRequest {
            v: API_VERSION,
            root,
        });
        (leaves, body)
    } else {
        let draft: VotingTreeDraft = a.json()?;
        check_voting_root(&draft, id, depth, &keys.edevlet)?;
        let leaves: Vec<Vec<u8>> = draft
            .leaves
            .iter()
            .map(|l| l.commitment.digest().to_bytes().to_vec())
            .collect();
        let root = Signed::sign(draft.root, &keys.admin).map_err(|e| e.to_string())?;
        let body = serde_json::to_value(VotingRootRequest {
            v: API_VERSION,
            root,
        });
        (leaves, body)
    };
    let body = body.map_err(|e| e.to_string())?;
    let missing = accepted.iter().filter(|c| !leaves.contains(c)).count();
    if missing > 0 {
        return Err(format!(
            "{missing} accepted commitment(s) missing from the voting tree"
        ));
    }
    let a = net
        .direct_post(
            &net.voting,
            &format!("/v1/elections/{hex}/voting-root"),
            &body,
        )
        .await?;
    if !a.ok() {
        return Err(format!("voting root refused: {}", a.code()));
    }
    Ok(())
}

/// Checks the aggregator's folder and the draft against it, then signs the result. `eligible` is the number
/// of leaves of e-Devlet's signed tree. Returns the signed result (of the manifest's profile) and the
/// verifier's check lines.
pub async fn sign_result(
    net: &Net,
    keys: &Keys,
    manifest: &Manifest,
    folder: &Path,
    eligible: u32,
    limit: Duration,
) -> Result<(SignedResult, Vec<String>), String> {
    let hex = manifest.election_id.to_hex();
    let a = poll(net, &format!("/v1/elections/{hex}/result/draft"), limit).await?;
    let draft = if manifest.proof_profile == ProofProfile::BabyBear8 {
        AnyResult::Wide(a.json::<wide::ResultDraft>()?.result)
    } else {
        AnyResult::Narrow(a.json::<ResultDraft>()?.result)
    };
    let (dir, checked_manifest, result) = (folder.to_path_buf(), manifest.clone(), draft.clone());
    let lines = tokio::task::spawn_blocking(move || {
        check_result(&dir, &checked_manifest, &result, eligible, &mut |_| {})
    })
    .await
    .map_err(|_| "verifier task failed")??;
    let (signed, body) = match draft {
        AnyResult::Narrow(r) => {
            let signed = Signed::sign(r, &keys.admin).map_err(|e| e.to_string())?;
            let body = serde_json::to_value(ResultRequest {
                v: API_VERSION,
                result: signed.clone(),
            });
            (SignedResult::Narrow(signed), body)
        }
        AnyResult::Wide(r) => {
            let signed = Signed::sign(r, &keys.admin).map_err(|e| e.to_string())?;
            let body = serde_json::to_value(wide::ResultRequest {
                v: API_VERSION,
                result: signed.clone(),
            });
            (SignedResult::Wide(signed), body)
        }
    };
    let body = body.map_err(|e| e.to_string())?;
    let a = net
        .direct_post(&net.voting, &format!("/v1/elections/{hex}/result"), &body)
        .await?;
    if !a.ok() {
        return Err(format!("result signature refused: {}", a.code()));
    }
    Ok((signed, lines))
}
