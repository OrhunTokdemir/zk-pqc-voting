// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a run does differently in the two proof profiles (docs/decisions.md, "Faz 11b").
//!
//! The fake voters' devices, the survey and the scenario are written once, generic over the profile `P`:
//! the voter's values, request bodies and checks come from `zkv_api::profile::VoterProfile` (the voter
//! application's own), the proofs from `zkv_circuits::voter::VoterProofs`. [`Run`] adds what only devtool
//! needs: the items it expects on Arweave, the ballot list, the receipt commitment it rebuilds and the
//! fields of the signed result it compares.
//!
//! - **BabyBear⁴** ([`Narrow`]): the ballot proofs are aggregated in groups; the folder has the layer
//!   proofs, and the receipt commitment folds the groups' receipt roots.
//! - **BabyBear⁸** ([`Wide`]): no aggregation; the count verifies every ballot proof on its own, the receipt
//!   commitment folds the receipts one by one, and Arweave gets no layer proof.

use std::path::Path;

use zkv_api::admin::SignedResult;
use zkv_api::profile::VoterProfile;
pub use zkv_api::profile::{Narrow, Wide};
use zkv_api::publication::{Kind, Part};
use zkv_api::{API_VERSION, ProofBytes};
use zkv_circuits::voter::VoterProofs;
use zkv_core::manifest::ProofProfile;
use zkv_core::statement::Signed;
use zkv_core::{ElectionId, Vote};

use crate::arweave::ItemKey;

/// The fields of a signed result that the end checks compare, in either profile.
pub struct ResultView<'a, D> {
    pub tally: &'a [u32],
    pub eligible: u32,
    pub commitments: u32,
    pub valid_ballots: u32,
    pub receipt_commitment: &'a D,
}

/// A proof profile as devtool runs it. See the module documentation.
pub trait Run: VoterProfile + VoterProofs {
    /// The `--profile` value and the summary's name for it.
    const KEY: &'static str;

    /// The manifest's profile of a run (`group_size` is BabyBear⁴'s only).
    fn proof_profile(group_size: u16) -> ProofProfile;

    /// A permit statement on `commitment`: the `unsigned` injection signs it with a key e-Devlet does
    /// not have.
    fn permit(election: ElectionId, commitment: Self::Commitment) -> Self::Permit;

    /// The canonical bytes of the `ballot-proof` item the system must publish for a counted ballot:
    /// exactly what the device sent.
    fn ballot_item(
        election: ElectionId,
        nullifier: Self::Nullifier,
        vote: Vote,
        proof: Vec<u8>,
    ) -> Vec<u8>;

    /// The canonical bytes of the ballot list of `entries` (any order; it sorts them by N_e).
    fn ballot_list(
        election: ElectionId,
        entries: &[(Self::Nullifier, Vote)],
    ) -> Result<Vec<u8>, String>;

    /// A published ballot list of `election`: its (N_e, vote) entries, ascending by N_e.
    fn read_ballot_list(
        bytes: &[u8],
        election: &ElectionId,
    ) -> Result<Vec<(Self::Nullifier, Vote)>, String>;

    /// How the `ballot-proof` item of `nullifier` is named.
    fn ballot_part(nullifier: &Self::Nullifier) -> Part;

    /// The receipt commitment anyone rebuilds from the published `entries` (ascending N_e), and a short
    /// note for the check's row. BabyBear⁴ reads the folder's group depth.
    fn rebuilt_receipt_commitment(
        entries: &[(Self::Nullifier, Vote)],
        folder: &Path,
    ) -> Result<(Self::Digest, String), String>;

    /// The Arweave items below the final packet, as the result folder holds them: BabyBear⁴'s layer
    /// proofs (when there is more than one group); none in BabyBear⁸.
    fn layer_items(folder: &Path, election: &ElectionId)
    -> Result<Vec<(ItemKey, Vec<u8>)>, String>;

