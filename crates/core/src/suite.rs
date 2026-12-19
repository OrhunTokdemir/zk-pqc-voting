// SPDX-License-Identifier: MIT OR Apache-2.0

//! Hash suites: which Poseidon2 permutation a proof profile uses and how the inputs of its hashes are laid
//! out (docs/decisions.md, "Faz 11b", "Devre içi hash").
//!
//! | Suite | Profile | Permutation | Digest | Merkle node |
//! |---|---|---|---|---|
//! | [`Narrow`] | BabyBear⁴ + aggregation | width 16 | 8 elements ([`Digest`]) | `left ‖ right`, no tag |
//! | [`Wide`] | BabyBear⁸ | width 32 | 15 elements ([`WideDigest`]) | `left ‖ right ‖ 0 ‖ MERKLE` |
//!
//! A tagged input is the same in both suites:
//!
//! | indices | content |
//! |---|---|
//! | `0..DIGEST_LEN` | primary input: a digest (K, N_e), or s (8 elements) followed by zeros |
//! | `EXT_OFFSET..EXT_OFFSET + 7` | the election id, or zeros |
//! | up to `TAG_INDEX` | zeros (the wide suite's receipt leaf puts the vote first) |
//! | `TAG_INDEX` (last) | domain tag ([`Domain`]) |
//!
//! For [`Narrow`] these functions give exactly the values of [`crate::poseidon2`] (a test checks it), so code
//! that is generic over [`Suite`] (the Merkle tree here, the circuits' row program) computes the BabyBear⁴
//! profile's values unchanged. Each suite keeps its own digest type: a narrow value can never be passed where
//! a wide one is expected.

use core::fmt;
use core::hash::Hash;

use p3_field::PrimeCharacteristicRing;
use p3_symmetric::Permutation;

use crate::field::{DIGEST_LEN, Digest, F, WIDE_DIGEST_LEN, WideDigest};
use crate::poseidon2::{Domain, EXT_LEN};

/// A Poseidon2 permutation, its digest length and its input layout.
pub trait Suite: Copy + fmt::Debug + PartialEq + Eq + Send + Sync + 'static {
    /// Name in messages and tests.
    const NAME: &'static str;
    /// Permutation width.
    const WIDTH: usize;
    /// Elements of a digest: the permutation's output, truncated.
    const DIGEST_LEN: usize;
    /// Start of the election-id field, right after the primary input.
    const EXT_OFFSET: usize = Self::DIGEST_LEN;
    /// Index of the domain tag: the last element of the state.
    const TAG_INDEX: usize = Self::WIDTH - 1;
    /// Tag of a Merkle node, or `None` when the node fills the whole state (the narrow suite: safe there
    /// because trees have a fixed depth and every leaf is a tagged hash computed in the circuit).
    const MERKLE_TAG: Option<Domain>;

    /// A permutation state, `[F; WIDTH]`.
    type State: Copy + fmt::Debug + PartialEq + AsRef<[F]> + AsMut<[F]> + Send + Sync + 'static;
    /// This suite's digest.
    type Digest: SuiteDigest;

    /// The all-zero state.
    fn zero_state() -> Self::State;
    /// The suite's permutation (Plonky3's default constants for this width).
    fn permute(state: Self::State) -> Self::State;
}

/// A digest of one suite: a fixed number of field elements.
pub trait SuiteDigest: Copy + Eq + Ord + Hash + fmt::Debug + Send + Sync + 'static {
    /// Number of field elements.
    const LEN: usize;
    /// The zero digest: the padding leaf of a tree (no preimage under a tagged hash is known).
    const ZERO: Self;
    /// The elements, in order.
    fn as_slice(&self) -> &[F];
    /// The digest with these elements. Panics if `elements.len() != LEN` (a bug, not bad input).
    fn from_slice(elements: &[F]) -> Self;
    /// The canonical bytes (`4 × LEN`: each element's canonical value, little-endian).
    fn to_byte_vec(&self) -> Vec<u8>;
    /// The Merkle node over `left` and `right`, with this digest's suite.
    fn compress(left: &Self, right: &Self) -> Self;
}

