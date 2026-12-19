// SPDX-License-Identifier: MIT OR Apache-2.0

//! The voter's device against services in memory ([`world`]): an election from registration to the
//! result, and every answer the device must refuse. The browser build runs the same code
//! (`crates/wasm/test/wasm.test.mjs`, `apps/voter-web/test/`).

mod world;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use world::{CHOICES, Fault, IDENTITY, PASSWORD, Serve, Services, World, election_id, key};
use zk_pqc_voting_wasm::device::{
    ActiveKey, Anchors, BallotView, CommitmentView, Device, Outgoing,
};
use zk_pqc_voting_wasm::error::{Error, Result};
use zk_pqc_voting_wasm::exchange::{Answer, Exchange};
use zkv_api::images::{CandidateImage, CandidateImages};
use zkv_api::profile::{Narrow, Wide};
use zkv_api::voting::{ElectionPhase, SurveyAnswer};
use zkv_api::{API_VERSION, ImageBytes};
use zkv_core::Vote;
use zkv_core::statement::{PreparationEnd, Signed};

/// Any time before the test gateway's keys expire.
const NOW: u64 = world::CUTOFF;

fn device<P: Serve>(w: &Services<P>) -> Device {
    let (admin, edevlet) = w.anchors();
    Device::new(Anchors::from_base64(&admin, &edevlet).unwrap())
}

/// Through the relay, as the application sends it. Encrypts a fresh request each time.
fn send<P: Serve>(w: &mut Services<P>, d: &Device, request: &Outgoing) -> Answer {
    let mut exchange = Exchange::seal(d.gateway(NOW).unwrap(), request).unwrap();
    let encrypted = w.relay(exchange.body()).expect("the gateway decrypts it");
    exchange.open(&encrypted).unwrap()
}

fn fetch_list<P: Serve>(w: &mut Services<P>, d: &mut Device) -> Result<usize> {
    let (status, body) = w.voting(false, "GET", "/v1/elections", &[]);
    d.accept_elections(status, &body)
}

fn fetch_keys<P: Serve>(w: &mut Services<P>, d: &mut Device) -> Result<()> {
    let (status, body) = w.ohttp_keys();
    d.accept_ohttp_keys(status, &body, NOW)
}

fn register<P: Serve>(w: &mut Services<P>, d: &mut Device) -> Result<()> {
    let body = d.registration_request(IDENTITY, PASSWORD)?;
    let (status, answer) = w.edevlet_identified("POST", "/v1/registration", &body);
    d.registration_answer(status, &answer)
}

fn fetch_eligibility<P: Serve>(w: &mut Services<P>, d: &mut Device) -> Result<()> {
    let path = format!("/v1/elections/{}/eligibility", election_id().to_hex());
    let (status, body) = w.edevlet_anonymous(false, "GET", &path, &[]);
    d.accept_eligibility_tree(&election_id(), status, &body)
}

fn fetch_voting_tree<P: Serve>(w: &mut Services<P>, d: &mut Device) -> Result<()> {
    let path = format!("/v1/elections/{}/voting-tree", election_id().to_hex());
    let (status, body) = w.voting(false, "GET", &path, &[]);
    d.accept_voting_tree(&election_id(), status, &body)
}

/// A device with a new s, the checked list and the gateway's keys, registered, in an election of profile `P`.
fn registered<P: Serve>() -> (Services<P>, Device) {
    let mut w = Services::<P>::new();
    let mut d = device(&w);
    d.generate(false).unwrap();
    assert_eq!(fetch_list(&mut w, &mut d), Ok(0));
    fetch_keys(&mut w, &mut d).unwrap();
    register(&mut w, &mut d).unwrap();
    w.phase = ElectionPhase::Preparation;
    (w, d)
}

/// [`registered`] with an accepted commitment, in the voting phase.
fn prepared<P: Serve>() -> (Services<P>, Device) {
    let (mut w, mut d) = registered::<P>();
    let id = election_id();
    fetch_eligibility(&mut w, &mut d).unwrap();
    d.prove_permit(&id).unwrap();
    let a = send(&mut w, &d, &d.permit_request(&id).unwrap());
    d.permit_answer(&id, a.status, &a.body).unwrap();
    let a = send(&mut w, &d, &d.commitment_request(&id).unwrap());
    assert_eq!(d.commitment_answer(&id, a.status, &a.body), Ok(true));
    w.phase = ElectionPhase::Voting;
    (w, d)
}

