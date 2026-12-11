// SPDX-License-Identifier: MIT OR Apache-2.0

//! Merge layer: folds consecutive group proofs ([`crate::aggregate`]) into one proof (adapted
//! from `plonky3-test-with-wasm@90ee868`, `merge.rs`).
//!
//! A merge circuit verifies two child proofs (groups or earlier merges) and is built with
//! Plonky3-recursion's state-transition composition: it constrains the left child's final state to
//! equal the right child's initial state element by element, range-checks and adds the two counts,
//! and publishes `[left initial, right final, count]`. Because a group's final key is the next
//! group's first nullifier key, this continuity proves that nullifiers increase strictly across all
//! merged groups (no double vote), that every group used the same voting root and election id, and
//! that the running tally and receipt commitment were carried through. The output has the group
//! statement layout ([`Layout`]), so merges nest: `g` groups fold into one proof in `⌈log₂ g⌉`
//! levels.
//!
//! Pairing is deterministic: at each level nodes `(0,1), (2,3), …` merge and an odd last node is
//! carried up unchanged. The shape of a merge circuit depends only on its two children's shapes,
//! so a verifier rebuilds every merge key from the group key plus one representative proof per
//! shape ([`verify_tree`]), without trusting the aggregator.
//!
//! [`Layout`]: crate::aggregate::Layout

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use p3_circuit::StateTransitionLayout;
use p3_circuit_prover::CircuitVerifier;
use p3_recursion::{
    BatchOnly, FriRecursionBackend, ProveNextLayerParams, TrustedPreparedAggregation,
    TrustedPreparedInput, TrustedPreparedSource,
};

use crate::aggregate::{
    AggConfig, AggProof, AggregateError, AggregateStatement, AggregateVerifier, Layout,
    POSEIDON2_CIRCUIT,
};
use crate::stark::EXTENSION_DEGREE;

const D: usize = EXTENSION_DEGREE;
type Backend = p3_recursion::FriRecursionBackendForExt<D, 16, 8, p3_recursion::Poseidon2Config>;
type Owner = TrustedPreparedAggregation<
    'static,
    'static,
    AggConfig,
    AggConfig,
    BatchOnly,
    BatchOnly,
    Backend,
    D,
>;

fn backend() -> Backend {
    FriRecursionBackend::<16, 8, _>::new(POSEIDON2_CIRCUIT).for_extension_degree::<D>()
}

fn layout(choices: u32) -> Result<StateTransitionLayout, AggregateError> {
    StateTransitionLayout::base(Layout::new(choices).state(), Layout::COUNT_BITS).map_err(merge_err)
}

fn merge_err(e: impl core::fmt::Debug) -> AggregateError {
    AggregateError::Prove(format!("merge: {e:?}"))
}

/// One proof in the merge tree. `shape` indexes the verifier key it checks against: `0` is the
/// group key, higher ids are merge circuits in order of first use.
#[derive(Clone)]
pub struct Node {
    pub proof: Arc<AggProof>,
    pub statement: AggregateStatement,
    pub shape: usize,
    /// How long this node's merge took; `None` for groups and for a node carried up unmerged.
    pub timing: Option<MergeTiming>,
}

/// Time spent on one merge (ms). `build_ms` is building and committing the merge circuit, which
/// happens only for the first merge of each pair of child shapes (0 when the circuit was cached).
#[derive(Clone, Copy, Debug, Default)]
pub struct MergeTiming {
    pub build_ms: f64,
    pub prove_ms: f64,
    pub verify_ms: f64,
}