/// The BabyBear⁴ profile's suite: [`crate::poseidon2`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Narrow;

impl Suite for Narrow {
    const NAME: &'static str = "narrow";
    const WIDTH: usize = crate::poseidon2::WIDTH;
    const DIGEST_LEN: usize = DIGEST_LEN;
    const MERKLE_TAG: Option<Domain> = None;
    type State = [F; crate::poseidon2::WIDTH];
    type Digest = Digest;

    fn zero_state() -> Self::State {
        [F::ZERO; crate::poseidon2::WIDTH]
    }

    fn permute(state: Self::State) -> Self::State {
        crate::poseidon2::perm().permute(state)
    }
}

impl SuiteDigest for Digest {
    const LEN: usize = DIGEST_LEN;
    const ZERO: Self = Digest::ZERO;

    fn as_slice(&self) -> &[F] {
        &self.0
    }

    fn from_slice(elements: &[F]) -> Self {
        Self(elements.try_into().expect("a narrow digest has 8 elements"))
    }

    fn to_byte_vec(&self) -> Vec<u8> {
        self.to_bytes().to_vec()
    }

    fn compress(left: &Self, right: &Self) -> Self {
        compress::<Narrow>(left, right)
    }
}

/// The BabyBear⁸ profile's suite: [`crate::poseidon2_wide`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wide;

impl Suite for Wide {
    const NAME: &'static str = "wide";
    const WIDTH: usize = crate::poseidon2_wide::WIDTH;
    const DIGEST_LEN: usize = WIDE_DIGEST_LEN;
    const MERKLE_TAG: Option<Domain> = Some(Domain::Merkle);
    type State = [F; crate::poseidon2_wide::WIDTH];
    type Digest = WideDigest;

    fn zero_state() -> Self::State {
        [F::ZERO; crate::poseidon2_wide::WIDTH]
    }

    fn permute(state: Self::State) -> Self::State {
        crate::poseidon2_wide::perm().permute(state)
    }
}

impl SuiteDigest for WideDigest {
    const LEN: usize = WIDE_DIGEST_LEN;
    const ZERO: Self = WideDigest::ZERO;

    fn as_slice(&self) -> &[F] {
        &self.0
    }

    fn from_slice(elements: &[F]) -> Self {
        Self(elements.try_into().expect("a wide digest has 15 elements"))
    }

    fn to_byte_vec(&self) -> Vec<u8> {
        self.to_bytes().to_vec()
    }

    fn compress(left: &Self, right: &Self) -> Self {
        compress::<Wide>(left, right)
    }
}

/// `primary ‖ 0… ‖ ext ‖ 0… ‖ tag`. `primary` is a digest, or s (8 elements; the wide suite pads it with
/// zeros up to its digest length). Panics if `primary` is longer than a digest (a bug, not bad input).
pub fn tagged_input<S: Suite>(primary: &[F], ext: &[F; EXT_LEN], domain: Domain) -> S::State {
    assert!(
        primary.len() <= S::DIGEST_LEN,
        "primary input longer than a digest"
    );
    let mut state = S::zero_state();
    let s = state.as_mut();
    s[..primary.len()].copy_from_slice(primary);
    s[S::EXT_OFFSET..S::EXT_OFFSET + EXT_LEN].copy_from_slice(ext);
    s[S::TAG_INDEX] = domain.tag();
    state
}

/// `left ‖ right`, then the suite's Merkle tag if it has one (`0` in between in the wide suite).
pub fn compress_input<S: Suite>(left: &S::Digest, right: &S::Digest) -> S::State {
    let d = S::DIGEST_LEN;
    let mut state = S::zero_state();
    let s = state.as_mut();
    s[..d].copy_from_slice(left.as_slice());
    s[d..2 * d].copy_from_slice(right.as_slice());
    if let Some(tag) = S::MERKLE_TAG {
        s[S::TAG_INDEX] = tag.tag();
    }
    state
}

/// One permutation, truncated to a digest.
pub fn hash<S: Suite>(input: S::State) -> S::Digest {
    S::Digest::from_slice(&S::permute(input).as_ref()[..S::DIGEST_LEN])
}

