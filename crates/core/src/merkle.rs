// SPDX-License-Identifier: MIT OR Apache-2.0

//! Poseidon2 Merkle tree with a fixed depth (adapted from `plonky3-test-with-wasm@90ee868`, `tree.rs`).
//!
//! Generic over the digest type, so one tree serves both hash suites ([`crate::suite`]): `MerkleTree` (the
//! default parameter) is the narrow suite's tree, `MerkleTree<WideDigest>` the wide suite's, each node
//! computed by its digest's [`SuiteDigest::compress`].
//!
//! The eligibility tree and the voting tree are built with [`MerkleTree::build_sorted`]: leaves sorted
//! by value (so their order reveals nothing about arrival order), duplicates refused, padded with
//! [`Digest::ZERO`] to `2^depth`. A padding leaf cannot be proven: that would need a preimage of the
//! zero digest under a tagged hash.

use crate::Error;
use crate::field::Digest;
use crate::suite::SuiteDigest;

/// Smallest supported depth (2 leaves).
pub const MIN_DEPTH: usize = 1;
/// Largest depth the tree supports (65,536 leaves); beyond [`MAX_ELECTION_DEPTH`] for experiments only.
pub const MAX_DEPTH: usize = 16;
/// Largest depth an election may use (1,024 voters, question S2.4).
pub const MAX_ELECTION_DEPTH: usize = 10;

pub fn depth_supported(depth: usize) -> bool {
    (MIN_DEPTH..=MAX_DEPTH).contains(&depth)
}

/// Authentication path from the leaf level up. `bits[k]` is true when the running node is the right
/// child at level `k`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MerklePath<D = Digest> {
    pub siblings: Vec<D>,
    pub bits: Vec<bool>,
}

impl<D> MerklePath<D> {
    pub fn depth(&self) -> usize {
        self.siblings.len()
    }

    /// Leaf index encoded by the direction bits.
    pub fn index(&self) -> usize {
        self.bits
            .iter()
            .enumerate()
            .map(|(k, &b)| usize::from(b) << k)
            .sum()
    }
}

#[derive(Clone, Debug)]
pub struct MerkleTree<D = Digest> {
    /// `levels[0]` are the leaves; `levels[depth]` holds only the root.
    levels: Vec<Vec<D>>,
}

impl<D: SuiteDigest> MerkleTree<D> {
    /// Tree over exactly `2^depth` leaves, in the given order.
    pub fn new(leaves: Vec<D>) -> Result<Self, Error> {
        let n = leaves.len();
        if !n.is_power_of_two() || !depth_supported(n.trailing_zeros() as usize) {
            return Err(Error::Merkle(
                "leaf count must be 2^depth for a supported depth",
            ));
        }
        let mut levels = vec![leaves];
        while levels.last().expect("non-empty").len() > 1 {
            let prev = levels.last().expect("non-empty");
            let next = prev
                .as_chunks::<2>()
                .0
                .iter()
                .map(|[l, r]| D::compress(l, r))
                .collect();
            levels.push(next);
        }
        Ok(Self { levels })
    }

    /// Sort `leaves` by value, refuse duplicates, pad with zero digests to `2^depth`.
    pub fn build_sorted(mut leaves: Vec<D>, depth: usize) -> Result<Self, Error> {
        if !depth_supported(depth) {
            return Err(Error::Merkle("unsupported depth"));
        }
        if leaves.len() > 1 << depth {
            return Err(Error::Merkle("more leaves than the depth allows"));
        }
        leaves.sort_unstable();
        if leaves.windows(2).any(|w| w[0] == w[1]) {
            return Err(Error::Merkle("duplicate leaf"));
        }
        if leaves.contains(&D::ZERO) {
            return Err(Error::Merkle("the zero digest is reserved for padding"));
        }
        leaves.resize(1 << depth, D::ZERO);
        Self::new(leaves)
    }

    pub fn depth(&self) -> usize {
        self.levels.len() - 1
    }

    pub fn num_leaves(&self) -> usize {
        self.levels[0].len()
    }

    pub fn leaves(&self) -> &[D] {
        &self.levels[0]
    }

    pub fn root(&self) -> D {
        self.levels[self.depth()][0]
    }

    /// Position of `leaf` (linear search; trees here have at most 2^16 leaves).
    pub fn position(&self, leaf: &D) -> Option<usize> {
        self.levels[0].iter().position(|l| l == leaf)
    }

    pub fn path(&self, index: usize) -> Result<MerklePath<D>, Error> {
        if index >= self.num_leaves() {
            return Err(Error::Merkle("leaf index out of range"));
        }
        let mut siblings = Vec::with_capacity(self.depth());
        let mut bits = Vec::with_capacity(self.depth());
        for (k, level) in self.levels[..self.depth()].iter().enumerate() {
            let i = index >> k;
            siblings.push(level[i ^ 1]);
            bits.push(i & 1 == 1);
        }
        Ok(MerklePath { siblings, bits })
    }
}

