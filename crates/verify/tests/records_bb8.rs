// SPDX-License-Identifier: MIT OR Apache-2.0

//! The checks on a published **BabyBear⁸** election (docs/decisions.md, "Faz 11b"; `common::WideWorld`): there is
//! no aggregate proof, so an honest election is valid only once every ballot's own proof was recounted; the
//! result packet without a proof, the wide records and the SHA-256 record of the N_e on Ethereum are compared
//! with the published list; and every changed record, a record of the other profile included, is refused.

mod common;

use common::{Net, WideWorld, World, key, wide_list};
use zk_pqc_voting_verify::{CheckId, Own, Problem, Verdict, Verification};
use zkv_api::publication::{Kind, Part};
use zkv_core::codec::to_canonical_bytes;
use zkv_core::derive::wide::Nullifier;
use zkv_core::statement::Signed;
use zkv_core::statement::wide::ElectionResult;
use zkv_core::{Secret, Vote};

/// Opens the election as a reader who pinned the administration's key, and recounts it.
async fn verify<'n>(w: &WideWorld, net: &'n Net) -> Verification<'n, Net> {
    let mut v = Verification::open(net, &w.id(), key(2).public_key(), &|_| {}).await;
    v.recount(&|_| {}).await;
    v
}

/// The problem a check ended with, if it ran and did not pass.
fn problem(v: &Verification<'_, Net>, id: CheckId) -> Option<Problem> {
    v.report.check(id).unwrap().problem
}

/// A BabyBear⁸ N_e of nobody in the election.
fn stranger(w: &WideWorld) -> Nullifier {
    Secret::from_bytes([99; 32]).nullifier_wide(&w.id())
}

#[tokio::test]
async fn an_honest_election_is_valid_only_with_its_recount() {
    let w = WideWorld::new(5);
    let net = w.net();
    let mut v = Verification::open(&net, &w.id(), key(2).public_key(), &|_| {}).await;
    // Everything without a proof passed, but nothing has checked a ballot yet: not valid.
    assert!(v.report.checks.iter().all(|c| c.problem.is_none()));
    assert!(v.report.recount_required() && v.report.lacks_recount());
    assert_eq!(v.report.verdict(), Verdict::Incomplete);
    assert_eq!(v.ballots(), Some(5));

    v.recount(&|_| {}).await;
    assert_eq!(v.report.verdict(), Verdict::Valid, "{:#?}", v.report.checks);
    let ran: Vec<CheckId> = v.report.checks.iter().map(|c| c.id).collect();
    assert_eq!(
        ran,
        [
            CheckId::Manifest,
            CheckId::EligibilityTree,
            CheckId::VotingTree,
            CheckId::BallotList,
            CheckId::EthereumPacket,
            CheckId::Result,
            CheckId::EthereumNullifiers,
            CheckId::Recount,
        ]
    );
    let result = v.report.result.as_ref().unwrap();
    assert_eq!(
        (result.tally.as_slice(), result.valid_ballots),
        ([2, 2, 1].as_slice(), 5)
    );
    assert_eq!(result.receipt_commitment.len(), 120, "a 60-byte commitment");

    // A voter looks their ballot up by the wide N_e; nothing that was ever sent holds any N_e.
    let mine = &w.ballots[2];
    assert_eq!(
        v.own_ballot_wide(&mine.nullifier),
        Some(Own::Counted(mine.vote))
    );
    assert_eq!(v.own_ballot_wide(&stranger(&w)), Some(Own::Missing));
    assert_eq!(
        v.own_ballot_hex(&mine.nullifier.0.to_hex()),
        Ok(Some(Own::Counted(mine.vote)))
    );
    // A BabyBear⁴ N_e is not one of this election's.
    let narrow = Secret::from_bytes([99; 32]).nullifier(&w.id());
    assert_eq!(v.own_ballot(&narrow), None);
    assert_eq!(
        v.own_ballot_hex(&narrow.0.to_hex()).unwrap_err().problem,
        Problem::Malformed
    );
    let seen = net.seen.borrow().join("\n");
    assert!(seen.contains(&w.id().to_hex()));
    for b in &w.ballots {
        assert!(!seen.contains(&b.nullifier.0.to_hex()));
    }
}

