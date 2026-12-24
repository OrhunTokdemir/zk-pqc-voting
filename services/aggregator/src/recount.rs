// SPDX-License-Identifier: MIT OR Apache-2.0

//! The count of a **BabyBear⁸** election (docs/decisions.md, "Faz 11b"; docs/proof-profiles.md): the
//! `aggregate` job of an election whose proof profile does not aggregate. There is no aggregate proof: the
//! count verifies every counted ballot's BabyBear⁸ proof on its own, natively, and computes the result from
//! the ballots themselves.
//!
//! 1. Every counted ballot (`stored`: its proof is on Arweave) is verified again with the BabyBear⁸ verifier
//!    against the signed voting root. The verifier worker already did; this is the count's own check, the
//!    one every independent verifier repeats. A ballot that does not verify stops the count.
//! 2. The tally, and the receipt commitment over the ballot list in N_e order
//!    ([`zkv_circuits::receipts::wide_receipt_commitment`]).
//! 3. The ballot list must be exactly the one published at closing (its SHA-256 as the Arweave item's).
//! 4. The result folder (`<AGGREGATOR_RESULTS_PATH>/<election hex>/`): `manifest.bin`, `voting-root.bin`,
//!    `ballot-list.bin`, every counted ballot's published `ballot-proof` item (`ballots/`, for the
//!    administration's own recount before it signs) and, if a ballot was counted, `nullifiers.bin`: the
//!    **SHA-256 of each N_e**,
//!    ascending, which is what goes to `NullifierRegistry` (a 60-byte N_e does not fit its `bytes32`).
//!    `chain_write` adds `result.bin` and sends the proofless result packet with that list
//!    ([`crate::chain_cmd::load_folder`]).
//! 5. The unsigned result in `results`; the ballots become `grouped` (in the result), as after aggregation.
//!
//! Log lines carry no N_e, vote or proof.

use std::time::Instant;

use sqlx::PgConnection;
use zkv_api::wide::{BallotEntry, BallotList, BallotProofItem};
use zkv_api::{API_VERSION, ProofBytes};
use zkv_circuits::publish::save_ballots;
use zkv_circuits::receipts::wide_receipt_commitment;
use zkv_circuits::stark_bb8::{self, Ballot, ElectionShape};
use zkv_core::codec::from_canonical_bytes;
use zkv_core::derive::wide::Nullifier;
use zkv_core::field::WideDigest;
use zkv_core::manifest::Manifest;
use zkv_core::statement::Signed;
use zkv_core::statement::wide::{EligibilityRoot, VotingRoot};
use zkv_core::{ElectionId, Vote};
use zkv_db::progress::{Notes, Step, event};

use crate::chain_cmd::NULLIFIERS;
use crate::worker::{
    Failure, Worker, hex_dir, insert_result, published_list, write_file, write_folder,
};

/// Names of the BabyBear⁸ result folder's files (the narrow folder's names where they mean the same).
pub use zkv_circuits::publish::{BALLOT_LIST, MANIFEST, VOTING_ROOT};

/// What the count needs of the election, already read by the `aggregate` job.
pub(crate) struct Election<'a> {
    pub id: &'a ElectionId,
    pub manifest: &'a Manifest,
    pub manifest_bytes: &'a [u8],
    pub eligibility_bytes: &'a [u8],
    pub voting_root_bytes: &'a [u8],
}

/// SHA-256 of each N_e, ascending: the BabyBear⁸ election's `nullifiers.bin` and its Ethereum record
/// ([`zkv_api::wide::nullifier_record`], which the verifiers use too).
pub fn nullifier_record(nullifiers: &[Nullifier]) -> Vec<[u8; 32]> {
    zkv_api::wide::nullifier_record(nullifiers)
}