/// Root recomputed from a leaf and its path (the out-of-circuit reference for the AIR).
/// `None` if the path is malformed.
pub fn root_from_path<D: SuiteDigest>(leaf: &D, path: &MerklePath<D>) -> Option<D> {
    if path.siblings.len() != path.bits.len() || !depth_supported(path.depth()) {
        return None;
    }
    let mut node = *leaf;
    for (sib, &right) in path.siblings.iter().zip(&path.bits) {
        node = if right {
            D::compress(sib, &node)
        } else {
            D::compress(&node, sib)
        };
    }
    Some(node)
}

/// `leaf` is in the tree with `root` at the position the path encodes.
pub fn verify_path<D: SuiteDigest>(root: &D, leaf: &D, path: &MerklePath<D>) -> bool {
    root_from_path(leaf, path).is_some_and(|r| r == *root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::{F, WideDigest};
    use crate::poseidon2::compress;
    use p3_field::PrimeCharacteristicRing;

    fn leaf(i: u32) -> Digest {
        let mut d = Digest::ZERO;
        d.0[0] = F::from_u32(i + 1);
        d.0[7] = F::from_u32(i * 31 + 5);
        d
    }

    #[test]
    fn every_path_verifies_and_tampering_fails() {
        let leaves: Vec<_> = (0..8).map(leaf).collect();
        let t = MerkleTree::new(leaves.clone()).unwrap();
        assert_eq!(t.depth(), 3);
        for (i, l) in leaves.iter().enumerate() {
            let p = t.path(i).unwrap();
            assert_eq!(p.index(), i);
            assert!(verify_path(&t.root(), l, &p));
            assert!(!verify_path(&t.root(), &leaf(99), &p));
            let mut flipped = p.clone();
            flipped.bits[0] = !flipped.bits[0];
            assert!(!verify_path(&t.root(), l, &flipped));
        }
        let mut short = t.path(0).unwrap();
        short.bits.pop();
        assert_eq!(root_from_path(&leaves[0], &short), None);
        assert!(t.path(8).is_err());
    }

    #[test]
    fn root_matches_manual_computation() {
        let l: Vec<_> = (0..2).map(leaf).collect();
        let t = MerkleTree::new(l.clone()).unwrap();
        assert_eq!(t.root(), compress(&l[0], &l[1]));
    }

    #[test]
    fn sorted_padded_build() {
        let t = MerkleTree::build_sorted(vec![leaf(5), leaf(1), leaf(3)], 2).unwrap();
        assert_eq!(t.leaves(), &[leaf(1), leaf(3), leaf(5), Digest::ZERO]);
        assert_eq!(t.position(&leaf(3)), Some(1));
        assert_eq!(
            MerkleTree::build_sorted(vec![leaf(5), leaf(1)], 2)
                .unwrap()
                .root(),
            MerkleTree::build_sorted(vec![leaf(1), leaf(5)], 2)
                .unwrap()
                .root()
        );
        assert!(MerkleTree::build_sorted(vec![leaf(1), leaf(1)], 2).is_err());
        assert!(MerkleTree::build_sorted((0..5).map(leaf).collect(), 2).is_err());
        assert!(MerkleTree::build_sorted(vec![Digest::ZERO], 2).is_err());
        assert!(MerkleTree::build_sorted(vec![leaf(1)], 0).is_err());
        assert!(MerkleTree::build_sorted(vec![leaf(1)], 17).is_err());
    }

    /// The wide suite's tree: same structure, its own (tagged) nodes.
    #[test]
    fn wide_tree() {
        let leaf = |i: u32| {
            let mut d = WideDigest::ZERO;
            d.0[0] = F::from_u32(i + 1);
            d.0[14] = F::from_u32(i * 17 + 3);
            d
        };
        let leaves: Vec<_> = (0..4).map(leaf).collect();
        let t = MerkleTree::new(leaves.clone()).unwrap();
        assert_eq!(t.depth(), 2);
        assert_eq!(
            t.root(),
            crate::poseidon2_wide::compress(
                &crate::poseidon2_wide::compress(&leaves[0], &leaves[1]),
                &crate::poseidon2_wide::compress(&leaves[2], &leaves[3])
            )
        );
        for (i, l) in leaves.iter().enumerate() {
            let p = t.path(i).unwrap();
            assert!(verify_path(&t.root(), l, &p));
            assert!(!verify_path(&t.root(), &leaf(99), &p));
        }
        let sorted = MerkleTree::build_sorted(vec![leaf(3), leaf(1)], 2).unwrap();
        assert_eq!(
            sorted.leaves(),
            &[leaf(1), leaf(3), WideDigest::ZERO, WideDigest::ZERO]
        );
        assert!(MerkleTree::build_sorted(vec![WideDigest::ZERO], 2).is_err());
    }

    #[test]
    fn rejects_bad_leaf_counts() {
        assert!(MerkleTree::new(vec![leaf(0); 3]).is_err());
        assert!(MerkleTree::new(vec![leaf(0)]).is_err()); // depth 0 unsupported
        assert!(MerkleTree::<Digest>::new(vec![]).is_err());
    }
}
