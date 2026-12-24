// SPDX-License-Identifier: MIT OR Apache-2.0

//! Whole-election aggregation (adapted from `plonky3-test-with-wasm@90ee868`, `election.rs`): sort
//! all accepted ballots, split them into groups, prove the groups (several at once if memory
//! allows), then merge them into one proof.
//!
//! 1. [`Plan`]: the group size `2^group_depth` is the largest the memory budget allows (at most
//!    `2^MAX_GROUP_DEPTH`); groups fill in order and only the last one may be partial.
//! 2. Ballots are checked natively and sorted by nullifier key
//!    ([`crate::aggregate::verified_sorted_children`]).
//! 3. Every group's statement is computed natively first (it needs only the public
//!    `(N_e, vote)` pairs), so groups are independent: the aggregator service runs one
//!    `prove_group` job per group.
//! 4. Group proofs chain (`finalᵢ = initialᵢ₊₁`); [`crate::merge`] folds them into one proof.
//!
//! The result can always be verified without the merge: every group proof against the group key
//! plus the chain condition on their statements ([`verify_groups`]).

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use zkv_core::derive::Nullifier;
use zkv_core::election::Vote;
use zkv_core::field::{Digest, F};
use zkv_core::merkle::MerklePath;

use crate::aggregate::{
    AggProof, AggregateError, AggregateStatement, AggregateVerifier, Child, GroupProver, KEY_END,
    MAX_GROUP_DEPTH, MAX_TURNOUT_DEPTH, deserialize_agg, entries_of, group_depth_for,
    nullifier_key, serialize_agg, unchecked_sorted_children, verified_sorted_children,
};
use crate::ballot::{Ballot, ElectionShape};
use crate::merge::{MergeTree, merge_all};
use crate::receipts::{Receipts, receipt_commitment};

/// Peak RAM (GB) of proving one group of `2^d` slots, index `d`, measured on the source circuit
/// (depth 5 at tree depth 10: 8.95 GB). Re-measured for these circuits in phase 12.
pub const GROUP_RAM_GB: [f64; MAX_GROUP_DEPTH + 1] = [0.0, 0.6, 1.2, 2.3, 4.7, 9.4];
/// Peak RAM (GB) of merging (build, prove and verify), source measurement.
pub const MERGE_RAM_GB: f64 = 2.4;
/// Headroom kept free under the budget for the OS and the rest of the process (GB).
const RAM_HEADROOM_GB: f64 = 0.5;

/// Options that fit a memory budget: the largest group size that fits, as many groups at once as
/// fit (at most `cores` and the number of groups), and merging if one merge fits.
pub fn options_for_budget(budget_gb: f64, turnout: usize, cores: usize) -> (usize, usize, bool) {
    let room = budget_gb - RAM_HEADROOM_GB;
    let group_depth = (1..=MAX_GROUP_DEPTH)
        .rev()
        .find(|&d| GROUP_RAM_GB[d] <= room)
        .unwrap_or(1);
    let parallel = Plan::new(turnout.max(1), group_depth)
        .map_or(1, |p| parallel_for_budget(budget_gb, &p, cores));
    (group_depth, parallel, MERGE_RAM_GB <= room)
}

/// Groups of this plan that fit the budget at once (at least 1, at most `cores` and the number of
/// groups), from the RAM of the plan's actual group size.
pub fn parallel_for_budget(budget_gb: f64, plan: &Plan, cores: usize) -> usize {
    let room = budget_gb - RAM_HEADROOM_GB;
    ((room / GROUP_RAM_GB[plan.group_depth]).floor() as usize)
        .clamp(1, cores.max(1))
        .min(plan.groups.max(1))
}

/// How ballots are split into groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub turnout: usize,
    pub group_depth: usize,
    pub groups: usize,
}

impl Plan {
    /// Split `turnout` ballots into groups of at most `2^max_group_depth` slots.
    pub fn new(turnout: usize, max_group_depth: usize) -> Result<Self, AggregateError> {
        if turnout == 0 || turnout > 1 << MAX_TURNOUT_DEPTH {
            return Err(AggregateError::WrongCount(turnout));
        }
        let group_depth = group_depth_for(turnout).min(max_group_depth.clamp(1, MAX_GROUP_DEPTH));
        Ok(Self {
            turnout,
            group_depth,
            groups: turnout.div_ceil(1 << group_depth),
        })
    }

    pub fn slots(&self) -> usize {
        1 << self.group_depth
    }

    /// Ballot index range (in sorted order) of group `i`.
    pub fn range(&self, i: usize) -> core::ops::Range<usize> {
        let start = i * self.slots();
        start..(start + self.slots()).min(self.turnout)
    }
}