/// Merkle node.
pub fn compress<S: Suite>(left: &S::Digest, right: &S::Digest) -> S::Digest {
    hash::<S>(compress_input::<S>(left, right))
}

/// Checks of a suite's layout, shared by both suites' tests: the fields do not overlap and a Merkle node fits.
#[cfg(test)]
fn assert_layout<S: Suite>() {
    assert!(
        S::EXT_OFFSET + EXT_LEN <= S::TAG_INDEX,
        "{}: election id overlaps the tag",
        S::NAME
    );
    assert!(
        S::DIGEST_LEN >= crate::derive::SECRET_ELEMS,
        "{}: s does not fit",
        S::NAME
    );
    match S::MERKLE_TAG {
        None => assert_eq!(
            2 * S::DIGEST_LEN,
            S::WIDTH,
            "{}: untagged node fills the state",
            S::NAME
        ),
        Some(_) => assert!(
            2 * S::DIGEST_LEN < S::TAG_INDEX,
            "{}: tagged node overlaps the tag",
            S::NAME
        ),
    }
    assert_eq!(S::zero_state().as_ref().len(), S::WIDTH);
    assert_eq!(S::Digest::LEN, S::DIGEST_LEN);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::poseidon2 as narrow;

    #[test]
    fn layouts() {
        assert_layout::<Narrow>();
        assert_layout::<Wide>();
        assert_eq!(
            (Narrow::EXT_OFFSET, Narrow::TAG_INDEX),
            (narrow::EXT_OFFSET, narrow::TAG_INDEX)
        );
        assert_eq!((Wide::EXT_OFFSET, Wide::TAG_INDEX), (15, 31));
    }

    /// The generic functions give the narrow module's values exactly: the BabyBear⁴ profile is unchanged.
    #[test]
    fn narrow_suite_is_the_narrow_module() {
        let primary: [F; DIGEST_LEN] = core::array::from_fn(|i| F::from_u32(11 + i as u32));
        let eid: [F; EXT_LEN] = core::array::from_fn(|i| F::from_u32(1_000 + i as u32));
        for domain in [
            Domain::Registration,
            Domain::Eligibility,
            Domain::Commitment,
            Domain::Nullifier,
        ] {
            let generic = tagged_input::<Narrow>(&primary, &eid, domain);
            assert_eq!(generic, narrow::tagged_input(&primary, &eid, domain));
            assert_eq!(hash::<Narrow>(generic), narrow::hash(generic));
        }
        let (l, r) = (
            Digest(primary),
            Digest(core::array::from_fn(|i| F::from_u32(7 * i as u32))),
        );
        assert_eq!(
            compress_input::<Narrow>(&l, &r),
            narrow::compress_input(&l, &r)
        );
        assert_eq!(compress::<Narrow>(&l, &r), narrow::compress(&l, &r));
    }

    #[test]
    fn wide_inputs_are_laid_out_and_tagged() {
        let s: [F; 8] = core::array::from_fn(|i| F::from_u32(1 + i as u32));
        let eid: [F; EXT_LEN] = core::array::from_fn(|i| F::from_u32(100 + i as u32));
        let st = tagged_input::<Wide>(&s, &eid, Domain::Nullifier);
        assert_eq!(&st[..8], &s);
        assert!(
            st[8..15].iter().all(|x| *x == F::ZERO),
            "s is padded with zeros"
        );
        assert_eq!(&st[15..22], &eid);
        assert!(st[22..31].iter().all(|x| *x == F::ZERO));
        assert_eq!(st[31], Domain::Nullifier.tag());

        let l = WideDigest(core::array::from_fn(|i| F::from_u32(1 + i as u32)));
        let r = WideDigest(core::array::from_fn(|i| F::from_u32(50 + i as u32)));
        let node = compress_input::<Wide>(&l, &r);
        assert_eq!(&node[..15], &l.0);
        assert_eq!(&node[15..30], &r.0);
        assert_eq!((node[30], node[31]), (F::ZERO, Domain::Merkle.tag()));
        // The order of the children matters, and a node is not a leaf-style hash of the same elements.
        assert_ne!(compress::<Wide>(&l, &r), compress::<Wide>(&r, &l));
    }
}
