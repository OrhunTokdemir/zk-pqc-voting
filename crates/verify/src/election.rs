// SPDX-License-Identifier: MIT OR Apache-2.0

//! The checks themselves. [`Verification::open`] reads everything but the proofs and compares it; the recount
//! and the final proof are separate steps, because they download more and take longer, and a page shows the
//! voter's own ballot before them.

use futures_util::{StreamExt as _, stream};
use zkv_api::API_VERSION;
use zkv_api::edevlet::{EligibilityTree, verify_eligibility_tree};
use zkv_api::publication::{BallotList, BallotProofItem, Kind, Part};
use zkv_api::voting::{
    ResultResponse, VotingTree, verify_preparation_end, verify_result, verify_voting_tree,
};
use zkv_circuits::ballot::{Ballot, ElectionShape, verify_ballots};
use zkv_circuits::receipts::{Receipts, receipt_commitment};
use zkv_core::codec::from_canonical_bytes;
use zkv_core::field::Digest;
use zkv_core::manifest::{Manifest, SignedManifest};
use zkv_core::statement::{PreparationEnd, Receipt, Signed};
use zkv_core::{ChainPacket, ElectionId, Nullifier, Vote};
use zkv_pq_crypto::mldsa::PublicKey;

use crate::arweave::{Archive, Catalog, Entry, owner_address};
use crate::ethereum::{Reader, nullifier_chain};
use crate::{Check, CheckId, Event, Fault, Observer, Problem, Report, Transport};

/// The publisher's items listed by [`Verification::open`] (the manifest, which names the publisher, is found
/// before).
const RECORDS: [Kind; 6] = [
    Kind::EligibilityTree,
    Kind::PreparationEnd,
    Kind::VotingTree,
    Kind::BallotList,
    Kind::LayerProof,
    Kind::AggregateProof,
];
/// Ballot proofs downloaded and verified together: enough to keep every core busy, few enough (~8 MB) for a
/// browser.
const BATCH: usize = 64;
/// Items downloaded at once.
pub(crate) const DOWNLOADS: usize = 8;

/// What the published list says about one N_e. Found on the device, from the whole list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    /// Counted, with this vote.
    Counted(Vote),
    /// A receipt the server signed for one vote, but the list has another: evidence for a complaint.
    CountedDifferently { receipt: Vote, listed: Vote },
    /// Not in the list.
    Missing,
}

/// One election's verification.
pub struct Verification<'t, T> {
    pub(crate) transport: &'t T,
    pub(crate) election: ElectionId,
    pub report: Report,
    pub(crate) found: Option<Found>,
}

/// What the records gave so far. `None`: its check did not pass.
#[cfg_attr(not(feature = "aggregation"), allow(dead_code))] // two fields are for the final proof
pub(crate) struct Found {
    pub manifest: Manifest,
    owner: String,
    pub catalog: Catalog,
    /// What the proofs are about; needs the signed voting root.
    pub shape: Option<ElectionShape>,
    pub list: Option<BallotList>,
    /// The packet whose signature and numbers passed [`CheckId::Result`].
    pub packet: Option<ChainPacket>,
}

/// Shorthand for a failed comparison.
fn mismatch(what: impl Into<String>) -> Fault {
    Fault::new(Problem::Mismatch, what)
}

pub(crate) fn depends(on: &str) -> Fault {
    Fault::new(Problem::Depends, format!("needs {on}, which did not pass"))
}

