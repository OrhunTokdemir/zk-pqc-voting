// SPDX-License-Identifier: MIT OR Apache-2.0

//! The final aggregate proof on Ethereum, checked from scratch (native builds).
//!
//! One proof of ~0.36 MB stands for every ballot: that each has a valid proof under the signed voting root,
//! that no N_e counts twice, and that the votes add up to the result. Its verifier key is not taken from
//! anyone. The group circuit's key is derived from the circuit itself; a merge circuit's key needs two valid
//! proofs of the level below it, which are published on Arweave (`layer-proof`). They are downloaded, each is
//! verified first, and only then shown to the library (`zkv_circuits::merge::verify_final`).

use std::collections::HashMap;
use std::sync::Arc;

use futures_util::{StreamExt as _, stream};
use zkv_api::publication::{Kind, LayerId, LayerProofItem, Part};
use zkv_circuits::aggregate::{
    AggProof, AggregateStatement, AggregateVerifier, MAX_GROUP_DEPTH, deserialize_agg,
};
use zkv_circuits::ballot::ElectionShape;
use zkv_circuits::merge::{Place, layers, level_places, samples, verify_final, verify_tree};

use crate::arweave::Archive;
use crate::election::{DOWNLOADS, Found, Packet, Shape, depends};
use crate::{CheckId, Event, Fault, Observer, Problem, Transport, Verification};

type Layer = (Arc<AggProof>, AggregateStatement);

fn invalid(what: impl core::fmt::Display) -> Fault {
    Fault::new(Problem::InvalidProof, what.to_string())
}

impl<T: Transport> Verification<'_, T> {
    /// Checks the final proof; with `all_layers` also every proof below it. Most of the work is deriving the
    /// group circuit's key: ~2.4 GB of memory and half a minute for groups of 32 (measured, without AVX2).
    ///
    /// A BabyBear⁸ election has no aggregate proof: then nothing is checked and no check is added (its ballots
    /// are proven by the recount alone, which its verdict requires).
    pub async fn final_proof(&mut self, all_layers: bool, on: Observer<'_>) {
        if self.report.recount_required() {
            return;
        }
        on(Event::Started(CheckId::FinalProof));
        let outcome = self.check_final(all_layers, on).await;
        self.finish(CheckId::FinalProof, outcome, on);
    }

    async fn check_final(&self, all_layers: bool, on: Observer<'_>) -> Result<String, Fault> {
        let found = self.found.as_ref().ok_or_else(|| depends("the manifest"))?;
        let Some(Packet::Aggregated(packet)) = found.packet.as_ref() else {
            return Err(depends("the signed result"));
        };
        let Some(Shape::Narrow(shape)) = found.shape.as_ref() else {
            return Err(depends("the voting tree"));
        };
        let result = &packet.result.statement;
        if result.valid_ballots == 0 {
            // Nothing to prove. That the packet and the list are then empty was checked with the result.
            return Ok("no valid ballot was counted: there is no proof".into());
        }

        // The statement first: it must say exactly what the administration signed.
        let statement = AggregateStatement::from_u32s(&packet.statement)
            .ok_or_else(|| Fault::new(Problem::Malformed, "the proof's statement is malformed"))?;
        statement
            .check_election(shape)
            .map_err(|e| Fault::new(Problem::Mismatch, e))?;
        if statement.count != result.valid_ballots
            || statement.tally() != result.tally
            || statement.receipt_commitment() != result.receipt_commitment
        {
            return Err(Fault::new(
                Problem::Mismatch,
                "the proof states another result than the signed one",
            ));
        }
        let proof = deserialize_agg(&packet.proof)
            .ok_or_else(|| Fault::new(Problem::Malformed, "the proof is malformed"))?;

        // `open` checked that the number of groups follows from the ballots and the group size.
        let groups = packet.groups as usize;
        let depth = usize::from(packet.group_depth);
        if !(1..=MAX_GROUP_DEPTH).contains(&depth) {
            return Err(Fault::new(Problem::Malformed, "unsupported group size"));
        }
        let places = if all_layers {
            layers(groups)
        } else {
            samples(groups)
        };
        let below = self.layers(found, shape, &places, on).await?;
        let key = AggregateVerifier::derive_group(shape.tree_depth, shape.choices, depth)
            .map_err(invalid)?;
        if all_layers {
            let root = (Arc::new(proof), statement.clone());
            let tree: Vec<Vec<Layer>> = level_places(groups)
                .into_iter()
                .map(|level| {
                    level
                        .iter()
                        // The only place that is not below the final proof is its own.
                        .map(|p| below.get(p).unwrap_or(&root).clone())
                        .collect()
                })
                .collect();
            if verify_tree(&key, &tree).map_err(invalid)? != statement {
                return Err(invalid("the layers prove another statement"));
            }
        } else {
            verify_final(&key, groups, &below, &proof, &statement).map_err(invalid)?;
        }
        Ok(format!(
            "{} ballots in {groups} groups, {} proofs below the final one read",
            statement.count,
            places.len()
        ))
    }

    /// Downloads the proofs at `places`. Each must say that it is of this election and of that place;
    /// whether it verifies is for the caller to check.
    async fn layers(
        &self,
        found: &Found,
        shape: &ElectionShape,
        places: &[Place],
        on: Observer<'_>,
    ) -> Result<HashMap<Place, Layer>, Fault> {
        let archive = Archive::new(self.transport, &self.election);
        let total = places.len();
        let mut out = HashMap::with_capacity(total);
        let mut downloads = stream::iter(places)
            .map(|&place| {
                let archive = &archive;
                async move {
                    // Levels and groups are small numbers (1,024 ballots, 11 levels).
                    let layer = LayerId {
                        level: place.0 as u8,
                        index: place.1 as u32,
                    };
                    let name = format!("layer proof {layer}");
                    let entry = found
                        .catalog
                        .get(Kind::LayerProof, Part::Layer(layer))
                        .map_err(|f| Fault::new(f.problem, format!("{name}: {f}")))?;
                    let malformed =
                        || Fault::new(Problem::Malformed, format!("{name} is not readable"));
                    let item = LayerProofItem::from_bytes(&archive.fetch(entry).await?)
                        .map_err(|_| malformed())?;
                    let statement =
                        AggregateStatement::from_u32s(&item.statement).ok_or_else(malformed)?;
                    let proof = deserialize_agg(&item.proof.0).ok_or_else(malformed)?;
                    if item.election_id != self.election
                        || item.layer != layer
                        || statement.election_id() != self.election
                        || statement.voting_root() != shape.voting_root
                    {
                        return Err(Fault::new(
                            Problem::Mismatch,
                            format!("{name} is of another election or place"),
                        ));
                    }
                    Ok((place, (Arc::new(proof), statement)))
                }
            })
            .buffered(DOWNLOADS);
        while let Some(layer) = downloads.next().await {
            let (place, layer) = layer?;
            out.insert(place, layer);
            on(Event::Progress {
                id: CheckId::FinalProof,
                done: out.len(),
                total,
            });
        }
        Ok(out)
    }
}