/// Native statement of every group, in order: running tally and receipt commitment, and each
/// group's final key = the next group's first key.
pub fn plan_statements(
    plan: &Plan,
    entries: &[(Nullifier, Vote)],
    shape: &ElectionShape,
) -> Result<Vec<AggregateStatement>, AggregateError> {
    if entries.len() != plan.turnout {
        return Err(AggregateError::WrongCount(entries.len()));
    }
    let mut tally = vec![0u32; shape.choices as usize];
    let mut acc = Digest::ZERO;
    (0..plan.groups)
        .map(|g| {
            let next_key = if g + 1 < plan.groups {
                nullifier_key(&entries[plan.range(g + 1).start].0)
            } else {
                KEY_END
            };
            let st = AggregateStatement::for_group(
                shape,
                &entries[plan.range(g)],
                plan.slots(),
                tally.clone(),
                acc,
                next_key,
            )?;
            tally.clone_from(&st.fin.tally);
            acc = st.fin.acc;
            Ok(st)
        })
        .collect()
}

/// One proven group.
pub struct GroupResult {
    pub proof: AggProof,
    pub statement: AggregateStatement,
    pub receipts: Receipts,
    pub prove_ms: f64,
}

/// Everything the aggregator publishes or hands out.
pub struct ElectionAggregate {
    pub shape: ElectionShape,
    pub plan: Plan,
    pub groups: Vec<GroupResult>,
    /// The chained statement of all groups (equal to the merged proof's statement).
    pub statement: AggregateStatement,
    /// The aggregator's group key (verifiers derive their own).
    pub group_key: AggregateVerifier,
    pub merged: Option<MergeTree>,
    pub build_ms: f64,
    pub merge_ms: f64,
}

impl ElectionAggregate {
    /// Receipt roots of the groups, in order; they fold to the statement's receipt commitment.
    pub fn group_roots(&self) -> Vec<Digest> {
        self.groups.iter().map(|g| g.receipts.root()).collect()
    }

    /// `(group, path in the group's receipt tree)` for a ballot.
    pub fn receipt(&self, nullifier: &Nullifier) -> Option<(usize, MerklePath)> {
        self.groups.iter().enumerate().find_map(|(g, r)| {
            r.receipts
                .index_of(nullifier)
                .and_then(|i| r.receipts.path(i))
                .map(|p| (g, p))
        })
    }
}

/// The parts of an aggregation, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Checking every ballot proof natively and sorting the ballots (only sorting with
    /// [`Options::skip_prechecks`]).
    Checking,
    /// Building the circuit that proves one group.
    Preparing,
    /// Proving the groups.
    Proving,
    /// Merging the group proofs into one.
    Merging,
}

/// Progress reported while aggregating.
#[derive(Clone, Copy, Debug)]
pub enum Event {
    /// A part begins.
    Stage(Stage),
    /// One more group is proven. Groups may finish in another order than their `index`.
    GroupDone { index: usize, of: usize, ms: f64 },
    /// A merge begins: number `index` of the `of` merges on its level.
    Merge {
        level: usize,
        index: usize,
        of: usize,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub max_group_depth: usize,
    /// Groups proven at the same time (each needs its own proving memory).
    pub parallel: usize,
    pub merge: bool,
    /// Skip the native ballot checks (attack experiments): the circuits alone must reject.
    pub skip_prechecks: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            max_group_depth: MAX_GROUP_DEPTH,
            parallel: 1,
            merge: false,
            skip_prechecks: false,
        }
    }
}

/// Aggregate a whole election (see the module docs).
pub fn aggregate_election(
    ballots: &[Ballot],
    shape: &ElectionShape,
    opts: &Options,
    on: &(dyn Fn(Event) + Sync),
) -> Result<ElectionAggregate, AggregateError> {
    if ballots.len() > 1usize << shape.tree_depth.min(31) {
        return Err(AggregateError::WrongCount(ballots.len()));
    }
    let plan = Plan::new(ballots.len(), opts.max_group_depth)?;
    on(Event::Stage(Stage::Checking));
    let children: Vec<Child> = if opts.skip_prechecks {
        unchecked_sorted_children(ballots, shape)?
    } else {
        verified_sorted_children(ballots, shape)?
    };
    let entries = entries_of(&children)?;
    let statements = plan_statements(&plan, &entries, shape)?;

    on(Event::Stage(Stage::Preparing));
    let t = Instant::now();
    let prover = GroupProver::new(&children[0].0, shape, plan.group_depth)?;
    let key = prover.verifier();
    let build_ms = ms(t);

    on(Event::Stage(Stage::Proving));
    let results: Vec<Mutex<Option<(AggProof, f64)>>> =
        (0..plan.groups).map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    let failure: Mutex<Option<AggregateError>> = Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..opts.parallel.clamp(1, plan.groups) {
            s.spawn(|| {
                loop {
                    if failure.lock().expect("lock").is_some() {
                        return;
                    }
                    let g = next.fetch_add(1, Ordering::SeqCst);
                    if g >= plan.groups {
                        return;
                    }
                    let t = Instant::now();
                    let st = &statements[g];
                    let r = prover
                        .prove(
                            &children[plan.range(g)],
                            st.initial.tally.clone(),
                            st.initial.acc,
                            st.fin.key,
                        )
                        .and_then(|(proof, got)| {
                            if got != *st {
                                return Err(AggregateError::Chain(format!(
                                    "group {g}: statement differs from the plan"
                                )));
                            }
                            Ok(proof)
                        });
                    match r {
                        Ok(proof) => {
                            let took = ms(t);
                            on(Event::GroupDone {
                                index: g,
                                of: plan.groups,
                                ms: took,
                            });
                            *results[g].lock().expect("lock") = Some((proof, took));
                        }
                        Err(e) => {
                            failure.lock().expect("lock").get_or_insert(e);
                            return;
                        }
                    }
                }
            });
        }
    });
    if let Some(e) = failure.into_inner().expect("lock") {
        return Err(e);
    }
    drop(prover);

    let groups = results
        .into_iter()
        .enumerate()
        .map(|(g, slot)| {
            let (proof, prove_ms) = slot
                .into_inner()
                .expect("lock")
                .expect("every group proven");
            Ok(GroupResult {
                proof,
                statement: statements[g].clone(),
                receipts: Receipts::padded(&entries[plan.range(g)], plan.slots())
                    .map_err(|_| AggregateError::WrongCount(plan.slots()))?,
                prove_ms,
            })
        })
        .collect::<Result<Vec<_>, AggregateError>>()?;
    let statement = AggregateStatement::chain(&statements)?;
    debug_assert_eq!(
        statement.receipt_commitment(),
        receipt_commitment(&groups.iter().map(|g| g.receipts.root()).collect::<Vec<_>>())
    );

    let mut agg = ElectionAggregate {
        shape: *shape,
        plan,
        groups,
        statement,
        group_key: key,
        merged: None,
        build_ms,
        merge_ms: 0.0,
    };
    if opts.merge {
        merge_groups(&mut agg, on)?;
    }
    Ok(agg)
}

