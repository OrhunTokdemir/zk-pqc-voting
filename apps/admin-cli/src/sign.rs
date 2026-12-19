// SPDX-License-Identifier: MIT OR Apache-2.0

//! What is checked before the administration signs. Nothing here talks to a server or signs: each function
//! gets what a server sent and says why it must not be signed. The development tool (`apps/devtool`) runs
//! the same checks before it signs with the development key.

use std::path::Path;

use zk_pqc_voting_verifier_cli::verify_result;
use zkv_api::admin::Draft;
use zkv_api::edevlet::{EligibilityTree, verify_eligibility_tree};
use zkv_api::images::check_images;
use zkv_api::voting::{ElectionInfo, VotingTreeDraft, check_voting_tree};
use zkv_api::wide;
use zkv_config::Config;
use zkv_core::ElectionId;
use zkv_core::manifest::Manifest;
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::statement::ElectionResult;
use zkv_net::settings;
use zkv_pq_crypto::mldsa::PublicKey;

/// A drafted result of either proof profile: what the administration signs at the end of an election.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnyResult {
    /// A BabyBear⁴ election's result (narrow receipt commitment).
    Narrow(ElectionResult),
    /// A BabyBear⁸ election's result (wide receipt commitment, its own signature domain).
    Wide(zkv_core::statement::wide::ElectionResult),
}

impl AnyResult {
    pub fn election_id(&self) -> &ElectionId {
        match self {
            Self::Narrow(r) => &r.election_id,
            Self::Wide(r) => &r.election_id,
        }
    }

    pub fn tally(&self) -> &[u32] {
        match self {
            Self::Narrow(r) => &r.tally,
            Self::Wide(r) => &r.tally,
        }
    }

    pub fn eligible(&self) -> u32 {
        match self {
            Self::Narrow(r) => r.eligible,
            Self::Wide(r) => r.eligible,
        }
    }

    pub fn commitments(&self) -> u32 {
        match self {
            Self::Narrow(r) => r.commitments,
            Self::Wide(r) => r.commitments,
        }
    }

    pub fn valid_ballots(&self) -> u32 {
        match self {
            Self::Narrow(r) => r.valid_ballots,
            Self::Wide(r) => r.valid_ballots,
        }
    }

    /// No valid ballot was counted.
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Narrow(r) => r.is_empty(),
            Self::Wide(r) => r.is_empty(),
        }
    }

    /// The receipt commitment in hex (32 or 60 bytes).
    pub fn receipt_commitment_hex(&self) -> String {
        match self {
            Self::Narrow(r) => r.receipt_commitment.to_hex(),
            Self::Wide(r) => r.receipt_commitment.to_hex(),
        }
    }
}

/// What this computer knows by itself, from its own settings: nothing a server says replaces it.
#[derive(Clone)]
pub struct Trust {
    pub admin: PublicKey,
    pub e_devlet: PublicKey,
    pub server: PublicKey,
    pub eth_profile: EthProfile,
    pub arweave_profile: ArweaveProfile,
}

impl Trust {
    pub fn from_config(config: &Config) -> Result<Self, String> {
        let profile = |key: &str| config.require(key).map_err(settings::message);
        Ok(Self {
            admin: settings::admin_key(config)?,
            e_devlet: settings::edevlet_key(config)?,
            server: settings::server_key(config)?,
            eth_profile: profile("ETH_PROFILE")?
                .parse()
                .map_err(|e| format!("ETH_PROFILE: {e}"))?,
            arweave_profile: profile("ARWEAVE_PROFILE")?
                .parse()
                .map_err(|e| format!("ARWEAVE_PROFILE: {e}"))?,
        })
    }

    /// The manifest is valid and names exactly the keys and networks of this computer's settings. With
    /// another e-Devlet key in it, someone else would decide who may vote.
    pub fn check_manifest(&self, m: &Manifest) -> Result<(), String> {
        m.validate().map_err(|e| e.to_string())?;
        for (who, named, own) in [
            ("the administration", &m.keys.admin, &self.admin),
            ("e-Devlet", &m.keys.e_devlet, &self.e_devlet),
            ("the voting server", &m.keys.server, &self.server),
        ] {
            if named != own {
                return Err(format!(
                    "the manifest names another key for {who} than this computer's settings"
                ));
            }
        }
        if m.ethereum.profile != self.eth_profile || m.arweave.profile != self.arweave_profile {
            return Err(format!(
                "the manifest is for {} and {}, this computer's settings for {} and {}",
                m.ethereum.profile.as_str(),
                m.arweave.profile.as_str(),
                self.eth_profile.as_str(),
                self.arweave_profile.as_str()
            ));
        }
        Ok(())
    }
}

/// A draft may become the election `id`: valid, with this computer's keys and networks, with exactly the
/// pictures it names, and with a registration cutoff still ahead of `now`.
pub fn check_draft(draft: &Draft, id: &ElectionId, trust: &Trust, now: u64) -> Result<(), String> {
    if &draft.manifest.election_id != id {
        return Err("the server sent another election's draft".into());
    }
    trust.check_manifest(&draft.manifest)?;
    check_images(&draft.manifest, &draft.images).map_err(|e| e.to_string())?;
    if draft.manifest.schedule.registration_cutoff <= now {
        return Err("the registration cutoff has already passed; make a new draft".into());
    }
    Ok(())
}

