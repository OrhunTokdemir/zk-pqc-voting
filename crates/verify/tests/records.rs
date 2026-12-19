// SPDX-License-Identifier: MIT OR Apache-2.0

//! The checks on a published election in memory (`common`): an honest one passes, every changed, missing or
//! foreign record is told apart, and no request names an N_e.

mod common;

use common::{Net, World, key, list};
use zk_pqc_voting_verify::arweave::owner_address;
use zk_pqc_voting_verify::{CheckId, Own, Problem, Status, Verdict, Verification};
use zkv_api::publication::{Kind, Part};
use zkv_core::codec::to_canonical_bytes;
use zkv_core::manifest::SolanaAddress;
use zkv_core::statement::{PreparationEnd, Receipt, Signed};
use zkv_core::{Secret, Vote};

/// Opens the election as a reader who pinned the administration's key, and recounts it.
async fn verify<'n>(w: &World, net: &'n Net) -> Verification<'n, Net> {
    let mut v = Verification::open(net, &w.id(), key(2).public_key(), &|_| {}).await;
    v.recount(&|_| {}).await;
    v
}

/// The problem a check ended with, if it ran and did not pass.
fn problem(v: &Verification<'_, Net>, id: CheckId) -> Option<Problem> {
    v.report.check(id).unwrap().problem
}

#[tokio::test]
async fn an_honest_election_passes_and_no_request_names_a_voter() {
    let w = World::new(5, 1);
    let net = w.net();
    let v = verify(&w, &net).await;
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
    assert_eq!(v.report.result.as_ref().unwrap().tally, [2, 2, 1]);

    // A voter looks their ballot up, and then nothing that was ever sent holds any N_e.
    let mine = &w.ballots[2];
    assert_eq!(v.own_ballot(&mine.nullifier), Some(Own::Counted(mine.vote)));
    let stranger = Secret::from_bytes([99; 32]).nullifier(&w.id());
    assert_eq!(v.own_ballot(&stranger), Some(Own::Missing));
    let seen = net.seen.borrow().join("\n");
    assert!(seen.contains(&w.id().to_hex()));
    for b in &w.ballots {
        assert!(!seen.contains(&b.nullifier.0.to_hex()));
    }
}

#[tokio::test]
async fn a_receipt_is_checked_and_a_contradiction_is_shown() {
    let w = World::new(3, 1);
    let net = w.net();
    let v = verify(&w, &net).await;
    let mine = &w.ballots[0];
    let file = |receipt: Receipt, signer: u8| {
        serde_json::to_vec(&Signed::sign(receipt, &key(signer)).unwrap()).unwrap()
    };
    let receipt = |vote| Receipt::new(w.id(), mine.nullifier, vote);
    assert_eq!(
        v.own_receipt(&file(receipt(mine.vote), 3)),
        Ok(Own::Counted(mine.vote))
    );
    // The server signed another vote, or a ballot that is not in the list.
    let other = Vote((mine.vote.0 + 1) % 3);
    assert_eq!(
        v.own_receipt(&file(receipt(other), 3)),
        Ok(Own::CountedDifferently {
            receipt: other,
            listed: mine.vote
        })
    );
    let left_out = Secret::from_bytes([99; 32]).nullifier(&w.id());
    let left_out = Receipt::new(w.id(), left_out, Vote(0));
    assert_eq!(v.own_receipt(&file(left_out, 3)), Ok(Own::Missing));
    // Nobody else's signature counts, nor another election's receipt, nor anything else.
    let refused = |file: &[u8]| v.own_receipt(file).unwrap_err().problem;
    assert_eq!(refused(&file(receipt(mine.vote), 9)), Problem::BadSignature);
    let elsewhere = Receipt::new(World::new(1, 1).id(), mine.nullifier, mine.vote);
    assert_eq!(refused(&file(elsewhere, 3)), Problem::Mismatch);
    assert_eq!(refused(b"{}"), Problem::Malformed);
}

#[tokio::test]
async fn an_election_without_a_ballot_passes() {
    let mut w = World::new(3, 1);
    w.ballots.clear();
    w.list = list(w.id(), &[]);
    w.count();
    let net = w.net();
    let v = verify(&w, &net).await;
    assert_eq!(v.report.verdict(), Verdict::Valid, "{:#?}", v.report.checks);
    assert_eq!(v.report.result.as_ref().unwrap().valid_ballots, 0);

    // A server that counted a ballot and then published an empty list is caught by the proof it published.
    let counted = &World::new(3, 1).ballots[0];
    let mut net = w.net();
    net.publish(
        Kind::BallotProof,
        Part::Ballot(counted.nullifier),
        counted.to_bytes(),
    );
    let v = verify(&w, &net).await;
    assert_eq!(problem(&v, CheckId::Recount), Some(Problem::Mismatch));
}