fn cast<P: Serve>(w: &mut Services<P>, d: &mut Device, vote: u32) -> Result<bool> {
    let id = election_id();
    fetch_voting_tree(w, d)?;
    d.prove_ballot(&id, Vote(vote))?;
    let a = send(w, d, &d.ballot_request(&id)?);
    d.ballot_answer(&id, a.status, &a.body)
}

fn ballot(d: &Device) -> BallotView {
    d.election(&election_id()).unwrap().ballot
}

/// Every spelling of `bytes` a request could carry.
fn spellings(bytes: &[u8]) -> Vec<String> {
    let hex = hex::encode(bytes);
    vec![
        hex.to_uppercase(),
        hex,
        B64.encode(bytes).trim_end_matches('=').to_owned(),
        serde_json::to_string(bytes).unwrap(),
    ]
}

/// The JSON text of a value as a request carries it (its hex, without the quotes).
fn hex_of(value: &impl serde::Serialize) -> String {
    serde_json::to_value(value)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

/// The whole election, and what the services saw of it: s in no request, K in the registration only,
/// everything else that names the voter's values only through the relay, every relayed request padded to
/// the profile's buckets.
fn an_election_from_registration_to_the_result<P: Serve>() {
    let (mut w, mut d) = prepared::<P>();
    let id = election_id();
    assert_eq!(
        d.election(&id).unwrap().commitment,
        CommitmentView::Accepted
    );

    // Decisions take a while: the first answer is "pending", a status query brings the receipt.
    w.slow_decisions = 1;
    assert_eq!(cast(&mut w, &mut d, 1), Ok(false));
    assert_eq!(ballot(&d), BallotView::Cast { vote: Vote(1) });
    // While a ballot waits no other vote can be proved.
    assert_eq!(d.prove_ballot(&id, Vote(2)), Err(Error::WrongStep));
    let a = send(&mut w, &d, &d.ballot_status_request(&id).unwrap());
    assert_eq!(d.ballot_answer(&id, a.status, &a.body), Ok(true));
    let BallotView::Counted { receipt } = ballot(&d) else {
        panic!("not counted: {:?}", ballot(&d));
    };
    assert_eq!(receipt.vote, Vote(1));
    // N_e as the verification link carries it: 64 hex characters in BabyBear⁴, 120 in BabyBear⁸.
    assert_eq!(receipt.nullifier.len(), 2 * P::DIGEST_LEN * 4);
    assert!(d.receipt_file(&id).unwrap().contains(&receipt.nullifier));

    // The survey opens with the final result.
    assert_eq!(
        d.prove_survey(&id, SurveyAnswer::Confirm),
        Err(Error::WrongStep)
    );
    w.phase = ElectionPhase::Final;
    let path = format!("/v1/elections/{}/result", id.to_hex());
    let (status, body) = w.voting(false, "GET", &path, &[]);
    assert_eq!(
        d.accept_result(&id, status, &body).unwrap().tally(),
        [0, 1, 0]
    );

    // The survey: the device proves its answer, the first one stands, a later one learns it.
    assert_eq!(fetch_list(&mut w, &mut d), Ok(0));
    assert_eq!(d.survey_request(&id).err(), Some(Error::WrongStep));
    d.prove_survey(&id, SurveyAnswer::Confirm).unwrap();
    let a = send(&mut w, &d, &d.survey_request(&id).unwrap());
    let stands = d.survey_answer(a.status, &a.body).unwrap();
    assert_eq!((stands.answer, stands.first), (SurveyAnswer::Confirm, true));
    d.prove_survey(&id, SurveyAnswer::Dispute).unwrap();
    let a = send(&mut w, &d, &d.survey_request(&id).unwrap());
    let stands = d.survey_answer(a.status, &a.body).unwrap();
    assert_eq!(
        (stands.answer, stands.first),
        (SurveyAnswer::Confirm, false)
    );

    // --- What left the device ---
    let secret = zk_pqc_voting_wasm::phrase::from_words(&d.phrase().unwrap()).unwrap();
    for text in spellings(secret.expose_bytes()) {
        assert!(w.seen.iter().all(|r| !r.body.contains(&text)));
        assert!(w.seen.iter().all(|r| !r.path.contains(&text)));
    }
    // Both profiles' K (one s gives both), in the registration only.
    for k in [
        secret.registration_key().to_hex(),
        secret.registration_key_wide().to_hex(),
    ] {
        let with_k: Vec<_> = w.seen.iter().filter(|r| r.body.contains(&k)).collect();
        assert_eq!(with_k.len(), 1);
        assert_eq!(
            (with_k[0].service, with_k[0].path.as_str()),
            ("edevlet", "/v1/registration")
        );
    }
    for (value, count) in [
        (hex_of(&P::commitment(&secret, &id)), 2), // permit, commitment
        (P::nullifier_hex(&P::nullifier(&secret, &id)), 4), // ballot, status, two survey answers
    ] {
        let with: Vec<_> = w.seen.iter().filter(|r| r.body.contains(&value)).collect();
        assert_eq!(with.len(), count);
        assert!(with.iter().all(|r| r.through_relay));
        assert!(w.seen.iter().all(|r| !r.path.contains(&value)));
    }
    // Every request through the relay filled exactly the profile's buckets: in BabyBear⁸ a status query
    // looks like a ballot.
    // permit, commitment, ballot, status, two survey answers
    assert_eq!(w.relayed_buckets.len(), 6);
    assert!(
        w.relayed_buckets.iter().all(|&b| b == P::REQUEST_BUCKETS),
        "{:?}",
        w.relayed_buckets
    );
}

#[test]
fn an_election_from_registration_to_the_result_babybear4() {
    an_election_from_registration_to_the_result::<Narrow>();
}

#[test]
fn an_election_from_registration_to_the_result_babybear8() {
    an_election_from_registration_to_the_result::<Wide>();
}

/// The record that is encrypted for storage brings everything back, on a device that has only the keys.
fn a_stored_device_goes_on_where_it_stopped<P: Serve>() {
    let (mut w, mut d) = prepared::<P>();
    let id = election_id();
    w.slow_decisions = 1;
    assert_eq!(cast(&mut w, &mut d, 0), Ok(false));
    let record = d.export().unwrap();

    let mut again = device(&w);
    assert_eq!(again.phrase().err(), Some(Error::Locked));
    again.import(&record).unwrap();
    assert!(again.is_registered());
    fetch_list(&mut w, &mut again).unwrap();
    fetch_keys(&mut w, &mut again).unwrap();
    assert_eq!(ballot(&again), BallotView::Cast { vote: Vote(0) });
    // The same ballot is sent again, not a new one; it counted already, so its receipt comes back.
    let a = send(&mut w, &again, &again.ballot_request(&id).unwrap());
    assert_eq!(again.ballot_answer(&id, a.status, &a.body), Ok(true));
    assert!(matches!(ballot(&again), BallotView::Counted { .. }));

    for broken in [&record[..record.len() - 1], &record[1..], &[]] {
        assert_eq!(again.import(broken), Err(Error::BadRecord));
    }
    // A failed import leaves the device as it was.
    assert!(matches!(ballot(&again), BallotView::Counted { .. }));
}

#[test]
fn a_stored_device_goes_on_where_it_stopped_babybear4() {
    a_stored_device_goes_on_where_it_stopped::<Narrow>();
}

#[test]
fn a_stored_device_goes_on_where_it_stopped_babybear8() {
    a_stored_device_goes_on_where_it_stopped::<Wide>();
}

/// The recovery phrase on a second device: the same K is not registered again, and the commitment and the
/// ballot are found at the server.
fn a_restored_device_finds_its_commitment_and_its_receipt<P: Serve>() {
    let (mut w, mut d) = prepared::<P>();
    let id = election_id();
    cast(&mut w, &mut d, 2).unwrap();

    let mut second = device(&w);
    second.restore(&d.phrase().unwrap(), false).unwrap();
    assert_eq!(second.fingerprint(), d.fingerprint());
    let body = Device::registration_status_request(IDENTITY, PASSWORD).unwrap();
    let (status, answer) = w.edevlet_identified("POST", "/v1/registration/status", &body);
    assert_eq!(
        second.registration_status_answer(status, &answer),
        Ok(ActiveKey::Mine)
    );
    fetch_list(&mut w, &mut second).unwrap();
    fetch_keys(&mut w, &mut second).unwrap();
    let a = send(
        &mut w,
        &second,
        &second.commitment_status_request(&id).unwrap(),
    );
    assert_eq!(second.commitment_answer(&id, a.status, &a.body), Ok(true));
    let a = send(&mut w, &second, &second.ballot_status_request(&id).unwrap());
    assert_eq!(second.ballot_answer(&id, a.status, &a.body), Ok(true));
    // This device sent nothing, so it cannot say "your vote counted": it shows the counted one.
    let BallotView::Other { sent, receipt } = ballot(&second) else {
        panic!("{:?}", ballot(&second));
    };
    assert_eq!((sent, receipt.vote), (None, Vote(2)));
    assert_eq!(second.prove_ballot(&id, Vote(0)), Err(Error::WrongStep));
}

#[test]
fn a_restored_device_finds_its_commitment_and_its_receipt_babybear4() {
    a_restored_device_finds_its_commitment_and_its_receipt::<Narrow>();
}

#[test]
fn a_restored_device_finds_its_commitment_and_its_receipt_babybear8() {
    a_restored_device_finds_its_commitment_and_its_receipt::<Wide>();
}

/// Another ballot with this N_e counted: the device keeps the genuine receipt and says so.
fn a_rival_ballot_is_reported<P: Serve>() {
    let (mut w, mut d) = prepared::<P>();
    w.faults.insert(Fault::RivalBallot);
    assert_eq!(cast(&mut w, &mut d, 1), Ok(true));
    let BallotView::Other { sent, receipt } = ballot(&d) else {
        panic!("{:?}", ballot(&d));
    };
    assert_eq!((sent, receipt.vote), (Some(Vote(1)), Vote(2)));
}

#[test]
fn a_rival_ballot_is_reported_babybear4() {
    a_rival_ballot_is_reported::<Narrow>();
}

#[test]
fn a_rival_ballot_is_reported_babybear8() {
    a_rival_ballot_is_reported::<Wide>();
}

fn forged_receipts_are_refused_and_the_ballot_stays_open<P: Serve>() {
    let (mut w, mut d) = prepared::<P>();
    w.faults.insert(Fault::ForgedReceipt);
    assert_eq!(cast(&mut w, &mut d, 1), Err(Error::BadSignature));
    assert_eq!(ballot(&d), BallotView::Cast { vote: Vote(1) });
    let id = election_id();
    assert_eq!(d.receipt_file(&id), Err(Error::WrongStep));

    w.faults = [Fault::ReceiptOfAnotherElection].into();
    let a = send(&mut w, &d, &d.ballot_status_request(&id).unwrap());
    assert_eq!(
        d.ballot_answer(&id, a.status, &a.body),
        Err(Error::WrongValue)
    );

    // One flipped bit anywhere in the signature.
    w.faults.clear();
    let a = send(&mut w, &d, &d.ballot_status_request(&id).unwrap());
    let mut json: serde_json::Value = serde_json::from_slice(&a.body).unwrap();
    let mut signature = B64
        .decode(json["receipt"]["signature"].as_str().unwrap())
        .unwrap();
    signature[100] ^= 1;
    json["receipt"]["signature"] = B64.encode(signature).into();
    assert_eq!(
        d.ballot_answer(&id, 200, &serde_json::to_vec(&json).unwrap()),
        Err(Error::BadSignature)
    );
    // The genuine one is accepted afterwards.
    assert_eq!(d.ballot_answer(&id, a.status, &a.body), Ok(true));
    assert!(matches!(ballot(&d), BallotView::Counted { .. }));
}

#[test]
fn forged_receipts_are_refused_and_the_ballot_stays_open_babybear4() {
    forged_receipts_are_refused_and_the_ballot_stays_open::<Narrow>();
}

#[test]
fn forged_receipts_are_refused_and_the_ballot_stays_open_babybear8() {
    forged_receipts_are_refused_and_the_ballot_stays_open::<Wide>();
}

// --- Checks that need no proof --------------------------------------------------------------------------------

#[test]
fn only_manifests_of_the_built_in_keys_are_listed() {
    let mut w = World::new();
    let mut d = device(&w);
    for fault in [Fault::ForgedManifest, Fault::ForeignEdevletKey] {
        w.faults = [fault].into();
        assert_eq!(fetch_list(&mut w, &mut d), Ok(1), "{fault:?}");
        assert!(d.elections().is_empty());
        assert_eq!(
            d.election(&election_id()).err(),
            Some(Error::UnknownElection)
        );
    }
    w.faults.clear();
    assert_eq!(fetch_list(&mut w, &mut d), Ok(0));
    let shown = d.elections();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].candidates.len() as u32 + 1, CHOICES);
}

