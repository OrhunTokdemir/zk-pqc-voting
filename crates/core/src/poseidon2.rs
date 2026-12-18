// SPDX-License-Identifier: MIT OR Apache-2.0

//! Poseidon2 over BabyBear, width 16, and the input layout of every hash in the protocol.
//!
//! Each hash is one permutation truncated to [`DIGEST_LEN`] elements, so one AIR row computes it.
//! The circuits build their traces from the same `*_input` functions.
//!
//! Layout of a tagged input (16 elements):
//!
//! | indices | content |
//! |---|---|
//! | `0..8` | primary input: s, K or N_e |
//! | `8..15` | election id (7 elements), the vote followed by zeros, or zeros |
//! | `15` | domain tag ([`Domain`]) |
//!
//! Merkle nodes use the whole state for `left ‖ right` and carry no tag. That is safe here because
//! trees have a fixed depth and every leaf is computed inside the circuit as a tagged hash, so an
//! inner node can never be presented as a leaf (docs/decisions.md).

use std::sync::OnceLock;

use p3_baby_bear::{Poseidon2BabyBear, default_babybear_poseidon2_16};
use p3_field::PrimeCharacteristicRing;
use p3_symmetric::Permutation;

use crate::field::{DIGEST_LEN, Digest, F};

/// Permutation width.
pub const WIDTH: usize = 16;
/// Start of the second input field (election id, vote).
pub const EXT_OFFSET: usize = DIGEST_LEN;
/// Length of the second input field.
pub const EXT_LEN: usize = 7;
/// Index of the domain tag.
pub const TAG_INDEX: usize = WIDTH - 1;

const _: () = assert!(EXT_OFFSET + EXT_LEN == TAG_INDEX);

/// A permutation state.
pub type State = [F; WIDTH];

/// Domain-separation tags, placed at [`TAG_INDEX`]. The values are part of the circuits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Domain {
    /// K = H(s ‖ 0⁷ ‖ 1)
    Registration = 1,
    /// eligibility leaf = H(K ‖ election_id ‖ 2)
    Eligibility = 2,
    /// C_e = H(s ‖ election_id ‖ 3)
    Commitment = 3,
    /// N_e = H(s ‖ election_id ‖ 4)
    Nullifier = 4,
    /// receipt leaf = H(N_e ‖ vote ‖ 0⁵ ‖ 5)
    Receipt = 5,
    /// Merkle node of the wide suite only: `left ‖ right ‖ 0 ‖ 6` (`crate::poseidon2_wide`). The narrow
    /// suite's nodes carry no tag (see the module docs).
    Merkle = 6,
}

impl Domain {
    pub const fn tag(self) -> F {
        F::new(self as u32)
    }
}

/// The shared permutation (`default_babybear_poseidon2_16`, the constants of the AIR).
pub fn perm() -> &'static Poseidon2BabyBear<WIDTH> {
    static PERM: OnceLock<Poseidon2BabyBear<WIDTH>> = OnceLock::new();
    PERM.get_or_init(default_babybear_poseidon2_16)
}

/// `primary ‖ ext ‖ tag`.
pub fn tagged_input(primary: &[F; DIGEST_LEN], ext: &[F; EXT_LEN], domain: Domain) -> State {
    let mut s = [F::ZERO; WIDTH];
    s[..DIGEST_LEN].copy_from_slice(primary);
    s[EXT_OFFSET..TAG_INDEX].copy_from_slice(ext);
    s[TAG_INDEX] = domain.tag();
    s
}

pub fn registration_input(secret: &[F; DIGEST_LEN]) -> State {
    tagged_input(secret, &[F::ZERO; EXT_LEN], Domain::Registration)
}

pub fn eligibility_input(registration_key: &Digest, election_id: &[F; EXT_LEN]) -> State {
    tagged_input(&registration_key.0, election_id, Domain::Eligibility)
}

pub fn commitment_input(secret: &[F; DIGEST_LEN], election_id: &[F; EXT_LEN]) -> State {
    tagged_input(secret, election_id, Domain::Commitment)
}

pub fn nullifier_input(secret: &[F; DIGEST_LEN], election_id: &[F; EXT_LEN]) -> State {
    tagged_input(secret, election_id, Domain::Nullifier)
}

pub fn receipt_input(nullifier: &Digest, vote: u32) -> State {
    let mut ext = [F::ZERO; EXT_LEN];
    ext[0] = F::from_u32(vote);
    tagged_input(&nullifier.0, &ext, Domain::Receipt)
}

/// `left ‖ right` (no tag).
pub fn compress_input(left: &Digest, right: &Digest) -> State {
    let mut s = [F::ZERO; WIDTH];
    s[..DIGEST_LEN].copy_from_slice(&left.0);
    s[DIGEST_LEN..].copy_from_slice(&right.0);
    s
}

/// One permutation, truncated to a digest.
pub fn hash(input: State) -> Digest {
    let out = perm().permute(input);
    Digest(
        out[..DIGEST_LEN]
            .try_into()
            .expect("width >= digest length"),
    )
}

/// Merkle node.
pub fn compress(left: &Digest, right: &Digest) -> Digest {
    hash(compress_input(left, right))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_distinct_and_in_place() {
        let tags = [
            Domain::Registration,
            Domain::Eligibility,
            Domain::Commitment,
            Domain::Nullifier,
            Domain::Receipt,
            Domain::Merkle,
        ]
        .map(|d| d.tag());
        for i in 0..tags.len() {
            for j in i + 1..tags.len() {
                assert_ne!(tags[i], tags[j]);
            }
        }
        let s = registration_input(&[F::ONE; DIGEST_LEN]);
        assert_eq!(s[TAG_INDEX], F::ONE);
        assert!(s[EXT_OFFSET..TAG_INDEX].iter().all(|x| *x == F::ZERO));
        let r = receipt_input(&Digest::ZERO, 3);
        assert_eq!(r[EXT_OFFSET], F::from_u32(3));
        assert_eq!(r[TAG_INDEX], F::from_u32(5));
    }

    #[test]
    fn same_inputs_different_domains_differ() {
        let x = [F::from_u32(42); DIGEST_LEN];
        let eid = [F::from_u32(9); EXT_LEN];
        assert_ne!(
            hash(commitment_input(&x, &eid)),
            hash(nullifier_input(&x, &eid))
        );
    }

    // Pins the permutation to Plonky3's own known answer (p3-baby-bear 0.9.0-rc.2,
    // `test_default_babybear_poseidon2_width_16`): if the constants ever changed, every stored value
    // and every circuit would change with them.
    #[test]
    fn permutation_matches_plonky3_known_answer() {
        let input: State = F::new_array([
            894848333, 1437655012, 1200606629, 1690012884, 71131202, 1749206695, 1717947831,
            120589055, 19776022, 42382981, 1831865506, 724844064, 171220207, 1299207443, 227047920,
            1783754913,
        ]);
        let expected: State = F::new_array([
            516096821, 90309867, 1101817252, 1660784290, 360715097, 1789519026, 1788910906,
            563338433, 319524748, 1741414159, 1650859320, 894311162, 1121347488, 1692793758,
            1052633829, 1344246938,
        ]);
        assert_eq!(perm().permute(input), expected);
        assert_eq!(hash(input).0, expected[..DIGEST_LEN]);
    }
}