#[tokio::test]
async fn records_of_another_publisher_are_not_looked_at() {
    let w = World::new(3, 1);
    let attacker = owner_address(&SolanaAddress([9; 32]));
    // The attacker posts first: a manifest of their own with the same election id, a copy of the real one,
    // and an emptied ballot list.
    let mut net = Net::new(w.id());
    let mut forged = w.manifest.clone();
    forged.arweave.publisher = SolanaAddress([9; 32]);
    forged.keys.admin = key(9).public_key().clone();
    let forged = forged.sign(&key(9)).unwrap().to_canonical_bytes().unwrap();
    let real = w.manifest.clone().sign(&key(2)).unwrap();
    let real = real.to_canonical_bytes().unwrap();
    net.post(&attacker, Kind::Manifest, Part::Only, forged.clone());
    net.post(&attacker, Kind::Manifest, Part::Only, real);
    net.post(&attacker, Kind::Manifest, Part::Only, b"junk".to_vec());
    let empty = list(w.id(), &[]).to_bytes();
    net.post(&attacker, Kind::BallotList, Part::Only, empty);

    // Without the election's own records, nothing is accepted in their place.
    let v = verify(&w, &net).await;
    assert_eq!(problem(&v, CheckId::Manifest), Some(Problem::BadSignature));
    assert_eq!(v.report.verdict(), Verdict::Invalid);
    assert!(v.report.manifest.is_none() && v.own_ballot(&w.ballots[0].nullifier).is_none());

    // With them, the attacker's change nothing.
    let mut net = w.net();
    net.post(&attacker, Kind::Manifest, Part::Only, forged);
    let empty = list(w.id(), &[]).to_bytes();
    net.post(&attacker, Kind::BallotList, Part::Only, empty);
    let v = verify(&w, &net).await;
    assert_eq!(v.report.verdict(), Verdict::Valid, "{:#?}", v.report.checks);

    // The reader's key decides: under another one, the real manifest is not accepted either.
    let v = Verification::open(&net, &w.id(), key(1).public_key(), &|_| {}).await;
    assert_eq!(problem(&v, CheckId::Manifest), Some(Problem::BadSignature));
}

#[tokio::test]
async fn two_signed_manifests_are_a_conflict_and_a_repeated_upload_is_not() {
    let w = World::new(1, 1);
    let mut net = w.net();
    let bytes = |m: &zkv_core::manifest::Manifest| {
        let signed = m.clone().sign(&key(2)).unwrap();
        signed.to_canonical_bytes().unwrap()
    };
    net.publish(Kind::BallotList, Part::Only, w.list.to_bytes());
    let v = verify(&w, &net).await;
    assert_eq!(v.report.verdict(), Verdict::Valid, "{:#?}", v.report.checks);

    // Signed again: other bytes, the same manifest.
    net.publish(Kind::Manifest, Part::Only, bytes(&w.manifest));
    let v = verify(&w, &net).await;
    assert_eq!(v.report.verdict(), Verdict::Valid, "{:#?}", v.report.checks);

    let mut second = w.manifest.clone();
    second.name = "Başka ad".into();
    net.publish(Kind::Manifest, Part::Only, bytes(&second));
    let v = verify(&w, &net).await;
    assert_eq!(problem(&v, CheckId::Manifest), Some(Problem::Conflict));

    // The same for any other record of the publisher.
    let mut net = w.net();
    net.publish(Kind::BallotList, Part::Only, list(w.id(), &[]).to_bytes());
    let v = verify(&w, &net).await;
    assert_eq!(problem(&v, CheckId::BallotList), Some(Problem::Conflict));
}