#[tokio::test]
async fn a_wide_receipt_is_checked_and_a_contradiction_is_shown() {
    let w = WideWorld::new(3);
    let net = w.net();
    let v = verify(&w, &net).await;
    // Voter 0's ballot: find its listed vote by its N_e.
    let n = w.secrets[0].nullifier_wide(&w.id());
    let listed = w.list.vote_of(&n).unwrap();
    assert_eq!(
        v.own_receipt(&w.receipt(0, listed)),
        Ok(Own::Counted(listed))
    );
    let other = Vote((listed.0 + 1) % 3);
    assert_eq!(
        v.own_receipt(&w.receipt(0, other)),
        Ok(Own::CountedDifferently {
            receipt: other,
            listed
        })
    );
    // A receipt the server signed for a ballot that is not in the list.
    let left_out = zkv_core::statement::wide::Receipt::new(w.id(), stranger(&w), Vote(0));
    let left_out = serde_json::to_vec(&Signed::sign(left_out, &key(3)).unwrap()).unwrap();
    assert_eq!(v.own_receipt(&left_out), Ok(Own::Missing));

    // Nobody else's signature counts, nor a receipt of the other profile, nor anything else.
    let refused = |file: &[u8]| v.own_receipt(file).unwrap_err().problem;
    let forged = zkv_core::statement::wide::Receipt::new(w.id(), n, listed);
    let forged = serde_json::to_vec(&Signed::sign(forged, &key(9)).unwrap()).unwrap();
    assert_eq!(refused(&forged), Problem::BadSignature);
    let narrow = zkv_core::statement::Receipt::new(w.id(), w.secrets[0].nullifier(&w.id()), listed);
    let narrow = serde_json::to_vec(&Signed::sign(narrow, &key(3)).unwrap()).unwrap();
    assert_eq!(refused(&narrow), Problem::Malformed);
    assert_eq!(refused(b"{}"), Problem::Malformed);
}

#[tokio::test]
async fn an_election_without_a_ballot_passes_with_an_empty_recount() {
    let mut w = WideWorld::new(3);
    w.ballots.clear();
    w.list = wide_list(w.id(), &[]);
    w.count();
    let net = w.net();
    let v = verify(&w, &net).await;
    assert_eq!(v.report.verdict(), Verdict::Valid, "{:#?}", v.report.checks);
    assert_eq!(v.report.result.as_ref().unwrap().valid_ballots, 0);
    assert_eq!(
        v.report.check(CheckId::EthereumNullifiers).unwrap().detail,
        "none"
    );

    // A server that counted a ballot and then published an empty list is caught by the proof it published.
    let counted = &WideWorld::new(3).ballots[0];
    let mut net = w.net();
    net.publish(
        Kind::BallotProof,
        Part::BallotWide(counted.nullifier),
        counted.to_bytes(),
    );
    let v = verify(&w, &net).await;
    assert_eq!(problem(&v, CheckId::Recount), Some(Problem::Mismatch));
}

