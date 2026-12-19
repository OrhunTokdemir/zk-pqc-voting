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
use zkv_api::wide;
use zkv_circuits::ballot::{Ballot, ElectionShape, verify_ballots};
use zkv_circuits::receipts::{Receipts, receipt_commitment, wide_receipt_commitment};
use zkv_circuits::stark_bb8;
use zkv_core::codec::from_canonical_bytes;
use zkv_core::field::{Digest, WideDigest};
use zkv_core::manifest::{Manifest, ProofProfile, SignedManifest};
use zkv_core::statement::{self, PreparationEnd, Receipt, Signed};
use zkv_core::{ChainPacket, ElectionId, Nullifier, ResultPacket, Vote};
use zkv_pq_crypto::mldsa::PublicKey;

use crate::arweave::{Archive, Catalog, Entry, owner_address};
use crate::ethereum::{Reader, nullifier_chain, record_chain};
use crate::{Check, CheckId, Event, Fault, Observer, Outcome, Problem, Report, Transport};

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
#[cfg_attr(not(feature = "aggregation"), allow(dead_code))] // the catalog is for the final proof
pub(crate) struct Found {
    pub manifest: Manifest,
    owner: String,
    pub catalog: Catalog,
    /// What the proofs are about; needs the signed voting root.
    pub shape: Option<Shape>,
    pub list: Option<List>,
    /// The packet whose signature and numbers passed [`CheckId::Result`].
    pub packet: Option<Packet>,
}

/// The election is of the BabyBear⁸ profile: every record is read as that profile's.
fn is_wide(m: &Manifest) -> bool {
    matches!(m.proof_profile, ProofProfile::BabyBear8)
}

/// What the ballot proofs are verified against, in the election's profile.
pub(crate) enum Shape {
    Narrow(ElectionShape),
    Wide(stark_bb8::ElectionShape),
}

/// The published (N_e, vote) list, in the election's profile.
pub(crate) enum List {
    Narrow(BallotList),
    Wide(wide::BallotList),
}

impl List {
    fn len(&self) -> usize {
        match self {
            Self::Narrow(l) => l.entries.len(),
            Self::Wide(l) => l.entries.len(),
        }
    }

    fn election_id(&self) -> &ElectionId {
        match self {
            Self::Narrow(l) => &l.election_id,
            Self::Wide(l) => &l.election_id,
        }
    }

    fn votes(&self) -> Vec<Vote> {
        match self {
            Self::Narrow(l) => l.entries.iter().map(|e| e.vote).collect(),
            Self::Wide(l) => l.entries.iter().map(|e| e.vote).collect(),
        }
    }

    /// Whether a published ballot proof named `part` is one the list counts. A proof named by the other profile's
    /// N_e is not.
    fn counts(&self, part: &Part) -> bool {
        match (self, part) {
            (Self::Narrow(l), Part::Ballot(n)) => l.vote_of(n).is_some(),
            (Self::Wide(l), Part::BallotWide(n)) => l.vote_of(n).is_some(),
            _ => false,
        }
    }
}

/// Votes per choice of a list whose votes were checked against the manifest when it was read.
fn tally_of(votes: impl Iterator<Item = Vote>, choices: u32) -> Vec<u32> {
    let mut tally = vec![0u32; choices as usize];
    for vote in votes {
        tally[vote.0 as usize] += 1;
    }
    tally
}

/// The result packet, in the election's profile.
#[cfg_attr(not(feature = "aggregation"), allow(dead_code))] // read by the final proof
pub(crate) enum Packet {
    /// BabyBear⁴: the signed result and the aggregate proof.
    Aggregated(ChainPacket),
    /// BabyBear⁸: the signed result alone, whose numbers are the report's [`Outcome`].
    Result,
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
            format!("{} counted ballots", l.len())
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
        let commitments = voting.as_ref().map(|(_, n)| *n);
        let result = match &packet {
            Some(bytes) if is_wide(&manifest) => {
                check_wide_result(bytes, &manifest, eligible, commitments, list.as_ref())
            }
            Some(bytes) => check_result(bytes, &manifest, eligible, commitments, list.as_ref()),
            None => Err(depends("the result packet")),
        };
        if let Ok((_, outcome)) = &result {
            v.report.result = Some(outcome.clone());
        }
        let packet = v
            .keep(CheckId::Result, result, on, |(_, o)| {
                format!("{} valid ballots", o.valid_ballots)
            })
            .map(|(packet, _)| packet);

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