#[test]
fn the_preparation_ends_early_only_by_the_administrations_signature() {
    let mut w = World::new();
    let mut d = device(&w);
    let announced = world::manifest().schedule;
    let order = |ends_at, signer: u8| {
        let end = PreparationEnd {
            election_id: election_id(),
            ends_at,
        };
        Some(Signed::sign(end, &key(signer)).unwrap())
    };
    let shown = |w: &mut World, d: &mut Device| {
        assert_eq!(fetch_list(w, d), Ok(0));
        let e = d.election(&election_id()).unwrap();
        (e.schedule.preparation_end, e.announced_preparation_end)
    };
    let end = announced.preparation_end;
    assert_eq!(shown(&mut w, &mut d), (end, None));

    // The administration (key 2) ends it earlier: the screen shows that time and the announced one.
    w.preparation_end = order(end - 60, 2);
    assert_eq!(shown(&mut w, &mut d), (end - 60, Some(end)));

    // Signed by someone else, or moving the end later or before the start: the announced time stands.
    for (ends_at, signer) in [
        (end - 60, 9),
        (end + 60, 2),
        (end, 2),
        (announced.preparation_start, 2),
    ] {
        w.preparation_end = order(ends_at, signer);
        assert_eq!(shown(&mut w, &mut d), (end, None), "{ends_at} {signer}");
    }
}