#[tokio::test]
async fn every_changed_record_is_refused() {
    let w = World::new(3, 1);
    let check = async |change: &dyn Fn(&mut World, &mut Net), id, expected| {
        let mut changed = World::new(3, 1);
        let mut net = w.net();
        change(&mut changed, &mut net);
        let v = verify(&w, &net).await;
        assert_eq!(problem(&v, id), Some(expected), "{:#?}", v.report.checks);
        assert_eq!(v.report.verdict(), Verdict::Invalid);
    };
    let only = Part::Only;

    // One flipped bit on the way, in each item.
    for (kind, id) in [
        (Kind::EligibilityTree, CheckId::EligibilityTree),
        (Kind::VotingTree, CheckId::VotingTree),
        (Kind::BallotList, CheckId::BallotList),
        (Kind::AggregateProof, CheckId::EthereumPacket),
        (Kind::BallotProof, CheckId::Recount),
    ] {
        check(&|_, net| net.corrupt_chunk(kind), id, Problem::Mismatch).await;
    }

    // Trees signed by someone else, and a leaf exchanged under a genuine signature.
    check(
        &|c, net| {
            let root = c.eligibility.root.statement.clone();
            c.eligibility.root = Signed::sign(root, &key(9)).unwrap();
            let bytes = to_canonical_bytes(&c.eligibility).unwrap();
            net.replace(Kind::EligibilityTree, only, bytes);
        },
        CheckId::EligibilityTree,
        Problem::BadSignature,
    )
    .await;
    check(
        &|c, net| {
            let other = Secret::from_bytes([99; 32]).commitment(&c.id());
            c.voting.leaves[2].commitment = other;
            c.voting.leaves.sort_by_key(|l| *l.commitment.digest());
            let bytes = to_canonical_bytes(&c.voting).unwrap();
            net.replace(Kind::VotingTree, only, bytes);
        },
        CheckId::VotingTree,
        Problem::Mismatch,
    )
    .await;

    // A ballot left out of the list: the signed result and its own proof both contradict it.
    for id in [
        CheckId::Result,
        CheckId::EthereumNullifiers,
        CheckId::Recount,
    ] {
        check(
            &|c, net| {
                let shorter = list(c.id(), &c.ballots[1..]).to_bytes();
                net.replace(Kind::BallotList, only, shorter);
            },
            id,
            Problem::Mismatch,
        )
        .await;
    }
    // Two votes exchanged in the list: the sums stay the same, the receipt commitment does not.
    check(
        &|c, net| {
            let (a, b) = (c.list.entries[0].vote, c.list.entries[1].vote);
            assert_ne!(a, b);
            (c.list.entries[0].vote, c.list.entries[1].vote) = (b, a);
            net.replace(Kind::BallotList, only, c.list.to_bytes());
        },
        CheckId::Result,
        Problem::Mismatch,
    )
    .await;

    // A ballot's proof under another ballot's name, then a real proof for another vote.
    check(
        &|c, net| {
            let mut swapped = c.ballots.clone();
            let (first, rest) = swapped.split_at_mut(1);
            std::mem::swap(&mut first[0].proof, &mut rest[0].proof);
            net.remove(Kind::BallotProof);
            for b in &swapped {
                net.publish(Kind::BallotProof, Part::Ballot(b.nullifier), b.to_bytes());
            }
        },
        CheckId::Recount,
        Problem::InvalidProof,
    )
    .await;
    check(
        &|c, net| {
            net.remove(Kind::BallotProof);
            for b in &mut c.ballots {
                b.vote = Vote((b.vote.0 + 1) % 3);
                net.publish(Kind::BallotProof, Part::Ballot(b.nullifier), b.to_bytes());
            }
        },
        CheckId::Recount,
        Problem::Mismatch,
    )
    .await;
}

