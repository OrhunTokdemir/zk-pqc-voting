// SPDX-License-Identifier: MIT OR Apache-2.0

//! The survey proof (`stark::prove_survey`): only the owner of an N_e can answer for it, the answer cannot be
//! changed, and a ballot proof and a survey proof cannot stand in for each other (docs/decisions.md,
//! "Ankette başkasının adına yanıt").

mod common;

use common::{Election, tweak};
use zk_pqc_voting_circuits::ballot::BallotPublic;
use zk_pqc_voting_circuits::stark::{
    BallotInput, SurveyAnswer, SurveyInput, SurveyPublic, deserialize, prove_ballot, prove_survey,
    serialize, verify_ballot, verify_survey,
};
use zkv_core::derive::Secret;
use zkv_core::election::{ElectionId, Vote};

const CHOICES: u32 = 4;
const DEPTH: usize = 3;

fn survey(
    e: &Election,
    s: &Secret,
    answer: SurveyAnswer,
) -> (zk_pqc_voting_circuits::stark::Proof, SurveyPublic) {
    prove_survey(&SurveyInput {
        secret: s,
        election_id: &e.id,
        path: &e.voting_path(s),
        voting_root: e.voting.root(),
        choices: CHOICES,
        answer,
    })
    .unwrap()
}

#[test]
fn an_answer_verifies_for_its_owner_and_its_answer_only() {
    let e = Election::new(3, DEPTH);
    let (me, other) = (&e.voters[0], &e.voters[1]);
    let (proof, public) = survey(&e, me, SurveyAnswer::Confirm);
    assert_eq!(public.nullifier, me.nullifier(&e.id));
    assert_eq!(verify_survey(&proof, &public, DEPTH, CHOICES), Ok(()));
    // The bytes the device sends decode to the same proof.
    let again = deserialize(&serialize(&proof)).unwrap();
    assert_eq!(verify_survey(&again, &public, DEPTH, CHOICES), Ok(()));

    // The other answer, another voter's N_e (public after the result), another root or election.
    let refused = |changed: SurveyPublic| verify_survey(&proof, &changed, DEPTH, CHOICES).is_err();
    assert!(refused(SurveyPublic {
        answer: SurveyAnswer::Dispute,
        ..public.clone()
    }));
    assert!(refused(SurveyPublic {
        nullifier: other.nullifier(&e.id),
        ..public.clone()
    }));
    assert!(refused(SurveyPublic {
        voting_root: tweak(&public.voting_root),
        ..public.clone()
    }));
    assert!(refused(SurveyPublic {
        election_id: ElectionId::random().unwrap(),
        ..public.clone()
    }));
    // The number of choices does not tie an answer to its election: the circuit only checks the vote, which is
    // 0 in every survey statement. The signed voting root and the election id above do.
    assert_eq!(verify_survey(&proof, &public, DEPTH, CHOICES + 1), Ok(()));

    // Somebody who knows only the N_e answers with their own s: the proof is for their own N_e.
    let (theirs, their_public) = survey(&e, other, SurveyAnswer::Dispute);
    assert_ne!(their_public.nullifier, public.nullifier);
    assert!(
        verify_survey(
            &theirs,
            &SurveyPublic {
                answer: SurveyAnswer::Dispute,
                ..public.clone()
            },
            DEPTH,
            CHOICES
        )
        .is_err()
    );
}

#[test]
fn a_ballot_proof_is_no_answer_and_an_answer_is_no_ballot() {
    let e = Election::new(2, DEPTH);
    let me = &e.voters[0];
    // The published ballot proof of this very voter, also for vote 0, which the survey statement uses.
    let (ballot, ballot_public) = prove_ballot(&BallotInput {
        secret: me,
        election_id: &e.id,
        path: &e.voting_path(me),
        voting_root: e.voting.root(),
        vote: Vote(0),
        choices: CHOICES,
    })
    .unwrap();
    assert_eq!(
        verify_ballot(&ballot, &ballot_public, DEPTH, CHOICES),
        Ok(())
    );
    for answer in [SurveyAnswer::Confirm, SurveyAnswer::Dispute] {
        let public = SurveyPublic {
            voting_root: ballot_public.voting_root,
            election_id: ballot_public.election_id,
            nullifier: ballot_public.nullifier,
            answer,
        };
        assert!(
            verify_survey(&ballot, &public, DEPTH, CHOICES).is_err(),
            "{answer:?}"
        );
    }

    let (answer, public) = survey(&e, me, SurveyAnswer::Dispute);
    let as_ballot = BallotPublic {
        voting_root: public.voting_root,
        election_id: public.election_id,
        nullifier: public.nullifier,
        vote: Vote(0),
    };
    assert!(verify_ballot(&answer, &as_ballot, DEPTH, CHOICES).is_err());
}