#[test]
fn a_second_manifest_for_a_known_election_stops_the_device() {
    let (mut w, mut d) = registered::<Narrow>();
    // The first step of the election records its manifest. The status answer is enough; no proof needed.
    let id = election_id();
    let secret = zk_pqc_voting_wasm::phrase::from_words(&d.phrase().unwrap()).unwrap();
    let accepted = serde_json::json!({
        "v": 1, "commitment": secret.commitment(&id).to_hex(), "state": {"state": "accepted"},
    });
    d.commitment_answer(&id, 200, &serde_json::to_vec(&accepted).unwrap())
        .unwrap();

    w.faults.insert(Fault::ChangedManifest);
    assert_eq!(fetch_list(&mut w, &mut d), Ok(0));
    assert!(d.election(&id).unwrap().changed_manifest);
    assert_eq!(
        d.ballot_status_request(&id).err(),
        Some(Error::ChangedManifest)
    );
    assert_eq!(
        d.prove_ballot(&id, Vote(0)).err(),
        Some(Error::ChangedManifest)
    );
}

#[test]
fn only_current_gateway_keys_signed_by_the_administration_are_used() {
    let (mut w, mut d) = registered::<Narrow>();
    let id = election_id();
    assert!(d.gateway(NOW).is_ok());
    for (fault, error) in [
        (Fault::ForgedOhttpKeys, Error::UntrustedOhttpKeys),
        (Fault::ExpiredOhttpKeys, Error::ExpiredOhttpKeys),
    ] {
        w.faults = [fault].into();
        assert_eq!(fetch_keys(&mut w, &mut d), Err(error));
        // The keys in use are dropped too: nothing goes out until a good answer comes.
        assert_eq!(d.gateway(NOW).err(), Some(Error::NoOhttpKeys));
    }
    w.faults.clear();
    fetch_keys(&mut w, &mut d).unwrap();
    // A page left open: the keys expire while the device holds them.
    assert_eq!(
        d.gateway(5_000_000_000).err(),
        Some(Error::ExpiredOhttpKeys)
    );

    // The gateway's key changed: the relay says 400, and the device's new keys work again.
    w.rotate_gateway_key(6);
    let request = d.commitment_status_request(&id).unwrap();
    let old = Exchange::seal(d.gateway(NOW).unwrap(), &request).unwrap();
    assert!(w.relay(old.body()).is_none());
    fetch_keys(&mut w, &mut d).unwrap();
    let a = send(&mut w, &d, &request);
    assert_eq!(a.status, 404);
    assert_eq!(
        d.commitment_answer(&id, a.status, &a.body),
        Err(Error::ServerNotFound)
    );
}