    /// Whether a (verified) receipt names `election` and its receipt leaf is the one of its N_e and vote.
    fn receipt_fits(receipt: &Self::Receipt, election: &ElectionId) -> bool;

    /// This profile's signed result, if `signed` is one.
    fn signed_result(signed: SignedResult) -> Option<Signed<Self::ElectionResult>>;

    /// The result's fields the end checks compare.
    fn result_view(result: &Self::ElectionResult) -> ResultView<'_, Self::Digest>;
}

impl Run for Narrow {
    const KEY: &'static str = "babybear4";

    fn proof_profile(group_size: u16) -> ProofProfile {
        ProofProfile::BabyBear4 { group_size }
    }

    fn permit(election: ElectionId, commitment: Self::Commitment) -> Self::Permit {
        zkv_core::statement::Permit {
            election_id: election,
            commitment,
        }
    }

    fn receipt_fits(receipt: &Self::Receipt, election: &ElectionId) -> bool {
        receipt.election_id == *election && receipt.is_consistent()
    }

    fn ballot_item(
        election: ElectionId,
        nullifier: Self::Nullifier,
        vote: Vote,
        proof: Vec<u8>,
    ) -> Vec<u8> {
        zkv_api::publication::BallotProofItem {
            v: API_VERSION,
            election_id: election,
            nullifier,
            vote,
            proof: ProofBytes(proof),
        }
        .to_bytes()
    }

    fn ballot_list(
        election: ElectionId,
        entries: &[(Self::Nullifier, Vote)],
    ) -> Result<Vec<u8>, String> {
        use zkv_api::publication::{BallotEntry, BallotList};
        let entries = entries
            .iter()
            .map(|&(nullifier, vote)| BallotEntry { nullifier, vote })
            .collect();
        Ok(BallotList::new(election, entries)
            .map_err(|e| e.to_string())?
            .to_bytes())
    }

    fn read_ballot_list(
        bytes: &[u8],
        election: &ElectionId,
    ) -> Result<Vec<(Self::Nullifier, Vote)>, String> {
        let list =
            zkv_api::publication::BallotList::from_bytes(bytes).map_err(|e| e.to_string())?;
        if list.election_id != *election {
            return Err("the ballot list names another election".into());
        }
        Ok(list.pairs())
    }

    fn ballot_part(nullifier: &Self::Nullifier) -> Part {
        Part::Ballot(*nullifier)
    }

    fn rebuilt_receipt_commitment(
        entries: &[(Self::Nullifier, Vote)],
        folder: &Path,
    ) -> Result<(Self::Digest, String), String> {
        use zkv_circuits::publish::{ELECTION, ElectionFile};
        use zkv_circuits::receipts::{Receipts, receipt_commitment};
        let file: ElectionFile = serde_json::from_slice(
            &std::fs::read(folder.join(ELECTION)).map_err(|e| format!("{ELECTION}: {e}"))?,
        )
        .map_err(|e| format!("{ELECTION}: {e}"))?;
        // The ballots in groups of 2^group_depth, each group's receipt root, folded.
        let slots = 1usize << file.group_depth;
        let roots = entries
            .chunks(slots)
            .map(|g| Receipts::padded(g, slots).map(|r| r.root()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok((
            receipt_commitment(&roots),
            format!("{} oy, {} grup", entries.len(), file.groups),
        ))
    }

    fn layer_items(
        folder: &Path,
        election: &ElectionId,
    ) -> Result<Vec<(ItemKey, Vec<u8>)>, String> {
        use zk_pqc_voting_aggregator::worker::layer_item;
        use zkv_circuits::merge::layers;
        use zkv_circuits::publish::{ELECTION, ElectionFile};
        let file: ElectionFile = serde_json::from_slice(
            &std::fs::read(folder.join(ELECTION)).map_err(|e| format!("{ELECTION}: {e}"))?,
        )
        .map_err(|e| format!("{ELECTION}: {e}"))?;
        if file.groups <= 1 {
            return Ok(Vec::new());
        }
        layers(file.groups)
            .into_iter()
            .map(|place| {
                let item = layer_item(folder, election, place)?;
                Ok(((Kind::LayerProof, Part::Layer(item.layer)), item.to_bytes()))
            })
            .collect()
    }

    fn signed_result(signed: SignedResult) -> Option<Signed<Self::ElectionResult>> {
        match signed {
            SignedResult::Narrow(s) => Some(s),
            SignedResult::Wide(_) => None,
        }
    }

    fn result_view(r: &Self::ElectionResult) -> ResultView<'_, Self::Digest> {
        ResultView {
            tally: &r.tally,
            eligible: r.eligible,
            commitments: r.commitments,
            valid_ballots: r.valid_ballots,
            receipt_commitment: &r.receipt_commitment,
        }
    }
}

impl Run for Wide {
    const KEY: &'static str = "babybear8";