impl<'t, T: Transport> Verification<'t, T> {
    /// Finds the election's manifest under the pinned `admin` key and runs every check that needs no proof.
    pub async fn open(
        transport: &'t T,
        election: &ElectionId,
        admin: &PublicKey,
        on: Observer<'_>,
    ) -> Self {
        let mut v = Self {
            transport,
            election: *election,
            report: Report::default(),
            found: None,
        };
        let archive = Archive::new(transport, election);

        on(Event::Started(CheckId::Manifest));
        let manifest = find_manifest(&archive, election, admin).await;
        let manifest = match manifest {
            Ok(m) => m,
            Err(f) => {
                v.finish(CheckId::Manifest, Err(f), on);
                return v;
            }
        };
        let name = manifest.name.clone();
        v.report.manifest = Some(manifest.clone());
        v.finish(CheckId::Manifest, Ok(name), on);

        // From here on only the publisher the manifest names.
        let owner = owner_address(&manifest.arweave.publisher);
        let mut records = Records {
            listed: archive.list(Some(&owner), &RECORDS).await.map(Catalog::new),
            archive: &archive,
        };

        on(Event::Started(CheckId::EligibilityTree));
        let eligible = records.eligibility(&manifest).await;
        let eligible = v.keep(CheckId::EligibilityTree, eligible, on, |n| {
            format!("{n} eligible voters")
        });

        if records.may_have(Kind::PreparationEnd) {
            on(Event::Started(CheckId::PreparationEnd));
            let end = records.preparation_end(&manifest).await;
            v.keep(CheckId::PreparationEnd, end, on, |at| {
                format!("ended at Unix time {at}")
            });
        }

        on(Event::Started(CheckId::VotingTree));
        let voting = records.voting_tree(&manifest).await;
        let voting = v.keep(CheckId::VotingTree, voting, on, |(_, n)| {
            format!("{n} commitments")
        });

        on(Event::Started(CheckId::BallotList));
        let list = records.ballot_list(&manifest).await;
        let list = v.keep(CheckId::BallotList, list, on, |l| {
            format!("{} counted ballots", l.entries.len())
        });

        // The packet, from both places it is published.
        on(Event::Started(CheckId::EthereumPacket));
        let ethereum = Reader::new(transport, &manifest.ethereum, election);
        let on_chain = match ethereum.check_chain().await {
            Ok(()) => ethereum.packet().await,
            Err(f) => Err(f),
        };
        let archived = records.bytes(Kind::AggregateProof).await;
        // Whichever copy arrived carries the signed result; that the two are equal is its own check.
        let packet = on_chain.as_ref().or(archived.as_ref()).ok().cloned();
        let same = on_chain.and_then(|c| {
            if c == archived? {
                Ok(format!("{} bytes", c.len()))
            } else {
                Err(mismatch("the packets on Ethereum and Arweave differ"))
            }
        });
        v.finish(CheckId::EthereumPacket, same, on);

        on(Event::Started(CheckId::Result));
        let result = match &packet {
            Some(bytes) => check_result(bytes, &manifest, eligible, voting.as_ref(), list.as_ref()),
            None => Err(depends("the result packet")),
        };
        if let Ok(p) = &result {
            v.report.result = Some(p.result.statement.clone());
        }
        let packet = v.keep(CheckId::Result, result, on, |p| {
            format!("{} valid ballots", p.result.statement.valid_ballots)
        });

        on(Event::Started(CheckId::EthereumNullifiers));
        let recorded = match &list {
            Some(list) => match ethereum.check_chain().await {
                Ok(()) => ethereum
                    .nullifiers()
                    .await
                    .and_then(|r| check_nullifiers(r, list)),
                Err(f) => Err(f),
            },
            None => Err(depends("the ballot list")),
        };
        v.finish(CheckId::EthereumNullifiers, recorded, on);

        let shape = voting.map(|(root, _)| ElectionShape {
            voting_root: root,
            election_id: *election,
            tree_depth: usize::from(manifest.tree_depth),
            choices: manifest.choice_count(),
        });
        v.found = Some(Found {
            catalog: records.listed.unwrap_or_default(),
            manifest,
            owner,
            shape,
            list,
            packet,
        });
        v
    }

    /// Records a check's outcome and tells the observer.
    pub(crate) fn finish(&mut self, id: CheckId, outcome: Result<String, Fault>, on: Observer<'_>) {
        let check = Check::of(id, outcome);
        on(Event::Finished(&check));
        self.report.add(check);
    }

    /// [`Self::finish`] for a check that yields something later checks use.
    fn keep<V>(
        &mut self,
        id: CheckId,
        outcome: Result<V, Fault>,
        on: Observer<'_>,
        detail: impl FnOnce(&V) -> String,
    ) -> Option<V> {
        match outcome {
            Ok(value) => {
                self.finish(id, Ok(detail(&value)), on);
                Some(value)
            }
            Err(f) => {
                self.finish(id, Err(f), on);
                None
            }
        }
    }

    /// How many ballots a [`Self::recount`] downloads (about 120 KB each); `None` without a valid list.
    pub fn ballots(&self) -> Option<usize> {
        Some(self.found.as_ref()?.list.as_ref()?.entries.len())
    }

    /// What the list says about `nullifier`; `None` if there is no list to rely on. The list itself is not
    /// signed: it counts only once the signed result was found to equal it ([`CheckId::Result`]). Nothing is
    /// sent.
    pub fn own_ballot(&self, nullifier: &Nullifier) -> Option<Own> {
        let found = self.found.as_ref()?;
        found.packet.as_ref()?;
        let list = found.list.as_ref()?;
        Some(list.vote_of(nullifier).map_or(Own::Missing, Own::Counted))
    }