#[test]
fn an_exchange_opens_only_its_own_answer_and_only_once() {
    let (mut w, d) = registered::<Narrow>();
    let request = d.commitment_status_request(&election_id()).unwrap();
    let gateway = d.gateway(NOW).unwrap();
    let (mut a, mut b) = (
        Exchange::seal(gateway, &request).unwrap(),
        Exchange::seal(gateway, &request).unwrap(),
    );
    // Two encryptions of one request look unrelated but have the same size.
    assert_ne!(a.body(), b.body());
    assert_eq!(a.body().len(), b.body().len());
    let answer_a = w.relay(a.body()).unwrap();
    assert_eq!(b.open(&answer_a).err(), Some(Error::Ohttp));
    assert_eq!(a.open(&answer_a).unwrap().status, 404);
    assert_eq!(a.open(&answer_a).err(), Some(Error::WrongStep));
}

#[test]
fn registration_is_believed_only_for_this_k() {
    let mut w = World::new();
    let mut d = device(&w);
    assert_eq!(
        d.registration_request(IDENTITY, PASSWORD).err(),
        Some(Error::Locked)
    );
    d.generate(false).unwrap();
    // Drawing or restoring a secret over an existing one must be asked for.
    assert_eq!(d.generate(false), Err(Error::SecretExists));

    let body = d.registration_request(IDENTITY, "wrong").unwrap();
    let (status, answer) = w.edevlet_identified("POST", "/v1/registration", &body);
    assert_eq!(
        d.registration_answer(status, &answer),
        Err(Error::ServerUnauthorized)
    );
    w.faults.insert(Fault::WrongAcknowledgement);
    assert_eq!(register(&mut w, &mut d), Err(Error::WrongValue));
    assert!(!d.is_registered());
    w.faults.clear();
    register(&mut w, &mut d).unwrap();
    assert!(d.is_registered());

    // Someone registers another K for the same identity: the status query shows it.
    let mut other = device(&w);
    other.generate(false).unwrap();
    register(&mut w, &mut other).unwrap();
    let body = Device::registration_status_request(IDENTITY, PASSWORD).unwrap();
    let (status, answer) = w.edevlet_identified("POST", "/v1/registration/status", &body);
    assert_eq!(
        d.registration_status_answer(status, &answer),
        Ok(ActiveKey::Another)
    );
}

