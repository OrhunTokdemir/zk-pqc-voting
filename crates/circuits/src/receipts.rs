// SPDX-License-Identifier: MIT OR Apache-2.0

//! Receipt trees: let each voter check their own ballot against the aggregate proof (adapted from
//! `plonky3-test-with-wasm@90ee868`, `receipts.rs`).
//!
//! A group proof publishes the root of a tree over its slots: leaf `i` is
//! `H(N_e ‖ vote ‖ 0⁵ ‖ RECEIPT)` (`zkv_core::receipt_leaf`) of the `i`-th ballot of the group in
//! nullifier order, empty slots give the zero digest. The aggregate proof publishes the
//! **receipt commitment**, the group roots folded in order: `acc₀ = 0`, `accᵢ₊₁ = H(accᵢ ‖ rootᵢ)`.
//! The aggregator hands each voter their group and path; the voter recomputes the leaf from their
//! own N_e and vote and learns nothing about other ballots beyond sibling hashes.

use zkv_core::derive::{Nullifier, receipt_leaf};
use zkv_core::election::Vote;
use zkv_core::field::Digest;
use zkv_core::merkle::{MerklePath, MerkleTree, verify_path};
use zkv_core::poseidon2::compress;

use crate::CircuitError;

/// The receipt tree of one group.
#[derive(Clone, Debug)]
pub struct Receipts {
    entries: Vec<(Nullifier, Vote)>,
    tree: MerkleTree,
}

impl Receipts {
    /// Tree over `slots` leaves (a power of two, at least 2): the `entries` in order, then zero
    /// leaves for the empty slots.
    pub fn padded(entries: &[(Nullifier, Vote)], slots: usize) -> Result<Self, CircuitError> {
        if entries.len() > slots {
            return Err(CircuitError::Count(entries.len()));
        }
        let mut leaves: Vec<Digest> = entries.iter().map(|(n, v)| receipt_leaf(n, *v)).collect();
        leaves.resize(slots, Digest::ZERO);
        let tree = MerkleTree::new(leaves).map_err(|_| CircuitError::Count(slots))?;
        Ok(Self {
            entries: entries.to_vec(),
            tree,
        })
    }

    pub fn entries(&self) -> &[(Nullifier, Vote)] {
        &self.entries
    }

    pub fn depth(&self) -> usize {
        self.tree.depth()
    }

    pub fn root(&self) -> Digest {
        self.tree.root()
    }

    pub fn index_of(&self, nullifier: &Nullifier) -> Option<usize> {
        self.entries.iter().position(|(n, _)| n == nullifier)
    }

    pub fn path(&self, index: usize) -> Option<MerklePath> {
        (index < self.entries.len())
            .then(|| self.tree.path(index).ok())
            .flatten()
    }
}

/// Is `(nullifier, vote)` a leaf under `group_root`?
pub fn verify_receipt(
    nullifier: &Nullifier,
    vote: Vote,
    path: &MerklePath,
    group_root: &Digest,
) -> bool {
    verify_path(group_root, &receipt_leaf(nullifier, vote), path)
}

/// The receipt commitment of the group roots, in group order.
pub fn receipt_commitment(group_roots: &[Digest]) -> Digest {
    group_roots
        .iter()
        .fold(Digest::ZERO, |acc, root| compress(&acc, root))
}

/// The **BabyBear⁸ profile's** receipt commitment (docs/decisions.md, "Faz 11b"): there are no groups, so the
/// receipt leaves themselves are folded, in the ballot list's order (ascending N_e):
/// `acc₀ = 0`, `accᵢ₊₁ = H₃₂(accᵢ ‖ leafᵢ)`, with `leafᵢ = H₃₂(N_e ‖ 0⁷ ‖ vote ‖ 0⁸ ‖ RECEIPT)`. Computed by
/// the count and by every verifier from the published list; no ballot gives the zero digest.
pub fn wide_receipt_commitment(
    entries: &[(zkv_core::derive::wide::Nullifier, Vote)],
) -> zkv_core::field::WideDigest {
    entries
        .iter()
        .fold(zkv_core::field::WideDigest::ZERO, |acc, (n, v)| {
            zkv_core::poseidon2_wide::compress(&acc, &zkv_core::derive::wide::receipt_leaf(n, *v))
        })
}