    /// [`Self::own_ballot`] for a receipt (the JSON file the voter application saves). The server's
    /// signature is checked first, with the key in the manifest: a valid receipt that the list contradicts
    /// is evidence against the count.
    pub fn own_receipt(&self, file: &[u8]) -> Result<Own, Fault> {
        let found = self.found.as_ref().ok_or_else(|| depends("the manifest"))?;
        let signed: Signed<Receipt> = serde_json::from_slice(file)
            .map_err(|_| Fault::new(Problem::Malformed, "the file is not a receipt"))?;
        let receipt = signed.verify(&found.manifest.keys.server).map_err(|_| {
            Fault::new(
                Problem::BadSignature,
                "the election's server did not sign this receipt",
            )
        })?;
        if receipt.election_id != self.election || !receipt.is_consistent() {
            return Err(mismatch("the receipt is of another election"));
        }
        match self.own_ballot(&receipt.nullifier) {
            None => Err(depends("the ballot list and the signed result")),
            Some(Own::Counted(listed)) if listed != receipt.vote => Ok(Own::CountedDifferently {
                receipt: receipt.vote,
                listed,
            }),
            Some(own) => Ok(own),
        }
    }

    /// The full recount: every counted ballot's proof, downloaded and verified against the signed voting
    /// root. With the list's sums (checked by [`Self::open`]) this is the whole count again, without the
    /// aggregate proof.
    pub async fn recount(&mut self, on: Observer<'_>) {
        let check = self.count(on).await;
        self.report.add(check);
    }

    /// [`Self::recount`] that leaves adding to the report to the caller ([`Report::add`]). It takes minutes
    /// for a large election, and a page goes on answering the voter meanwhile.
    pub async fn count(&self, on: Observer<'_>) -> Check {
        on(Event::Started(CheckId::Recount));
        let check = Check::of(CheckId::Recount, self.count_again(on).await);
        on(Event::Finished(&check));
        check
    }

    async fn count_again(&self, on: Observer<'_>) -> Result<String, Fault> {
        let found = self.found.as_ref().ok_or_else(|| depends("the manifest"))?;
        let list = found
            .list
            .as_ref()
            .ok_or_else(|| depends("the ballot list"))?;
        let shape = found
            .shape
            .as_ref()
            .ok_or_else(|| depends("the voting tree"))?;
        let archive = Archive::new(self.transport, &self.election);
        let proofs = Catalog::new(
            archive
                .list(Some(&found.owner), &[Kind::BallotProof])
                .await?,
        );
        // A published proof that the list does not count: a ballot left out of the result.
        let uncounted = proofs
            .items()
            .filter(|(_, part)| match part {
                Part::Ballot(n) => list.vote_of(n).is_none(),
                _ => false,
            })
            .count();
        if uncounted > 0 {
            return Err(mismatch(format!(
                "{uncounted} published ballot proofs are not in the list"
            )));
        }

        let total = list.entries.len();
        let mut done = 0;
        for batch in list.entries.chunks(BATCH) {
            let downloads = batch.iter().map(|counted| {
                let (archive, proofs) = (&archive, &proofs);
                async move {
                    let part = Part::Ballot(counted.nullifier);
                    let bytes = archive.fetch(proofs.get(Kind::BallotProof, part)?).await?;
                    let item = BallotProofItem::from_bytes(&bytes).map_err(|e| {
                        Fault::new(Problem::Malformed, format!("ballot-proof: {e}"))
                    })?;
                    if item.election_id != self.election
                        || item.nullifier != counted.nullifier
                        || item.vote != counted.vote
                    {
                        return Err(mismatch("a ballot proof is not for the listed ballot"));
                    }
                    Ok(Ballot {
                        nullifier: item.nullifier,
                        vote: item.vote,
                        proof: item.proof.0,
                    })
                }
            });
            let mut ballots = Vec::with_capacity(batch.len());
            let mut downloads = stream::iter(downloads).buffered(DOWNLOADS);
            while let Some(ballot) = downloads.next().await {
                ballots.push(ballot?);
            }
            let wrong = verify_ballots(&ballots, shape)
                .iter()
                .filter(|r| r.is_err())
                .count();
            if wrong > 0 {
                return Err(Fault::new(
                    Problem::InvalidProof,
                    format!(
                        "{wrong} of ballots {}–{} have no valid proof",
                        done + 1,
                        done + batch.len()
                    ),
                ));
            }
            done += batch.len();
            on(Event::Progress {
                id: CheckId::Recount,
                done,
                total,
            });
        }
        Ok(format!("{total} ballot proofs"))
    }
}