fn trees_that_are_forged_or_lack_the_voter_are_refused<P: Serve>() {
    let (mut w, mut d) = registered::<P>();
    for (fault, error) in [
        (Fault::ForgedEligibilityTree, Error::BadSignature),
        (Fault::NotEligible, Error::NotEligible),
    ] {
        w.faults = [fault].into();
        assert_eq!(fetch_eligibility(&mut w, &mut d), Err(error), "{fault:?}");
        assert_eq!(d.prove_permit(&election_id()), Err(Error::WrongStep));
    }
    w.faults.clear();
    fetch_eligibility(&mut w, &mut d).unwrap();

    // The voting tree holds only the other voters: this device's C_e is missing.
    w.phase = ElectionPhase::Voting;
    assert_eq!(
        fetch_voting_tree(&mut w, &mut d),
        Err(Error::NotInVotingTree)
    );
    assert_eq!(
        d.prove_ballot(&election_id(), Vote(0)),
        Err(Error::WrongStep)
    );
    assert_eq!(
        d.prove_ballot(&election_id(), Vote(CHOICES)),
        Err(Error::InvalidVote)
    );
}

#[test]
fn trees_that_are_forged_or_lack_the_voter_are_refused_babybear4() {
    trees_that_are_forged_or_lack_the_voter_are_refused::<Narrow>();
}

#[test]
fn trees_that_are_forged_or_lack_the_voter_are_refused_babybear8() {
    trees_that_are_forged_or_lack_the_voter_are_refused::<Wide>();
}

fn forged_and_premature_results_are_refused<P: Serve>() {
    let (mut w, d) = registered::<P>();
    let path = format!("/v1/elections/{}/result", election_id().to_hex());
    let fetch = |w: &mut Services<P>| {
        let (status, body) = w.voting(false, "GET", &path, &[]);
        d.accept_result(&election_id(), status, &body)
    };
    assert_eq!(fetch(&mut w).err(), Some(Error::ServerWrongPhase));
    w.phase = ElectionPhase::Final;
    w.faults.insert(Fault::ForgedResult);
    assert_eq!(fetch(&mut w).err(), Some(Error::BadSignature));
    w.faults.clear();
    assert_eq!(fetch(&mut w).unwrap().valid_ballots(), 0);
}

