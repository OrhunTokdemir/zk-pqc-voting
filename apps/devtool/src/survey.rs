// SPDX-License-Identifier: MIT OR Apache-2.0

//! The survey after the final result (docs/decisions.md, "Ankette başkasının adına yanıt"), as fake voters
//! take part in it:
//!
//! - three attempts that must be refused: an answer for another voter's N_e (with the attacker's own valid
//!   proof), a proof for one answer sent as the other, and a published ballot proof sent as a survey proof;
//! - every fake voter whose ballot counted answers once (every fourth disputes), all at the same time;
//! - one of them answers again, the other way: the first answer must stand;
//! - the published totals must be exactly these answers. The guest in the browser may add one confirmation
//!   at any time after the result, so up to one more confirmation is allowed when there is a guest.

use std::sync::Arc;

use tokio::task::JoinSet;
use zkv_api::voting::{SurveyAnswer, SurveyTotals};
use zkv_core::Vote;
use zkv_core::merkle::MerkleTree;

use crate::device::{self, Ctx, SurveyOutcome, Voter};
use crate::net::Net;
use crate::profile::Run;

/// Which answer the `k`-th counted fake voter gives.
fn planned(k: usize) -> SurveyAnswer {
    if k % 4 == 3 {
        SurveyAnswer::Dispute
    } else {
        SurveyAnswer::Confirm
    }
}

fn other(answer: SurveyAnswer) -> SurveyAnswer {
    match answer {
        SurveyAnswer::Confirm => SurveyAnswer::Dispute,
        SurveyAnswer::Dispute => SurveyAnswer::Confirm,
    }
}

/// Runs the survey for `voters` (the fake voters whose ballot counted) and returns the end check: whether it
/// held, and what was seen.
pub async fn run<P: Run>(
    c: &Ctx,
    voters: &[Arc<Voter>],
    tree: &Arc<MerkleTree<P::Digest>>,
    guest: bool,
) -> Result<(bool, String), String> {
    let mut ok = true;
    let mut attempts = 0;
    let mut refused = 0;
    // The attempts first: none of them may leave anything behind.
    if let [a, b, ..] = voters {
        let mine = P::nullifier(&a.secret, &c.election);
        let tries = [
            // Somebody who knows only a's N_e (public after the result) answers with their own proof.
            (
                SurveyAnswer::Confirm,
                device::survey_proof::<P>(c, b, tree, SurveyAnswer::Confirm).await?,
            ),
            // a's proof for one answer, the other answer in the request.
            (
                SurveyAnswer::Dispute,
                device::survey_proof::<P>(c, a, tree, SurveyAnswer::Confirm).await?,
            ),
            // a's ballot proof, as it is published on Arweave.
            (
                SurveyAnswer::Confirm,
                device::ballot_proof::<P>(c, a, tree, Vote(0)).await?,
            ),
        ];
        for (answer, proof) in tries {
            attempts += 1;
            if matches!(
                device::answer_survey::<P>(c, mine, answer, proof).await?,
                SurveyOutcome::Refused(_)
            ) {
                refused += 1;
            }
        }
    }
    ok &= refused == attempts;

    // Every counted fake voter answers once, all at the same time.
    let mut tasks = JoinSet::new();
    for (k, v) in voters.iter().enumerate() {
        let (c, v, tree) = (c.clone(), v.clone(), tree.clone());
        tasks.spawn(async move {
            let answer = planned(k);
            let proof = device::survey_proof::<P>(&c, &v, &tree, answer).await?;
            let nullifier = P::nullifier(&v.secret, &c.election);
            let outcome = device::answer_survey::<P>(&c, nullifier, answer, proof).await?;
            Ok::<_, String>((answer, outcome))
        });
    }
    let (mut confirm, mut dispute) = (0u32, 0u32);
    let mut lost = Vec::new();
    while let Some(r) = tasks.join_next().await {
        let (answer, outcome) = r.map_err(|_| "survey task failed")??;
        // Only an answer that stands as the first one counts.
        if outcome
            != (SurveyOutcome::Stands {
                answer,
                first: true,
            })
        {
            lost.push(format!("{outcome:?}"));
            continue;
        }
        match answer {
            SurveyAnswer::Confirm => confirm += 1,
            SurveyAnswer::Dispute => dispute += 1,
        }
    }
    ok &= lost.is_empty();

    // A second answer, the other way, leaves the first standing.
    let mut again = "";
    if let Some(a) = voters.first() {
        let answer = other(planned(0));
        let proof = device::survey_proof::<P>(c, a, tree, answer).await?;
        let nullifier = P::nullifier(&a.secret, &c.election);
        let outcome = device::answer_survey::<P>(c, nullifier, answer, proof).await?;
        let stood = outcome
            == SurveyOutcome::Stands {
                answer: planned(0),
                first: false,
            };
        ok &= stood;
        again = if stood {
            "; ikinci yanıt ilkini değiştirmedi"
        } else {
            "; ikinci yanıt ilkini DEĞİŞTİRDİ"
        };
    }

    // The published totals.
    let path = format!("/v1/elections/{}/survey", c.election.to_hex());
    let answer = Net::get(&c.net.voting, &path).await?;
    if !answer.ok() {
        return Err(format!("survey totals: {}", answer.code()));
    }
    let totals: SurveyTotals = answer.json()?;
    let extra = totals.confirm.checked_sub(confirm);
    ok &= totals.dispute == dispute && extra.is_some_and(|e| e <= u32::from(guest));
    Ok((
        ok,
        format!(
            "{} yanıt (onay {confirm}, itiraz {dispute}){}; {attempts} hile denemesinden {refused} reddedildi{again}; \
             yayımlanan toplam: onay {}, itiraz {}",
            confirm + dispute,
            if lost.is_empty() {
                String::new()
            } else {
                format!(", kabul edilmeyen {}: {}", lost.len(), lost.join(", "))
            },
            totals.confirm,
            totals.dispute
        ),
    ))
}