#[tokio::test]
async fn the_proofless_result_must_be_signed_and_equal_the_list() {
    let honest = WideWorld::new(3);
    let check = async |change: &dyn Fn(&mut WideWorld), expected| {
        let mut w = WideWorld::new(3);
        change(&mut w);
        // The same changed packet in both places, so only the result's own check can find it.
        let v = verify(&honest, &w.net()).await.report;
        assert!(v.check(CheckId::EthereumPacket).unwrap().problem.is_none());
        assert_eq!(v.check(CheckId::Result).unwrap().problem, Some(expected));
        assert!(v.result.is_none());
        assert_eq!(v.verdict(), Verdict::Invalid);
    };
    check(
        &|w| {
            let result = w.packet.result.statement.clone();
            w.packet.result = Signed::sign(result, &key(9)).unwrap();
        },
        Problem::BadSignature,
    )
    .await;
    let resigned = |w: &mut WideWorld, f: &dyn Fn(&mut ElectionResult)| {
        let mut result = w.packet.result.statement.clone();
        f(&mut result);
        w.sign_result(result);
    };
    check(
        &|w| resigned(w, &|r| r.tally = vec![3, 0, 0]),
        Problem::Mismatch,
    )
    .await;
    check(&|w| resigned(w, &|r| r.eligible = 7), Problem::Mismatch).await;
    check(
        &|w| resigned(w, &|r| (r.commitments, r.eligible) = (3, 4)),
        Problem::Mismatch,
    )
    .await;
    check(
        &|w| resigned(w, &|r| (r.tally, r.valid_ballots) = (vec![1, 1, 0], 2)),
        Problem::Mismatch,
    )
    .await;
    // The right numbers, but a receipt commitment that is not the list's.
    check(
        &|w| {
            let other = WideWorld::new(2).packet.result.statement.receipt_commitment;
            resigned(w, &|r| r.receipt_commitment = other);
        },
        Problem::Mismatch,
    )
    .await;
    // Signed with the BabyBear⁴ result's domain: not this profile's statement.
    check(
        &|w| {
            let r = &w.packet.result.statement;
            let narrow = zkv_core::statement::ElectionResult {
                election_id: r.election_id,
                tally: r.tally.clone(),
                eligible: r.eligible,
                commitments: r.commitments,
                valid_ballots: r.valid_ballots,
                receipt_commitment: zkv_core::field::Digest::ZERO,
            };
            let signature = Signed::sign(narrow, &key(2)).unwrap().signature;
            w.packet.result.signature = signature;
        },
        Problem::BadSignature,
    )
    .await;
}

#[tokio::test]
async fn a_packet_or_tree_of_the_other_profile_is_refused() {
    let w = WideWorld::new(3);
    // The BabyBear⁴ election's packet (version 1) in both places.
    let narrow = World::new(3, 1);
    let bytes = narrow.packet.to_bytes().unwrap();
    let mut net = w.net();
    net.replace(Kind::AggregateProof, Part::Only, bytes.clone());
    net.packet = Some(bytes);
    let v = verify(&w, &net).await;
    assert_eq!(problem(&v, CheckId::Result), Some(Problem::Malformed));
    assert_eq!(v.report.verdict(), Verdict::Invalid);

    // A narrow eligibility tree, voting tree or ballot list in a BabyBear⁸ election.
    for (kind, bytes) in [
        (
            Kind::EligibilityTree,
            to_canonical_bytes(&narrow.eligibility).unwrap(),
        ),
        (
            Kind::VotingTree,
            to_canonical_bytes(&narrow.voting).unwrap(),
        ),
        (Kind::BallotList, narrow.list.to_bytes()),
    ] {
        let mut net = w.net();
        net.replace(kind, Part::Only, bytes);
        let v = verify(&w, &net).await;
        let id = match kind {
            Kind::EligibilityTree => CheckId::EligibilityTree,
            Kind::VotingTree => CheckId::VotingTree,
            _ => CheckId::BallotList,
        };
        assert_eq!(problem(&v, id), Some(Problem::Malformed), "{kind}");
        assert_ne!(v.report.verdict(), Verdict::Valid);
    }
}

#[tokio::test]
async fn ethereum_must_hold_the_sha256_of_every_listed_ne() {
    let w = WideWorld::new(3);
    // One value missing; another N_e's digest; the N_e itself cut to 32 bytes instead of its SHA-256.
    let mut net = w.net();
    net.recorded.pop();
    let v = verify(&w, &net).await;
    assert_eq!(
        problem(&v, CheckId::EthereumNullifiers),
        Some(Problem::Mismatch)
    );
    let mut net = w.net();
    net.recorded[0] = zkv_pq_crypto::hash::sha256(&stranger(&w).0.to_bytes());
    let v = verify(&w, &net).await;
    assert_eq!(
        problem(&v, CheckId::EthereumNullifiers),
        Some(Problem::Mismatch)
    );
    let mut net = w.net();
    net.recorded = w
        .list
        .entries
        .iter()
        .map(|e| e.nullifier.0.to_bytes()[..32].try_into().unwrap())
        .collect();
    let v = verify(&w, &net).await;
    assert_eq!(
        problem(&v, CheckId::EthereumNullifiers),
        Some(Problem::Mismatch)
    );
    // A record that is not closed is not complete.
    let mut net = w.net();
    net.closed = false;
    let v = verify(&w, &net).await;
    assert_eq!(
        problem(&v, CheckId::EthereumNullifiers),
        Some(Problem::NotFound)
    );
}