#[test]
fn forged_and_premature_results_are_refused_babybear4() {
    forged_and_premature_results_are_refused::<Narrow>();
}

#[test]
fn forged_and_premature_results_are_refused_babybear8() {
    forged_and_premature_results_are_refused::<Wide>();
}

/// Only a picture with the signed digest comes out; one that does not match is left out and stops nothing.
#[test]
fn only_the_signed_pictures_are_shown() {
    let mut w = World::new();
    let mut d = device(&w);
    let id = election_id();
    let path = format!("/v1/elections/{}/images", id.to_hex());
    let (status, good) = w.voting(false, "GET", &path, &[]);
    assert_eq!(
        d.accept_images(&id, status, &good).err(),
        Some(Error::UnknownElection),
        "nothing is believed before the manifest is checked"
    );
    fetch_list(&mut w, &mut d).unwrap();
    let view = d.election(&id).unwrap();
    assert_eq!(
        view.candidates.iter().map(|c| c.image).collect::<Vec<_>>(),
        [true, false]
    );

    let shown = d.accept_images(&id, status, &good).unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(
        (shown[0].vote, shown[0].media_type),
        (Vote(0), "image/jpeg")
    );
    assert_eq!(shown[0].data, world::PICTURE);

    w.faults.insert(Fault::ForgedImage);
    let (status, forged) = w.voting(false, "GET", &path, &[]);
    assert_eq!(d.accept_images(&id, status, &forged), Ok(vec![]));

    // The right picture under another candidate's number, under none, or a second time.
    let image = |number: u32| CandidateImage {
        number,
        data: ImageBytes(world::PICTURE.to_vec()),
    };
    let answer = |numbers: &[u32]| {
        serde_json::to_vec(&CandidateImages {
            v: API_VERSION,
            images: numbers.iter().map(|&n| image(n)).collect(),
        })
        .unwrap()
    };
    for numbers in [&[2u32][..], &[0], &[3], &[u32::MAX], &[]] {
        assert_eq!(d.accept_images(&id, 200, &answer(numbers)), Ok(vec![]));
    }
    assert_eq!(
        d.accept_images(&id, 200, &answer(&[1, 2, 1])),
        Ok(shown),
        "once, for the first candidate"
    );
    assert_eq!(
        d.accept_images(&id, 200, b"{}").err(),
        Some(Error::MalformedAnswer)
    );
}

/// Answers that are not what the API describes never panic and never change the device.
#[test]
fn malformed_answers_are_refused() {
    let (mut w, mut d) = registered::<Narrow>();
    let id = election_id();
    let (_, list) = w.voting(false, "GET", "/v1/elections", &[]);
    let text = String::from_utf8(list).unwrap();
    for bad in [
        String::new(),
        "{}".into(),
        "[]".into(),
        "<html>".into(),
        text.replacen("\"v\":1", "\"v\":2", 1),
        text.replacen("\"v\":1", "\"v\":1,\"extra\":0", 1),
    ] {
        assert_eq!(
            d.accept_elections(200, bad.as_bytes()),
            Err(Error::MalformedAnswer),
            "{bad:.20}"
        );
        assert!(d.ballot_answer(&id, 200, bad.as_bytes()).is_err());
        assert!(d.commitment_answer(&id, 200, bad.as_bytes()).is_err());
        assert!(d.accept_result(&id, 200, bad.as_bytes()).is_err());
    }
    // An error page of something in between keeps its meaning.
    assert_eq!(
        d.accept_elections(429, b"slow down"),
        Err(Error::ServerRateLimited)
    );
    assert_eq!(
        d.accept_elections(502, b"<html>"),
        Err(Error::ServerUnavailable)
    );
    assert_eq!(d.elections().len(), 1);
}

#[test]
fn the_built_in_keys_must_be_two_different_keys() {
    let (admin, edevlet) = World::new().anchors();
    assert!(Anchors::from_base64(&admin, &edevlet).is_ok());
    for (a, e) in [
        (admin.as_str(), admin.as_str()),
        ("", edevlet.as_str()),
        (admin.as_str(), "not a key"),
    ] {
        assert_eq!(Anchors::from_base64(a, e).err(), Some(Error::BadAnchor));
    }
    // Nothing signed by the key of the tests' forger is ever believed, so it must not be an anchor.
    assert_ne!(key(9).public_key().to_base64(), admin);
}
