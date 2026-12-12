// SPDX-License-Identifier: MIT OR Apache-2.0

//! Test fixture: one election with its eligibility tree and voting tree, built as e-Devlet and the
//! voting server build them (sorted leaves, zero padding).

#![allow(dead_code)]

use zkv_core::derive::{Commitment, Secret};
use zkv_core::election::ElectionId;
use zkv_core::field::Digest;
use zkv_core::merkle::{MerklePath, MerkleTree};

pub struct Election {
    pub id: ElectionId,
    pub depth: usize,
    pub voters: Vec<Secret>,
    pub eligibility: MerkleTree,
    pub voting: MerkleTree,
}

impl Election {
    /// `n` registered and eligible voters, all of whom committed, in trees of `depth` levels.
    pub fn new(n: usize, depth: usize) -> Self {
        let id = ElectionId::random().unwrap();
        let voters: Vec<Secret> = (0..n).map(|_| Secret::random().unwrap()).collect();
        let leaves = voters
            .iter()
            .map(|s| s.registration_key().eligibility_leaf(&id).0)
            .collect();
        let eligibility = MerkleTree::build_sorted(leaves, depth).unwrap();
        let commitments = voters.iter().map(|s| s.commitment(&id).0).collect();
        let voting = MerkleTree::build_sorted(commitments, depth).unwrap();
        Self {
            id,
            depth,
            voters,
            eligibility,
            voting,
        }
    }

    pub fn eligibility_path(&self, s: &Secret) -> MerklePath {
        let leaf = s.registration_key().eligibility_leaf(&self.id).0;
        let i = self.eligibility.position(&leaf).expect("registered voter");
        self.eligibility.path(i).unwrap()
    }

    pub fn voting_path(&self, s: &Secret) -> MerklePath {
        let i = self
            .voting
            .position(&s.commitment(&self.id).0)
            .expect("committed voter");
        self.voting.path(i).unwrap()
    }

    pub fn commitment(&self, s: &Secret) -> Commitment {
        s.commitment(&self.id)
    }
}

/// A digest that differs from `d` in one element.
pub fn tweak(d: &Digest) -> Digest {
    use p3_field::PrimeCharacteristicRing;
    let mut x = *d;
    x.0[0] += zkv_core::field::F::ONE;
    x
}