fn ms_since(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// The pairs merged at one level, as `(left index, right index)` into the level below, and
/// whether the last node is carried up unchanged.
pub fn pairs(len: usize) -> (Vec<(usize, usize)>, bool) {
    (
        (0..len / 2).map(|i| (2 * i, 2 * i + 1)).collect(),
        len % 2 == 1,
    )
}

/// Number of merge levels above `groups` groups.
pub fn levels_for(groups: usize) -> usize {
    let mut width = groups;
    let mut levels = 0;
    while width > 1 {
        let (p, carry) = pairs(width);
        width = p.len() + usize::from(carry);
        levels += 1;
    }
    levels
}

/// Merge circuits by child shapes; each knows its output shape.
struct Owners {
    choices: u32,
    keys: Vec<CircuitVerifier<AggConfig>>,
    by_children: HashMap<(usize, usize), (Owner, usize)>,
}

impl Owners {
    fn new(group: &AggregateVerifier) -> Self {
        Self {
            choices: group.choices(),
            keys: vec![group.circuit_verifier().clone()],
            by_children: HashMap::new(),
        }
    }

    /// The merge circuit for these two children's shapes, built (and committed) on first use with
    /// the two nodes as representative proofs.
    fn get(&mut self, l: &Node, r: &Node) -> Result<&(Owner, usize), AggregateError> {
        let key = (l.shape, r.shape);
        if !self.by_children.contains_key(&key) {
            let left = self.keys[l.shape].clone();
            let right = self.keys[r.shape].clone();
            let (ls, rs) = (l.statement.to_fields(), r.statement.to_fields());
            let owner = Owner::new_state_transition(
                TrustedPreparedSource::BatchStark {
                    verifier: left,
                    proof: &l.proof,
                    statement: &ls,
                },
                TrustedPreparedSource::BatchStark {
                    verifier: right,
                    proof: &r.proof,
                    statement: &rs,
                },
                AggConfig::new(),
                backend(),
                ProveNextLayerParams::default(),
                layout(self.choices)?,
            )
            .map_err(merge_err)?;
            let shape = self.keys.len();
            self.keys.push(owner.verifier());
            self.by_children.insert(key, (owner, shape));
        }
        Ok(&self.by_children[&key])
    }

    /// Drop merge circuits no longer needed (keeps the keys).
    fn release(&mut self) {
        self.by_children.clear();
    }
}

/// Every level of a merge tree: `levels[0]` are the groups, the last level holds one node.
pub struct MergeTree {
    pub levels: Vec<Vec<Node>>,
    /// Verifier key per shape (`0` = group key).
    pub keys: Vec<AggregateVerifier>,
}

impl MergeTree {
    pub fn root(&self) -> &Node {
        &self.levels.last().expect("non-empty tree")[0]
    }

    /// Key that verifies the root proof.
    pub fn root_key(&self) -> &AggregateVerifier {
        &self.keys[self.root().shape]
    }
}

/// Progress of [`merge_all`]: `(level, index, of)` before each merge.
pub type Progress<'a> = &'a mut dyn FnMut(usize, usize, usize);

/// Fold `groups` (consecutive group proofs, all verifying under `group_key`) into one proof.
/// Each merged proof is checked against its own key before it is used again.
pub fn merge_all(
    group_key: &AggregateVerifier,
    groups: Vec<(AggProof, AggregateStatement)>,
    progress: Progress<'_>,
) -> Result<MergeTree, AggregateError> {
    if groups.is_empty() {
        return Err(AggregateError::WrongCount(0));
    }
    let mut owners = Owners::new(group_key);
    let mut levels = vec![
        groups
            .into_iter()
            .map(|(proof, statement)| Node {
                proof: Arc::new(proof),
                statement,
                shape: 0,
                timing: None,
            })
            .collect::<Vec<_>>(),
    ];
    while levels.last().expect("non-empty").len() > 1 {
        let below = levels.last().expect("non-empty");
        let (ps, carry) = pairs(below.len());
        let mut next = Vec::with_capacity(ps.len() + usize::from(carry));
        for (k, &(i, j)) in ps.iter().enumerate() {
            progress(levels.len(), k, ps.len());
            let (l, r) = (&below[i], &below[j]);
            let statement = AggregateStatement::chain(&[l.statement.clone(), r.statement.clone()])?;
            let (ls, rs) = (l.statement.to_fields(), r.statement.to_fields());
            let t_build = Instant::now();
            let (owner, shape) = owners.get(l, r)?;
            let build_ms = ms_since(t_build);
            let t_prove = Instant::now();
            let out = owner
                .prove(
                    TrustedPreparedInput::BatchStark {
                        proof: &l.proof,
                        statement: &ls,
                    },
                    TrustedPreparedInput::BatchStark {
                        proof: &r.proof,
                        statement: &rs,
                    },
                )
                .map_err(merge_err)?;
            let prove_ms = ms_since(t_prove);
            let t_verify = Instant::now();
            owner
                .verifier()
                .verify(&out.0, &statement.to_fields())
                .map_err(|e| AggregateError::Verify(format!("merged proof: {e:?}")))?;
            next.push(Node {
                proof: Arc::new(out.0),
                statement,
                shape: *shape,
                timing: Some(MergeTiming {
                    build_ms,
                    prove_ms,
                    verify_ms: ms_since(t_verify),
                }),
            });
        }
        if carry {
            // Carried up unmerged: no merge happened at this level.
            next.push(Node {
                timing: None,
                ..below.last().expect("odd level").clone()
            });
        }
        owners.release();
        levels.push(next);
    }
    let choices = owners.choices;
    Ok(MergeTree {
        levels,
        keys: owners
            .keys
            .into_iter()
            .map(|k| AggregateVerifier::from_circuit_verifier(k, choices))
            .collect(),
    })
}

/// Verifier side: rebuild every merge key from the group key and the published tree (one
/// representative proof per pair of shapes), then check every node of every level against its key
/// and the pairing. Returns the root statement, which the caller compares with the signed election
/// ([`AggregateStatement::check_election`]).
///
/// The shapes are recomputed from the number of groups, never read from the aggregator.
pub fn verify_tree(
    group_key: &AggregateVerifier,
    levels: &[Vec<(Arc<AggProof>, AggregateStatement)>],
) -> Result<AggregateStatement, AggregateError> {
    let first = levels.first().ok_or(AggregateError::WrongCount(0))?;
    let mut owners = Owners::new(group_key);
    let mut below: Vec<Node> = first
        .iter()
        .map(|(proof, statement)| Node {
            proof: proof.clone(),
            statement: statement.clone(),
            shape: 0,
            timing: None,
        })
        .collect();
    for (i, n) in below.iter().enumerate() {
        group_key
            .verify(&n.proof, &n.statement)
            .map_err(|e| AggregateError::Verify(format!("group {i}: {e}")))?;
    }
    for (lvl, published) in levels.iter().enumerate().skip(1) {
        let (ps, carry) = pairs(below.len());
        if published.len() != ps.len() + usize::from(carry) {
            return Err(AggregateError::WrongCount(published.len()));
        }
        let mut next = Vec::with_capacity(published.len());
        for (k, &(i, j)) in ps.iter().enumerate() {
            let (proof, statement) = &published[k];
            let expect = AggregateStatement::chain(&[
                below[i].statement.clone(),
                below[j].statement.clone(),
            ])?;
            if *statement != expect {
                return Err(AggregateError::Chain(format!(
                    "level {lvl} node {k} does not compose its children"
                )));
            }
            let shape = owners.get(&below[i], &below[j])?.1;
            owners.keys[shape]
                .verify(proof, &statement.to_fields())
                .map_err(|e| AggregateError::Verify(format!("level {lvl} node {k}: {e:?}")))?;
            next.push(Node {
                proof: proof.clone(),
                statement: statement.clone(),
                shape,
                timing: None,
            });
        }
        if carry {
            let carried = below.last().expect("odd level").clone();
            if published.last().expect("non-empty").1 != carried.statement {
                return Err(AggregateError::Chain(format!(
                    "level {lvl}: carried node differs"
                )));
            }
            next.push(carried);
        }
        owners.release();
        below = next;
    }
    if below.len() != 1 {
        return Err(AggregateError::WrongCount(below.len()));
    }
    Ok(below.swap_remove(0).statement)
}