/// Voter side: is `(nullifier, vote)` in group `group` (via `path`), and do the published
/// `group_roots` fold to the proven `commitment`?
pub fn verify_receipt_in(
    nullifier: &Nullifier,
    vote: Vote,
    path: &MerklePath,
    group: usize,
    group_roots: &[Digest],
    commitment: &Digest,
) -> bool {
    group < group_roots.len()
        && verify_receipt(nullifier, vote, path, &group_roots[group])
        && receipt_commitment(group_roots) == *commitment
}

#[cfg(test)]
mod tests {
    #[test]
    fn wide_commitment_folds_every_receipt_in_order() {
        use zkv_core::derive::Secret;
        use zkv_core::election::ElectionId;
        let e = ElectionId::from_bytes(&[3; 28]).unwrap();
        let n = |b: u8| Secret::from_bytes([b; 32]).nullifier_wide(&e);
        let (a, b) = ((n(1), Vote(0)), (n(2), Vote(1)));
        assert_eq!(
            super::wide_receipt_commitment(&[]),
            zkv_core::field::WideDigest::ZERO
        );
        let ab = super::wide_receipt_commitment(&[a, b]);
        assert_ne!(ab, super::wide_receipt_commitment(&[b, a]), "order matters");
        assert_ne!(
            ab,
            super::wide_receipt_commitment(&[a, (n(2), Vote(0))]),
            "votes matter"
        );
        let one = zkv_core::poseidon2_wide::compress(
            &zkv_core::field::WideDigest::ZERO,
            &zkv_core::derive::wide::receipt_leaf(&a.0, a.1),
        );
        assert_eq!(super::wide_receipt_commitment(&[a]), one);
    }

    use super::*;
    use zkv_core::derive::Secret;
    use zkv_core::election::ElectionId;

    fn entries(n: u8) -> Vec<(Nullifier, Vote)> {
        let e = ElectionId::random().unwrap();
        (0..n)
            .map(|i| {
                (
                    Secret::from_bytes([i; 32]).nullifier(&e),
                    Vote(u32::from(i) % 3),
                )
            })
            .collect()
    }

    #[test]
    fn every_receipt_verifies_and_tampering_fails() {
        let es = entries(5);
        let r = Receipts::padded(&es, 8).unwrap();
        let other = Receipts::padded(&entries(2), 2).unwrap();
        let roots = [r.root(), other.root()];
        let commitment = receipt_commitment(&roots);
        for (i, (n, v)) in es.iter().enumerate() {
            let p = r.path(i).unwrap();
            assert_eq!(r.index_of(n), Some(i));
            assert!(verify_receipt_in(n, *v, &p, 0, &roots, &commitment));
            assert!(!verify_receipt_in(
                n,
                Vote(v.0 + 1),
                &p,
                0,
                &roots,
                &commitment
            ));
            assert!(!verify_receipt_in(n, *v, &p, 1, &roots, &commitment));
            assert!(!verify_receipt_in(n, *v, &p, 2, &roots, &commitment));
            let mut bad = roots;
            bad.swap(0, 1);
            assert!(!verify_receipt_in(n, *v, &p, 1, &bad, &commitment));
        }
        assert!(r.path(5).is_none(), "no path for an empty slot");
        assert!(Receipts::padded(&es, 4).is_err());
    }

    #[test]
    fn commitment_folds_in_order() {
        let a = Receipts::padded(&entries(2), 2).unwrap().root();
        let b = Receipts::padded(&entries(3), 4).unwrap().root();
        assert_eq!(
            receipt_commitment(&[a, b]),
            compress(&compress(&Digest::ZERO, &a), &b)
        );
        assert_ne!(receipt_commitment(&[a, b]), receipt_commitment(&[b, a]));
        assert_eq!(receipt_commitment(&[]), Digest::ZERO);
    }
}