/// Counts a BabyBear⁸ election (module docs).
pub(crate) async fn recount(
    worker: &Worker,
    conn: &mut PgConnection,
    e: Election<'_>,
) -> Result<(), Failure> {
    let key = e.id.to_bytes().to_vec();
    let bad_row = |_| Failure("bad_row");
    let eligibility: Signed<EligibilityRoot> =
        from_canonical_bytes(e.eligibility_bytes).map_err(bad_row)?;
    let voting_root: Signed<VotingRoot> =
        from_canonical_bytes(e.voting_root_bytes).map_err(bad_row)?;

    let rows: Vec<(Vec<u8>, i32, Option<Vec<u8>>)> = sqlx::query_as(
        "SELECT nullifier, vote, proof FROM ballots WHERE election_id = $1 AND state = 'stored'",
    )
    .bind(&key)
    .fetch_all(&mut *conn)
    .await?;
    let mut ballots: Vec<(Nullifier, Vote, Vec<u8>)> = Vec::with_capacity(rows.len());
    for (n, vote, proof) in rows {
        ballots.push((
            Nullifier(WideDigest::from_bytes(&n).map_err(|_| Failure("bad_row"))?),
            Vote(u32::try_from(vote).map_err(|_| Failure("bad_row"))?),
            proof.ok_or(Failure("bad_row"))?,
        ));
    }
    ballots.sort_by_key(|b| b.0);
    let turnout = ballots.len();

    // 1. Every ballot's proof, natively on all cores, on a blocking thread (the count's own check).
    let started = Instant::now();
    let choices = e.manifest.choice_count();
    let shape = ElectionShape {
        voting_root: voting_root.statement.root,
        election_id: *e.id,
        tree_depth: usize::from(e.manifest.tree_depth),
        choices,
    };
    let checked: Vec<Ballot> = ballots
        .iter()
        .map(|(nullifier, vote, proof)| Ballot {
            nullifier: *nullifier,
            vote: *vote,
            proof: proof.clone(),
        })
        .collect();
    // For the panel, in portions of a few ballots per core: each is one step of the bar.
    let all = u32::try_from(turnout).map_err(|_| Failure("bad_count"))?;
    let notes = Notes::new(&worker.pool, *e.id, Step::Count);
    notes.add(event::STARTED, Some((0, all)));
    let noter = notes.noter();
    let portion = 4 * std::thread::available_parallelism().map_or(1, usize::from);
    let all_valid = tokio::task::spawn_blocking(move || {
        crate::metrics::COUNT_VERIFY.time(&["babybear8"], || {
            let mut done = 0;
            checked.chunks(portion).all(|ballots| {
                let valid = stark_bb8::verify_ballots(ballots, &shape)
                    .iter()
                    .all(Result::is_ok);
                if valid {
                    done += ballots.len() as u32;
                    noter.add(event::VERIFIED, Some((done, all)));
                }
                valid
            })
        })
    })
    .await
    .map_err(|_| Failure("recount_panicked"))?;
    if !all_valid {
        return Err(Failure("invalid_ballot"));
    }

    // 2. The tally and the receipt commitment, from the ballots themselves.
    let mut tally = vec![0u32; choices as usize];
    for (_, vote, _) in &ballots {
        let slot = tally.get_mut(vote.0 as usize).ok_or(Failure("bad_row"))?;
        *slot += 1;
    }
    let pairs: Vec<(Nullifier, Vote)> = ballots.iter().map(|(n, v, _)| (*n, *v)).collect();
    let commitment = wide_receipt_commitment(&pairs);

    // 3. The list as published at closing, byte for byte.
    let entries = pairs
        .iter()
        .map(|&(nullifier, vote)| BallotEntry { nullifier, vote })
        .collect();
    let list = BallotList::new(*e.id, entries)
        .map_err(|_| Failure("ballot_list"))?
        .to_bytes();
    if published_list(conn, &key).await?.as_deref()
        != Some(zkv_pq_crypto::hash::sha256(&list).as_slice())
    {
        return Err(Failure("ballot_list"));
    }

    // 4. The result folder, with every ballot as published (`ballot-proof`), in the list's order.
    let nullifiers: Vec<Nullifier> = pairs.iter().map(|p| p.0).collect();
    let record: Vec<u8> = nullifier_record(&nullifiers).concat();
    let items: Vec<Vec<u8>> = ballots
        .iter()
        .map(|(nullifier, vote, proof)| {
            BallotProofItem {
                v: API_VERSION,
                election_id: *e.id,
                nullifier: *nullifier,
                vote: *vote,
                proof: ProofBytes(proof.clone()),
            }
            .to_bytes()
        })
        .collect();
    write_folder(&hex_dir(worker, e.id), |tmp| {
        std::fs::create_dir_all(tmp).map_err(|e| e.to_string())?;
        write_file(&tmp.join(MANIFEST), e.manifest_bytes)?;
        write_file(&tmp.join(VOTING_ROOT), e.voting_root_bytes)?;
        save_ballots(tmp, &list, &items)?;
        if turnout > 0 {
            write_file(&tmp.join(NULLIFIERS), &record)?;
        }
        Ok(())
    })
    .map_err(|e| {
        (worker.log)(&format!("result folder: {e}"));
        Failure("result_folder")
    })?;

    // 5. The unsigned result.
    insert_result(
        conn,
        &key,
        &tally,
        [
            &eligibility.statement.leaf_count,
            &voting_root.statement.leaf_count,
            &u32::try_from(turnout).map_err(|_| Failure("bad_count"))?,
        ],
        &commitment.to_bytes(),
    )
    .await?;
    sqlx::query("UPDATE ballots SET state = 'grouped' WHERE election_id = $1 AND state = 'stored'")
        .bind(&key)
        .execute(&mut *conn)
        .await?;
    notes.add(event::FINISHED, Some((all, all)));
    notes.finish().await;
    (worker.log)(&format!(
        "count {}: {turnout} ballots verified one by one in {:.1} s (BabyBear⁸, no aggregation)",
        e.id.to_hex(),
        started.elapsed().as_secs_f64()
    ));
    Ok(())
}