/// Fold the group proofs of `agg` into one merged proof (no-op for a single group).
pub fn merge_groups(
    agg: &mut ElectionAggregate,
    on: &(dyn Fn(Event) + Sync),
) -> Result<(), AggregateError> {
    if agg.groups.len() < 2 {
        return Ok(());
    }
    on(Event::Stage(Stage::Merging));
    let t = Instant::now();
    // Merging consumes proofs; the groups keep their own copies.
    let copies = agg
        .groups
        .iter()
        .map(|g| {
            let p = deserialize_agg(&serialize_agg(&g.proof)).expect("proof round trip");
            (p, g.statement.clone())
        })
        .collect();
    let tree = merge_all(&agg.group_key, copies, &mut |level, index, of| {
        on(Event::Merge { level, index, of })
    })?;
    if tree.root().statement != agg.statement {
        return Err(AggregateError::Chain(
            "merged statement differs from the chained groups".into(),
        ));
    }
    agg.merged = Some(tree);
    agg.merge_ms = ms(t);
    Ok(())
}

/// Verifier side, without the merge: every group proof against `key` and the chain of their
/// statements. Returns the election statement (compare it with the signed election using
/// [`AggregateStatement::check_election`]).
pub fn verify_groups(
    key: &AggregateVerifier,
    groups: &[(AggProof, AggregateStatement)],
) -> Result<AggregateStatement, AggregateError> {
    for (i, (proof, st)) in groups.iter().enumerate() {
        key.verify(proof, st)
            .map_err(|e| AggregateError::Verify(format!("group {i}: {e}")))?;
    }
    AggregateStatement::chain(&groups.iter().map(|(_, s)| s.clone()).collect::<Vec<_>>())
}

/// The first nullifier key of each group but the first: the borders a double vote could hide at.
pub fn group_borders(plan: &Plan, entries: &[(Nullifier, Vote)]) -> Vec<[F; 2]> {
    (1..plan.groups)
        .map(|g| nullifier_key(&entries[plan.range(g).start].0))
        .collect()
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_at_once_follow_the_actual_group_size() {
        // 32 ballots forced into groups of 16 (2 groups, 4.7 GB each): both fit 18.5 GB at once.
        let two = Plan::new(32, 4).unwrap();
        assert_eq!((two.groups, two.group_depth), (2, 4));
        assert_eq!(parallel_for_budget(18.5, &two, 8), 2);
        assert_eq!(parallel_for_budget(9.0, &two, 8), 1);
        assert_eq!(parallel_for_budget(64.0, &two, 1), 1);
        // 128 ballots in groups of 32 (9.4 GB): 2 at once under 24 GB.
        assert_eq!(options_for_budget(24.0, 128, 8), (5, 2, true));
    }

    #[test]
    fn plan_ranges_cover_every_ballot_once() {
        let p = Plan::new(1024, MAX_GROUP_DEPTH).unwrap();
        assert_eq!((p.groups, p.slots()), (32, 32));
        let p = Plan::new(5, 1).unwrap();
        assert_eq!(p.groups, 3);
        assert_eq!(
            (0..p.groups).map(|g| p.range(g)).collect::<Vec<_>>(),
            vec![0..2, 2..4, 4..5]
        );
        assert!(Plan::new(0, 3).is_err());
        assert!(Plan::new(1025, 3).is_err());
    }
}
