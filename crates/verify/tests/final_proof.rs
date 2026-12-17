// SPDX-License-Identifier: MIT OR Apache-2.0

//! The final proof of a small election (5 ballots, groups of 2: three groups, an uneven merge tree), checked
//! from the published records alone: the short way, every layer, and with changed layers.
//!
//! Heavy (recursive proofs, ~1.5 GB): ignored by default, `make test-heavy`.

mod common;

use common::{Net, World, key};
use zk_pqc_voting_verify::{CheckId, Problem, Status, Verdict, Verification};
use zkv_api::publication::{Kind, LayerId, LayerProofItem, Part};
use zkv_api::{API_VERSION, ProofBytes};
use zkv_circuits::aggregate::serialize_agg;
use zkv_circuits::ballot::Ballot;
use zkv_circuits::election::{ElectionAggregate, Options, aggregate_election};
use zkv_circuits::merge::{Place, layers, level_places, samples};

/// Proves the world's ballots and puts the real final proof into its packet.
fn aggregate(w: &mut World) -> ElectionAggregate {
    let ballots: Vec<Ballot> = w
        .ballots
        .iter()
        .map(|b| Ballot {
            nullifier: b.nullifier,
            vote: b.vote,
            proof: b.proof.0.clone(),
        })
        .collect();
    let options = Options {
        max_group_depth: usize::from(w.packet.group_depth),
        merge: true,
        ..Options::default()
    };
    let agg = aggregate_election(&ballots, &w.shape(), &options, &|_| {}).unwrap();
    let root = agg.merged.as_ref().unwrap().root();
    w.packet.statement = root.statement.to_u32s();
    w.packet.proof = serialize_agg(&root.proof);
    agg
}

/// The published form of the proof at `place`.
fn layer(w: &World, agg: &ElectionAggregate, place: Place) -> LayerProofItem {
    let node = &agg.merged.as_ref().unwrap().levels[place.0][place.1];
    LayerProofItem {
        v: API_VERSION,
        election_id: w.id(),
        layer: LayerId {
            level: place.0 as u8,
            index: place.1 as u32,
        },
        statement: node.statement.to_u32s(),
        proof: ProofBytes(serialize_agg(&node.proof)),
    }
}

fn publish(net: &mut Net, item: &LayerProofItem) {
    net.publish(Kind::LayerProof, Part::Layer(item.layer), item.to_bytes());
}

async fn check(w: &World, net: &Net, all_layers: bool) -> (Status, Option<Problem>, String) {
    let mut v = Verification::open(net, &w.id(), key(2).public_key(), &|_| {}).await;
    assert_eq!(v.report.verdict(), Verdict::Valid, "{:#?}", v.report.checks);
    v.final_proof(all_layers, &|_| {}).await;
    let c = v.report.check(CheckId::FinalProof).unwrap();
    (c.status, c.problem, c.detail.clone())
}

#[tokio::test]
#[ignore = "heavy: make test-heavy"]
async fn the_final_proof_is_checked_from_the_published_records() {
    let mut w = World::new(5, 1);
    let agg = aggregate(&mut w);
    let items: Vec<LayerProofItem> = layers(3).iter().map(|&p| layer(&w, &agg, p)).collect();
    // Three groups: 0-0, 0-1, 0-2 and the merge 1-0; the carried group is published once.
    assert_eq!(items.len(), 4);
    assert_eq!(level_places(3)[1], [(1, 0), (0, 2)]);
    let net = |items: &[LayerProofItem]| {
        let mut net = w.net();
        for item in items {
            publish(&mut net, item);
        }
        net
    };

    for all_layers in [false, true] {
        let (status, _, detail) = check(&w, &net(&items), all_layers).await;
        assert_eq!(status, Status::Passed, "{detail}");
    }

    // A missing layer: nothing can be said. (With three groups every layer is also a sample.)
    assert_eq!(samples(3), layers(3));
    let (status, problem, detail) = check(&w, &net(&items[1..]), false).await;
    assert_eq!(
        (status, problem),
        (Status::Unchecked, Some(Problem::NotFound)),
        "{detail}"
    );

    // A layer that claims another statement, or holds another place's proof.
    let mut changed = items.clone();
    let count = changed[1].statement.len() - 1;
    changed[1].statement[count] -= 1;
    let (_, problem, detail) = check(&w, &net(&changed), false).await;
    assert_eq!(problem, Some(Problem::InvalidProof), "{detail}");
    let mut changed = items.clone();
    changed[0].proof = items[1].proof.clone();
    let (_, problem, detail) = check(&w, &net(&changed), false).await;
    assert_eq!(problem, Some(Problem::InvalidProof), "{detail}");
    // One of another election.
    let mut changed = items.clone();
    changed[0].election_id = World::new(1, 1).id();
    let (_, problem, detail) = check(&w, &net(&changed), false).await;
    assert_eq!(problem, Some(Problem::Mismatch), "{detail}");

    // The final proof itself: a group's proof in its place, then a statement of another result.
    let honest = (w.packet.statement.clone(), w.packet.proof.clone());
    w.packet.proof = items[0].proof.0.clone();
    let mut forged = w.net();
    items.iter().for_each(|i| publish(&mut forged, i));
    let (_, problem, detail) = check(&w, &forged, false).await;
    assert_eq!(problem, Some(Problem::InvalidProof), "{detail}");
    (w.packet.statement, w.packet.proof) = (items[0].statement.clone(), honest.1);
    let (_, problem, detail) = check(&w, &w.net(), false).await;
    assert_eq!(problem, Some(Problem::Mismatch), "{detail}");
}

#[tokio::test]
async fn an_election_without_a_ballot_has_no_proof_to_check() {
    let mut w = World::new(2, 1);
    w.ballots.clear();
    w.list = common::list(w.id(), &[]);
    w.count();
    let (status, _, detail) = check(&w, &w.net(), false).await;
    assert_eq!(status, Status::Passed);
    assert!(detail.contains("no valid ballot"), "{detail}");
}