    fn proof_profile(_group_size: u16) -> ProofProfile {
        ProofProfile::BabyBear8
    }

    fn permit(election: ElectionId, commitment: Self::Commitment) -> Self::Permit {
        zkv_core::statement::wide::Permit {
            election_id: election,
            commitment,
        }
    }

    fn receipt_fits(receipt: &Self::Receipt, election: &ElectionId) -> bool {
        receipt.election_id == *election && receipt.is_consistent()
    }

    fn ballot_item(
        election: ElectionId,
        nullifier: Self::Nullifier,
        vote: Vote,
        proof: Vec<u8>,
    ) -> Vec<u8> {
        zkv_api::wide::BallotProofItem {
            v: API_VERSION,
            election_id: election,
            nullifier,
            vote,
            proof: ProofBytes(proof),
        }
        .to_bytes()
    }

    fn ballot_list(
        election: ElectionId,
        entries: &[(Self::Nullifier, Vote)],
    ) -> Result<Vec<u8>, String> {
        use zkv_api::wide::{BallotEntry, BallotList};
        let entries = entries
            .iter()
            .map(|&(nullifier, vote)| BallotEntry { nullifier, vote })
            .collect();
        Ok(BallotList::new(election, entries)
            .map_err(|e| e.to_string())?
            .to_bytes())
    }

    fn read_ballot_list(
        bytes: &[u8],
        election: &ElectionId,
    ) -> Result<Vec<(Self::Nullifier, Vote)>, String> {
        let list = zkv_api::wide::BallotList::from_bytes(bytes).map_err(|e| e.to_string())?;
        if list.election_id != *election {
            return Err("the ballot list names another election".into());
        }
        Ok(list.entries.iter().map(|e| (e.nullifier, e.vote)).collect())
    }

    fn ballot_part(nullifier: &Self::Nullifier) -> Part {
        Part::BallotWide(*nullifier)
    }

    fn rebuilt_receipt_commitment(
        entries: &[(Self::Nullifier, Vote)],
        _folder: &Path,
    ) -> Result<(Self::Digest, String), String> {
        // No groups: the receipt leaves themselves are folded, in the list's order.
        Ok((
            zkv_circuits::receipts::wide_receipt_commitment(entries),
            format!("{} oy, grupsuz (BabyBear⁸)", entries.len()),
        ))
    }

    fn layer_items(
        _folder: &Path,
        _election: &ElectionId,
    ) -> Result<Vec<(ItemKey, Vec<u8>)>, String> {
        Ok(Vec::new())
    }

    fn signed_result(signed: SignedResult) -> Option<Signed<Self::ElectionResult>> {
        match signed {
            SignedResult::Wide(s) => Some(s),
            SignedResult::Narrow(_) => None,
        }
    }

    fn result_view(r: &Self::ElectionResult) -> ResultView<'_, Self::Digest> {
        ResultView {
            tally: &r.tally,
            eligible: r.eligible,
            commitments: r.commitments,
            valid_ballots: r.valid_ballots,
            receipt_commitment: &r.receipt_commitment,
        }
    }
}