        let shape = voting.map(|(shape, _)| shape);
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

    /// How many ballots a [`Self::recount`] downloads (about [`crate::ballot_item_bytes`] each); `None` without
    /// a valid list.
    pub fn ballots(&self) -> Option<usize> {
        Some(self.found.as_ref()?.list.as_ref()?.len())
    }

    /// The list, once the signed result was found to equal it ([`CheckId::Result`]): the list itself is not
    /// signed.
    fn trusted_list(&self) -> Option<&List> {
        let found = self.found.as_ref()?;
        found.packet.as_ref()?;
        found.list.as_ref()
    }

    /// What the list says about a BabyBear⁴ election's `nullifier`; `None` if there is no list to rely on, or
    /// the election is of the other profile. Nothing is sent.
    pub fn own_ballot(&self, nullifier: &Nullifier) -> Option<Own> {
        match self.trusted_list()? {
            List::Narrow(list) => Some(list.vote_of(nullifier).map_or(Own::Missing, Own::Counted)),
            List::Wide(_) => None,
        }
    }

    /// [`Self::own_ballot`] for a BabyBear⁸ election's (60-byte) N_e.
    pub fn own_ballot_wide(&self, nullifier: &zkv_core::derive::wide::Nullifier) -> Option<Own> {
        match self.trusted_list()? {
            List::Wide(list) => Some(list.vote_of(nullifier).map_or(Own::Missing, Own::Counted)),
            List::Narrow(_) => None,
        }
    }

    /// [`Self::own_ballot`] for an N_e in hex, of whichever profile the election has (64 or 120 digits).
    /// `Ok(None)`: there is no list to rely on yet. An N_e that is not one of this election's profile is
    /// [`Problem::Malformed`].
    pub fn own_ballot_hex(&self, nullifier: &str) -> Result<Option<Own>, Fault> {
        let not_one = || Fault::new(Problem::Malformed, "not an N_e of this election's profile");
        let Some(list) = self.trusted_list() else {
            return Ok(None);
        };
        Ok(match list {
            List::Narrow(_) => self.own_ballot(&Nullifier(
                Digest::from_hex(nullifier).map_err(|_| not_one())?,
            )),
            List::Wide(_) => self.own_ballot_wide(&zkv_core::derive::wide::Nullifier(
                WideDigest::from_hex(nullifier).map_err(|_| not_one())?,
            )),
        })
    }