#[tokio::test]
async fn the_recount_finds_every_wrong_ballot_proof() {
    let w = WideWorld::new(3);

    // An item that names another vote than the list's.
    let mut changed = w.ballots[1].clone();
    changed.vote = Vote((changed.vote.0 + 1) % 3);
    let mut net = Net::new(w.id());
    publish_with(&w, &mut net, |b| {
        if b.nullifier == changed.nullifier {
            changed.clone()
        } else {
            b.clone()
        }
    });
    let v = verify(&w, &net).await;
    assert_eq!(problem(&v, CheckId::Recount), Some(Problem::Mismatch));
    // Two different items for the same N_e: the reader refuses to choose.
    let mut net = w.net();
    net.publish(
        Kind::BallotProof,
        Part::BallotWide(changed.nullifier),
        changed.to_bytes(),
    );
    let v = verify(&w, &net).await;
    assert_eq!(problem(&v, CheckId::Recount), Some(Problem::Conflict));

    // The only item of a ballot, with flipped proof bytes: no valid proof.
    let mut broken = w.ballots[1].clone();
    let at = broken.proof.0.len() / 2;
    broken.proof.0[at] ^= 1;
    let mut net = Net::new(w.id());
    publish_with(&w, &mut net, |b| {
        if b.nullifier == broken.nullifier {
            broken.clone()
        } else {
            b.clone()
        }
    });
    let v = verify(&w, &net).await;
    assert_eq!(problem(&v, CheckId::Recount), Some(Problem::InvalidProof));
    assert_eq!(v.report.verdict(), Verdict::Invalid);

    // Another listed ballot's proof under this N_e: the item does not name the listed ballot.
    let mut net = Net::new(w.id());
    let swapped = w.ballots[0].clone();
    publish_with(&w, &mut net, |b| {
        if b.nullifier == w.ballots[2].nullifier {
            swapped.clone()
        } else {
            b.clone()
        }
    });
    let v = verify(&w, &net).await;
    assert_eq!(problem(&v, CheckId::Recount), Some(Problem::Mismatch));

    // A proof published under a BabyBear⁴ N_e is not one the list counts.
    let mut net = w.net();
    let narrow = World::new(3, 1);
    net.publish(
        Kind::BallotProof,
        Part::Ballot(narrow.ballots[0].nullifier),
        narrow.ballots[0].to_bytes(),
    );
    let v = verify(&w, &net).await;
    assert_eq!(problem(&v, CheckId::Recount), Some(Problem::Mismatch));

    // A ballot whose proof is missing: nothing is known about it, never valid.
    let mut net = Net::new(w.id());
    publish_with(&w, &mut net, Clone::clone);
    net.withheld.push(Kind::BallotProof);
    let v = verify(&w, &net).await;
    assert_eq!(v.report.verdict(), Verdict::Incomplete);
}

/// Publishes `w` honestly, but each ballot proof item as `item` gives it.
fn publish_with(
    w: &WideWorld,
    net: &mut Net,
    item: impl Fn(&zkv_api::wide::BallotProofItem) -> zkv_api::wide::BallotProofItem,
) {
    let honest = w.net();
    *net = honest;
    net.remove(Kind::BallotProof);
    for b in &w.ballots {
        let published = item(b);
        net.publish(
            Kind::BallotProof,
            Part::BallotWide(b.nullifier),
            published.to_bytes(),
        );
    }
}