/// The manifest of `election`: signed by `admin` and posted by the account it names as publisher. Records
/// with the same tags that are not are skipped, however many; two different valid ones are a conflict.
async fn find_manifest<T: Transport>(
    archive: &Archive<'_, T>,
    election: &ElectionId,
    admin: &PublicKey,
) -> Result<Manifest, Fault> {
    let candidates: Vec<Entry> = archive.list(None, &[Kind::Manifest]).await?;
    let mut valid: Option<Manifest> = None;
    let mut unread: Option<Fault> = None;
    let total = candidates.len();
    let mut downloads = stream::iter(&candidates)
        .map(|entry| async move { (entry, archive.fetch(entry).await) })
        .buffered(DOWNLOADS);
    while let Some((entry, bytes)) = downloads.next().await {
        let bytes = match bytes {
            Ok(b) => b,
            Err(f) => {
                // Remembered only if it was not read at all: a malformed record is just not ours.
                if f.problem == Problem::Unreachable {
                    unread = Some(f);
                }
                continue;
            }
        };
        let Ok(signed) = SignedManifest::from_canonical_bytes(&bytes) else {
            continue;
        };
        let Ok(manifest) = signed.verify(admin) else {
            continue;
        };
        if manifest.election_id != *election
            || owner_address(&manifest.arweave.publisher) != entry.owner
        {
            continue;
        }
        match &valid {
            None => valid = Some(manifest.clone()),
            // Uploaded again, or signed again (a signature differs each time): still one manifest.
            Some(same) if same == manifest => {}
            Some(_) => {
                return Err(Fault::new(
                    Problem::Conflict,
                    "the administration signed two different manifests for this election",
                ));
            }
        }
    }
    match (valid, unread) {
        (Some(manifest), _) => Ok(manifest),
        (None, Some(fault)) => Err(fault),
        (None, None) if total == 0 => Err(Fault::new(
            Problem::NotFound,
            "no manifest of this election was found on Arweave",
        )),
        (None, None) => Err(Fault::new(
            Problem::BadSignature,
            format!(
                "{total} records claim to be this election's manifest; none is signed by the trusted key and \
                 posted by its publisher"
            ),
        )),
    }
}

/// The publisher's items, decoded and checked one by one.
struct Records<'a, 't, T> {
    listed: Result<Catalog, Fault>,
    archive: &'a Archive<'t, T>,
}

impl<T: Transport> Records<'_, '_, T> {
    async fn bytes(&self, kind: Kind) -> Result<Vec<u8>, Fault> {
        let catalog = self.listed.as_ref().map_err(Clone::clone)?;
        self.archive.fetch(catalog.get(kind, Part::Only)?).await
    }

    /// Whether the list holds `kind`, for the one item that need not exist.
    fn may_have(&self, kind: Kind) -> bool {
        self.listed.as_ref().is_ok_and(|c| c.has(kind, Part::Only))
    }

    async fn eligibility(&mut self, m: &Manifest) -> Result<u32, Fault> {
        let tree: EligibilityTree = decode(
            Kind::EligibilityTree,
            &self.bytes(Kind::EligibilityTree).await?,
        )?;
        version(Kind::EligibilityTree, tree.v)?;
        verify_eligibility_tree(&tree, &m.keys.e_devlet, &m.election_id, m.tree_depth)
            .map_err(|e| signed(Kind::EligibilityTree, e))?;
        Ok(tree.leaves.len() as u32)
    }

    async fn preparation_end(&mut self, m: &Manifest) -> Result<u64, Fault> {
        let end: Signed<PreparationEnd> = decode(
            Kind::PreparationEnd,
            &self.bytes(Kind::PreparationEnd).await?,
        )?;
        verify_preparation_end(&end, &m.keys.admin, m).map_err(|e| signed(Kind::PreparationEnd, e))
    }

    /// The signed voting root and the number of commitments under it.
    async fn voting_tree(&mut self, m: &Manifest) -> Result<(Digest, u32), Fault> {
        let tree: VotingTree = decode(Kind::VotingTree, &self.bytes(Kind::VotingTree).await?)?;
        version(Kind::VotingTree, tree.v)?;
        verify_voting_tree(
            &tree,
            &m.keys.admin,
            &m.election_id,
            m.tree_depth,
            &m.keys.e_devlet,
        )
        .map_err(|e| signed(Kind::VotingTree, e))?;
        Ok((tree.root.statement.root, tree.leaves.len() as u32))
    }