    /// [`Self::own_ballot`] for a receipt (the JSON file the voter application saves). The server's
    /// signature is checked first, with the key in the manifest: a valid receipt that the list contradicts
    /// is evidence against the count. A receipt of the other profile is not one of this election's.
    pub fn own_receipt(&self, file: &[u8]) -> Result<Own, Fault> {
        let found = self.found.as_ref().ok_or_else(|| depends("the manifest"))?;
        let server = &found.manifest.keys.server;
        let not_signed = |_| {
            Fault::new(
                Problem::BadSignature,
                "the election's server did not sign this receipt",
            )
        };
        let not_receipt = |_| Fault::new(Problem::Malformed, "the file is not a receipt");
        let other = || mismatch("the receipt is of another election");
        let (vote, own) = if is_wide(&found.manifest) {
            let signed: Signed<statement::wide::Receipt> =
                serde_json::from_slice(file).map_err(not_receipt)?;
            let receipt = signed.verify(server).map_err(not_signed)?;
            if receipt.election_id != self.election || !receipt.is_consistent() {
                return Err(other());
            }
            (receipt.vote, self.own_ballot_wide(&receipt.nullifier))
        } else {
            let signed: Signed<Receipt> = serde_json::from_slice(file).map_err(not_receipt)?;
            let receipt = signed.verify(server).map_err(not_signed)?;
            if receipt.election_id != self.election || !receipt.is_consistent() {
                return Err(other());
            }
            (receipt.vote, self.own_ballot(&receipt.nullifier))
        };
        match own {
            None => Err(depends("the ballot list and the signed result")),
            Some(Own::Counted(listed)) if listed != vote => Ok(Own::CountedDifferently {
                receipt: vote,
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
            .filter(|(_, part)| !list.counts(part))
            .count();
        if uncounted > 0 {
            return Err(mismatch(format!(
                "{uncounted} published ballot proofs are not in the list"
            )));
        }
        let batches = Batches {
            archive: &archive,
            proofs: &proofs,
            election: self.election,
        };
        match (list, shape) {
            (List::Narrow(list), Shape::Narrow(shape)) => {
                batches
                    .verify(
                        &list.entries,
                        |e| Part::Ballot(e.nullifier),
                        |bytes, e| {
                            let item = BallotProofItem::from_bytes(bytes).map_err(malformed)?;
                            batches.check_item(
                                (&item.election_id, &item.nullifier, item.vote),
                                (&e.nullifier, e.vote),
                            )?;
                            Ok(Ballot {
                                nullifier: item.nullifier,
                                vote: item.vote,
                                proof: item.proof.0,
                            })
                        },
                        |ballots| wrong(&verify_ballots(ballots, shape)),
                        on,
                    )
                    .await
            }
            (List::Wide(list), Shape::Wide(shape)) => {
                batches
                    .verify(
                        &list.entries,
                        |e| Part::BallotWide(e.nullifier),
                        |bytes, e| {
                            let item =
                                wide::BallotProofItem::from_bytes(bytes).map_err(malformed)?;
                            batches.check_item(
                                (&item.election_id, &item.nullifier, item.vote),
                                (&e.nullifier, e.vote),
                            )?;
                            Ok(stark_bb8::Ballot {
                                nullifier: item.nullifier,
                                vote: item.vote,
                                proof: item.proof.0,
                            })
                        },
                        |ballots| wrong(&stark_bb8::verify_ballots(ballots, shape)),
                        on,
                    )
                    .await
            }
            // Both are read as the manifest's profile.
            _ => Err(Fault::new(
                Problem::Malformed,
                "the ballot list and the voting tree are of different profiles",
            )),
        }
    }
}

/// How many of a batch's verifications failed.
fn wrong<E>(results: &[Result<(), E>]) -> usize {
    results.iter().filter(|r| r.is_err()).count()
}

fn malformed(e: zkv_api::publication::PublicationError) -> Fault {
    Fault::new(Problem::Malformed, format!("ballot-proof: {e}"))
}

/// The recount's downloads: the listed ballots' published proofs, a batch at a time.
struct Batches<'a, 't, T> {
    archive: &'a Archive<'t, T>,
    proofs: &'a Catalog,
    election: ElectionId,
}

impl<T: Transport> Batches<'_, '_, T> {
    /// A downloaded item is exactly the listed ballot: this election, this N_e, this vote.
    fn check_item<N: PartialEq>(
        &self,
        (election, nullifier, vote): (&ElectionId, &N, Vote),
        (listed, listed_vote): (&N, Vote),
    ) -> Result<(), Fault> {
        if *election != self.election || nullifier != listed || vote != listed_vote {
            return Err(mismatch("a ballot proof is not for the listed ballot"));
        }
        Ok(())
    }

    /// Downloads the proof of every entry (`part` names it, `ballot` reads it) and verifies them a batch at a
    /// time (`wrong` counts the ones that do not verify).
    async fn verify<E, B>(
        &self,
        entries: &[E],
        part: impl Fn(&E) -> Part,
        ballot: impl Fn(&[u8], &E) -> Result<B, Fault>,
        wrong: impl Fn(&[B]) -> usize,
        on: Observer<'_>,
    ) -> Result<String, Fault> {
        let total = entries.len();
        let mut done = 0;
        for batch in entries.chunks(BATCH) {
            let downloads = batch.iter().map(|entry| {
                let (part, ballot) = (&part, &ballot);
                async move {
                    let entry_of = self.proofs.get(Kind::BallotProof, part(entry))?;
                    let bytes = self.archive.fetch(entry_of).await?;
                    ballot(&bytes, entry)
                }
            });
            let mut ballots = Vec::with_capacity(batch.len());
            let mut downloads = stream::iter(downloads).buffered(DOWNLOADS);
            while let Some(ballot) = downloads.next().await {
                ballots.push(ballot?);
            }
            let wrong = wrong(&ballots);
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

    /// The number of eligible voters, from e-Devlet's signed tree of the election's profile.
    async fn eligibility(&mut self, m: &Manifest) -> Result<u32, Fault> {
        let bytes = self.bytes(Kind::EligibilityTree).await?;
        let kind = Kind::EligibilityTree;
        if is_wide(m) {
            let tree: wide::EligibilityTree = decode(kind, &bytes)?;
            version(kind, tree.v)?;
            wide::verify_eligibility_tree(&tree, &m.keys.e_devlet, &m.election_id, m.tree_depth)
                .map_err(|e| signed(kind, e))?;
            return Ok(tree.leaves.len() as u32);
        }
        let tree: EligibilityTree = decode(kind, &bytes)?;
        version(kind, tree.v)?;
        verify_eligibility_tree(&tree, &m.keys.e_devlet, &m.election_id, m.tree_depth)
            .map_err(|e| signed(kind, e))?;
        Ok(tree.leaves.len() as u32)
    }

    async fn preparation_end(&mut self, m: &Manifest) -> Result<u64, Fault> {
        let end: Signed<PreparationEnd> = decode(
            Kind::PreparationEnd,
            &self.bytes(Kind::PreparationEnd).await?,
        )?;
        verify_preparation_end(&end, &m.keys.admin, m).map_err(|e| signed(Kind::PreparationEnd, e))
    }

    /// What the ballot proofs are verified against (the signed voting root, of the election's profile) and the
    /// number of commitments under it.
    async fn voting_tree(&mut self, m: &Manifest) -> Result<(Shape, u32), Fault> {
        let bytes = self.bytes(Kind::VotingTree).await?;
        let kind = Kind::VotingTree;
        let (depth, choices) = (usize::from(m.tree_depth), m.choice_count());
        if is_wide(m) {
            let tree: wide::VotingTree = decode(kind, &bytes)?;
            version(kind, tree.v)?;
            wide::verify_voting_tree(
                &tree,
                &m.keys.admin,
                &m.election_id,
                m.tree_depth,
                &m.keys.e_devlet,
            )
            .map_err(|e| signed(kind, e))?;
            let shape = stark_bb8::ElectionShape {
                voting_root: tree.root.statement.root,
                election_id: m.election_id,
                tree_depth: depth,
                choices,
            };
            return Ok((Shape::Wide(shape), tree.leaves.len() as u32));
        }
        let tree: VotingTree = decode(kind, &bytes)?;
        version(kind, tree.v)?;
        verify_voting_tree(
            &tree,
            &m.keys.admin,
            &m.election_id,
            m.tree_depth,
            &m.keys.e_devlet,
        )
        .map_err(|e| signed(kind, e))?;
        let shape = ElectionShape {
            voting_root: tree.root.statement.root,
            election_id: m.election_id,
            tree_depth: depth,
            choices,
        };
        Ok((Shape::Narrow(shape), tree.leaves.len() as u32))
    }

    /// The published (N_e, vote) list of the election's profile. `from_bytes` refuses a list that is not
    /// strictly ascending, so no N_e is in it twice.
    async fn ballot_list(&mut self, m: &Manifest) -> Result<List, Fault> {
        let bytes = self.bytes(Kind::BallotList).await?;
        let refused = |e| Fault::new(Problem::Malformed, format!("ballot-list: {e}"));
        let list = if is_wide(m) {
            List::Wide(wide::BallotList::from_bytes(&bytes).map_err(refused)?)
        } else {
            List::Narrow(BallotList::from_bytes(&bytes).map_err(refused)?)
        };
        if list.election_id() != &m.election_id {
            return Err(mismatch("the ballot list is of another election"));
        }
        if !list.votes().into_iter().all(|v| m.is_valid_vote(v)) {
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

/// A BabyBear⁴ packet's signed result against the manifest and whatever of the records is there to compare
/// with (a record that is missing has its own check, which did not pass). A BabyBear⁸ packet is refused by its
/// first byte.
fn check_result(
    packet: &[u8],
    m: &Manifest,
    eligible: Option<u32>,
    commitments: Option<u32>,
    list: Option<&List>,
) -> Result<(Packet, Outcome), Fault> {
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
    if commitments.is_some_and(|n| n != result.commitments) {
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
    if let Some(List::Narrow(list)) = list {
        let tally = tally_of(list.entries.iter().map(|e| e.vote), m.choice_count());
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
    let outcome = Outcome::from(result);
    Ok((Packet::Aggregated(packet), outcome))
}

/// A BabyBear⁸ packet (docs/decisions.md, "Faz 11b", "Zincir"): the administration-signed wide result and
/// nothing else. It must name the manifest's election, have the trees' numbers and be exactly what the published
/// list gives: the tally, the number of ballots and the receipt commitment folded over the list
/// ([`wide_receipt_commitment`]). A BabyBear⁴ packet is refused by its first byte.
fn check_wide_result(
    packet: &[u8],
    m: &Manifest,
    eligible: Option<u32>,
    commitments: Option<u32>,
    list: Option<&List>,
) -> Result<(Packet, Outcome), Fault> {
    let packet = ResultPacket::from_bytes(packet)
        .map_err(|_| Fault::new(Problem::Malformed, "the result packet is not readable"))?;
    let response = wide::ResultResponse {
        v: API_VERSION,
        result: packet.result.clone(),
    };
    let result = wide::verify_result(&response, &m.keys.admin, m)
        .map_err(|e| signed(Kind::AggregateProof, e))?;
    if eligible.is_some_and(|n| n != result.eligible) {
        return Err(mismatch("the result has another number of eligible voters"));
    }
    if commitments.is_some_and(|n| n != result.commitments) {
        return Err(mismatch("the result has another number of commitments"));
    }
    if let Some(List::Wide(list)) = list {
        let tally = tally_of(list.entries.iter().map(|e| e.vote), m.choice_count());
        if list.entries.len() != result.valid_ballots as usize || tally != result.tally {
            return Err(mismatch("the published list gives another count"));
        }
        let pairs: Vec<_> = list.entries.iter().map(|e| (e.nullifier, e.vote)).collect();
        if wide_receipt_commitment(&pairs) != result.receipt_commitment {
            return Err(mismatch(
                "the published list gives another receipt commitment",
            ));
        }
    }
    let outcome = Outcome::from(result);
    Ok((Packet::Result, outcome))
}

/// The registry's record against the published list: the N_e themselves in a BabyBear⁴ election, the SHA-256 of
/// each N_e in a BabyBear⁸ one.
fn check_nullifiers(
    record: crate::ethereum::NullifierRecord,
    list: &List,
) -> Result<String, Fault> {
    let n = list.len();
    if n == 0 && record.count == 0 {
        return Ok("none".into()); // without a counted ballot nothing is recorded
    }
    if !record.closed {
        return Err(Fault::new(
            Problem::NotFound,
            "the record of the N_e on Ethereum is not complete",
        ));
    }
    let chain = match list {
        List::Narrow(l) => nullifier_chain(l.entries.iter().map(|e| e.nullifier)),
        List::Wide(l) => record_chain(l.nullifier_record()),
    };
    if record.count as usize != n || record.chain != chain {
        return Err(mismatch("the N_e on Ethereum are not the list's"));
    }
    Ok(format!("{n} N_e"))
}