#[tokio::test]
async fn the_result_must_be_signed_and_equal_the_records() {
    let honest = World::new(3, 1);
    let check = async |change: &dyn Fn(&mut World), expected| {
        let mut w = World::new(3, 1);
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
    // Signed by the administration, but not what was published.
    let resigned = |w: &mut World, f: &dyn Fn(&mut zkv_core::statement::ElectionResult)| {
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
        &|w| {
            resigned(w, &|r| {
                (r.commitments, r.eligible) = (3, 4);
            });
        },
        Problem::Mismatch,
    )
    .await;
    check(
        &|w| {
            resigned(w, &|r| {
                (r.tally, r.valid_ballots) = (vec![1, 1, 0], 2);
            });
        },
        Problem::Mismatch,
    )
    .await;
    // A grouping that does not go with the number of ballots, or beyond the manifest's group size.
    check(&|w| w.packet.groups = 3, Problem::Mismatch).await;
    check(
        &|w| (w.packet.group_depth, w.packet.groups) = (5, 1),
        Problem::Mismatch,
    )
    .await;
    check(&|w| w.packet.group_depth = 200, Problem::Mismatch).await;
}

#[tokio::test]
async fn ethereum_must_hold_the_same_packet_and_nullifiers() {
    let w = World::new(3, 1);
    let mut net = w.net();
    let mut other = World::new(3, 1);
    other.packet.proof[7] ^= 1;
    net.packet = Some(other.packet.to_bytes().unwrap());
    let v = verify(&w, &net).await;
    assert_eq!(
        problem(&v, CheckId::EthereumPacket),
        Some(Problem::Mismatch)
    );

    let mut net = w.net();
    net.recorded.pop();
    let v = verify(&w, &net).await;
    assert_eq!(
        problem(&v, CheckId::EthereumNullifiers),
        Some(Problem::Mismatch)
    );
    let mut net = w.net();
    net.recorded[0] = Secret::from_bytes([99; 32]).nullifier(&w.id()).0.to_bytes();
    let v = verify(&w, &net).await;
    assert_eq!(
        problem(&v, CheckId::EthereumNullifiers),
        Some(Problem::Mismatch)
    );
}

#[tokio::test]
async fn what_cannot_be_read_is_unchecked_never_valid() {
    let w = World::new(3, 1);
    let check = async |change: &dyn Fn(&mut Net), id, expected| {
        let mut net = w.net();
        change(&mut net);
        let v = verify(&w, &net).await;
        assert_eq!(problem(&v, id), Some(expected), "{:#?}", v.report.checks);
        assert_eq!(v.report.check(id).unwrap().status, Status::Unchecked);
        assert_eq!(v.report.verdict(), Verdict::Incomplete);
        v.report
    };
    let packet = CheckId::EthereumPacket;
    let r = check(&|n| n.node_down = true, packet, Problem::Unreachable).await;
    // The signed result still comes from Arweave, and is checked against the list.
    assert!(r.check(CheckId::Result).unwrap().problem.is_none());
    check(&|n| n.chain_id = 1, packet, Problem::OtherChain).await;
    check(&|n| n.packet = None, packet, Problem::NotFound).await;
    check(
        &|n| n.closed = false,
        CheckId::EthereumNullifiers,
        Problem::NotFound,
    )
    .await;

    check(
        &|n| n.gateway_down = true,
        CheckId::Manifest,
        Problem::Unreachable,
    )
    .await;
    check(
        &|n| n.withheld = vec![Kind::Manifest],
        CheckId::Manifest,
        Problem::Unreachable,
    )
    .await;
    check(
        &|n| n.remove(Kind::Manifest),
        CheckId::Manifest,
        Problem::NotFound,
    )
    .await;
    for (kind, id) in [
        (Kind::EligibilityTree, CheckId::EligibilityTree),
        (Kind::VotingTree, CheckId::VotingTree),
        (Kind::BallotList, CheckId::BallotList),
        (Kind::AggregateProof, packet),
        (Kind::BallotProof, CheckId::Recount),
    ] {
        check(&|n| n.remove(kind), id, Problem::NotFound).await;
        check(&|n| n.withheld = vec![kind], id, Problem::Unreachable).await;
    }
    check(
        &|n| n.endless = true,
        CheckId::Manifest,
        Problem::Unreachable,
    )
    .await;
    // Without the list there is nothing to recount.
    check(
        &|n| n.remove(Kind::BallotList),
        CheckId::Recount,
        Problem::Depends,
    )
    .await;
}

#[tokio::test]
async fn an_early_end_of_the_preparation_is_checked_when_there_is_one() {
    let w = World::new(1, 1);
    let order = |ends_at, signer: u8| {
        let end = PreparationEnd {
            election_id: w.id(),
            ends_at,
        };
        to_canonical_bytes(&Signed::sign(end, &key(signer)).unwrap()).unwrap()
    };
    let inside = w.manifest.schedule.preparation_start + 60;
    for (bytes, expected) in [
        (order(inside, 2), None),
        (order(inside, 9), Some(Problem::BadSignature)),
        // It may only shorten the preparation.
        (
            order(w.manifest.schedule.preparation_end + 60, 2),
            Some(Problem::Mismatch),
        ),
    ] {
        let mut net = w.net();
        net.publish(Kind::PreparationEnd, Part::Only, bytes);
        let v = verify(&w, &net).await;
        assert_eq!(problem(&v, CheckId::PreparationEnd), expected);
    }
}

#[tokio::test]
async fn an_unsigned_list_alone_says_nothing_about_a_ballot() {
    let w = World::new(3, 1);
    let mine = &w.ballots[0];
    let receipt = Receipt::new(w.id(), mine.nullifier, mine.vote);
    let receipt = serde_json::to_vec(&Signed::sign(receipt, &key(3)).unwrap()).unwrap();
    // The signed result is nowhere to be read: the list could be anybody's.
    let mut net = w.net();
    net.packet = None;
    net.remove(Kind::AggregateProof);
    let v = verify(&w, &net).await;
    assert_eq!(problem(&v, CheckId::BallotList), None);
    assert_eq!(problem(&v, CheckId::Result), Some(Problem::Depends));
    assert_eq!(v.own_ballot(&mine.nullifier), None);
    assert_eq!(
        v.own_receipt(&receipt).unwrap_err().problem,
        Problem::Depends
    );
    // A list that the signed result contradicts says nothing either.
    let mut net = w.net();
    let shorter = list(w.id(), &w.ballots[1..]).to_bytes();
    net.replace(Kind::BallotList, Part::Only, shorter);
    let v = verify(&w, &net).await;
    assert_eq!(problem(&v, CheckId::Result), Some(Problem::Mismatch));
    assert_eq!(v.own_ballot(&mine.nullifier), None);
}