    async fn ballot_list(&mut self, m: &Manifest) -> Result<BallotList, Fault> {
        // `from_bytes` refuses a list that is not strictly ascending, so no N_e is in it twice.
        let list = BallotList::from_bytes(&self.bytes(Kind::BallotList).await?)
            .map_err(|e| Fault::new(Problem::Malformed, format!("ballot-list: {e}")))?;
        if list.election_id != m.election_id {
            return Err(mismatch("the ballot list is of another election"));
        }
        if !list.entries.iter().all(|e| m.is_valid_vote(e.vote)) {
            return Err(Fault::new(
                Problem::Malformed,
                "the ballot list has a vote that is not on the ballot",
            ));
        }
        Ok(list)
    }
}

fn decode<V: serde::Serialize + serde::de::DeserializeOwned>(
    kind: Kind,
    bytes: &[u8],
) -> Result<V, Fault> {
    from_canonical_bytes(bytes)
        .map_err(|_| Fault::new(Problem::Malformed, format!("{kind}: not readable")))
}

fn version(kind: Kind, v: u16) -> Result<(), Fault> {
    if v == API_VERSION {
        Ok(())
    } else {
        Err(Fault::new(
            Problem::Malformed,
            format!("{kind}: unsupported version"),
        ))
    }
}

/// A failed check of a signed record.
fn signed(kind: Kind, e: zkv_api::ClientCheckError) -> Fault {
    let problem = match e {
        zkv_api::ClientCheckError::BadSignature => Problem::BadSignature,
        _ => Problem::Mismatch,
    };
    Fault::new(problem, format!("{kind}: {e}"))
}

/// The packet's signed result against the manifest and whatever of the records is there to compare with (a
/// record that is missing has its own check, which did not pass).
fn check_result(
    packet: &[u8],
    m: &Manifest,
    eligible: Option<u32>,
    voting: Option<&(Digest, u32)>,
    list: Option<&BallotList>,
) -> Result<ChainPacket, Fault> {
    let packet = ChainPacket::from_bytes(packet)
        .map_err(|_| Fault::new(Problem::Malformed, "the result packet is not readable"))?;
    let response = ResultResponse {
        v: API_VERSION,
        result: packet.result.clone(),
    };
    let result =
        verify_result(&response, &m.keys.admin, m).map_err(|e| signed(Kind::AggregateProof, e))?;
    if eligible.is_some_and(|n| n != result.eligible) {
        return Err(mismatch("the result has another number of eligible voters"));
    }
    if voting.is_some_and(|(_, n)| *n != result.commitments) {
        return Err(mismatch("the result has another number of commitments"));
    }
    // The grouping is the aggregator's, but the manifest bounds the group size, and the number of groups
    // follows from it.
    let slots = 1u32.checked_shl(u32::from(packet.group_depth)).unwrap_or(0);
    let grouped = if result.valid_ballots == 0 {
        packet.groups == 0 && packet.statement.is_empty() && packet.proof.is_empty()
    } else {
        m.group_size()
            .is_some_and(|g| (2..=u32::from(g)).contains(&slots))
            && packet.groups == result.valid_ballots.div_ceil(slots)
    };
    if !grouped {
        return Err(mismatch("the packet's grouping does not fit its result"));
    }
    if let Some(list) = list {
        let mut tally = vec![0u32; m.choice_count() as usize];
        for e in &list.entries {
            tally[e.vote.0 as usize] += 1; // the list's votes were checked against the manifest
        }
        if list.entries.len() != result.valid_ballots as usize || tally != result.tally {
            return Err(mismatch("the published list gives another count"));
        }
        let roots = list
            .pairs()
            .chunks(slots.max(1) as usize)
            .map(|group| Receipts::padded(group, slots as usize).map(|r| r.root()))
            .collect::<Result<Vec<Digest>, _>>()
            .map_err(|_| mismatch("the published list does not fit the packet's groups"))?;
        if receipt_commitment(&roots) != result.receipt_commitment {
            return Err(mismatch(
                "the published list gives another receipt commitment",
            ));
        }
    }
    Ok(packet)
}

/// The registry's record against the published list.
fn check_nullifiers(
    record: crate::ethereum::NullifierRecord,
    list: &BallotList,
) -> Result<String, Fault> {
    let n = list.entries.len();
    if n == 0 && record.count == 0 {
        return Ok("none".into()); // without a counted ballot nothing is recorded
    }
    if !record.closed {
        return Err(Fault::new(
            Problem::NotFound,
            "the record of the N_e on Ethereum is not complete",
        ));
    }
    if record.count as usize != n
        || record.chain != nullifier_chain(list.entries.iter().map(|e| e.nullifier))
    {
        return Err(mismatch("the N_e on Ethereum are not the list's"));
    }
    Ok(format!("{n} N_e"))
}