/// The manifest of the published election `id`, which the administration itself signed.
pub fn check_published<'a>(
    info: &'a ElectionInfo,
    id: &ElectionId,
    trust: &Trust,
) -> Result<&'a Manifest, String> {
    let manifest = info
        .manifest
        .verify(&trust.admin)
        .map_err(|e| format!("the published manifest: {e}"))?;
    if &manifest.election_id != id {
        return Err("the server sent another election".into());
    }
    trust.check_manifest(manifest)?;
    Ok(manifest)
}

/// How many voters e-Devlet counted as eligible: the leaves of its signed tree, rebuilt here.
pub fn check_eligibility(
    tree: &EligibilityTree,
    id: &ElectionId,
    depth: u8,
    e_devlet: &PublicKey,
) -> Result<u32, String> {
    verify_eligibility_tree(tree, e_devlet, id, depth)
        .map_err(|e| format!("e-Devlet's list of eligible voters: {e}"))?;
    Ok(tree.root.statement.leaf_count)
}

/// [`check_eligibility`] for a BabyBear⁸ election's tree (wide leaves).
pub fn check_eligibility_wide(
    tree: &wide::EligibilityTree,
    id: &ElectionId,
    depth: u8,
    e_devlet: &PublicKey,
) -> Result<u32, String> {
    wide::verify_eligibility_tree(tree, e_devlet, id, depth)
        .map_err(|e| format!("e-Devlet's list of eligible voters: {e}"))?;
    Ok(tree.root.statement.leaf_count)
}

/// The frozen voting tree may be signed: its leaves are sorted and unique, each carries e-Devlet's permit for
/// this election, and they rebuild exactly the drafted root.
pub fn check_voting_root(
    draft: &VotingTreeDraft,
    id: &ElectionId,
    depth: u8,
    e_devlet: &PublicKey,
) -> Result<(), String> {
    check_voting_tree(&draft.root, &draft.leaves, id, depth, e_devlet)
        .map_err(|e| format!("the voting tree: {e}"))
}

/// [`check_voting_root`] for a BabyBear⁸ election: every leaf a wide C_e with e-Devlet's wide permit.
pub fn check_voting_root_wide(
    draft: &wide::VotingTreeDraft,
    id: &ElectionId,
    depth: u8,
    e_devlet: &PublicKey,
) -> Result<(), String> {
    wide::check_voting_tree(&draft.root, &draft.leaves, id, depth, e_devlet)
        .map_err(|e| format!("the voting tree: {e}"))
}

/// The drafted result may be signed. `folder` is verified from scratch (manifest, voting root, every group
/// and merge proof, the final statement, or the empty ballot list) and **recounted**: every counted ballot's
/// own proof, in both profiles (docs/decisions.md, "Faz 11b"; a BabyBear⁸ election has nothing else). It must
/// belong to `manifest`, and the draft must say exactly what it shows, with the totals of the two signed trees.
/// CPU work of seconds to minutes. `log` gets the verifier's lines as they come; the returned ones are its
/// checks.
pub fn check_result(
    folder: &Path,
    manifest: &Manifest,
    draft: &AnyResult,
    eligible: u32,
    log: &mut dyn FnMut(&str),
) -> Result<Vec<String>, String> {
    let report = verify_result(folder, Some(&manifest.keys.admin), log)
        .map_err(|e| format!("the result folder: {e}"))?;
    let lines: Vec<String> = report
        .checks
        .iter()
        .map(|(what, ok, detail)| {
            let verdict = if *ok { "ok  " } else { "FAIL" };
            format!("{verdict} {what} {detail}").trim_end().to_owned()
        })
        .collect();
    if !report.valid() {
        return Err(format!(
            "the result folder was refused:\n{}",
            lines.join("\n")
        ));
    }
    if report.manifest.as_ref() != Some(manifest) {
        return Err("the result folder belongs to another manifest".into());
    }
    let recounted = report.recounted();
    let outcome = report.outcome.ok_or("the result folder shows no outcome")?;
    // Counted ballots are signed only after every one of them was verified here, on its own (PR #484 does not
    // reach this check; docs/proof-profiles.md).
    if outcome.valid_ballots > 0 && !recounted {
        return Err("the result folder was not recounted ballot by ballot".into());
    }
    let same = match draft {
        AnyResult::Narrow(r) => outcome.matches(r, &manifest.election_id),
        AnyResult::Wide(r) => outcome.matches_wide(r, &manifest.election_id),
    };
    if !same {
        return Err("the drafted result is not the result folder's".into());
    }
    let prepared = report
        .prepared
        .ok_or("the result folder has no voting root")?;
    if draft.commitments() != prepared || draft.eligible() != eligible {
        return Err(format!(
            "the drafted totals ({} eligible, {} prepared) are not those of the signed trees ({eligible}, \
             {prepared})",
            draft.eligible(),
            draft.commitments()
        ));
    }
    Ok(lines)
}
