// SPDX-License-Identifier: MIT OR Apache-2.0

//! Poseidon2 over BabyBear, **width 32**: the hashes of the BabyBear⁸ profile (docs/decisions.md, "Faz 11b",
//! "Devre içi hash").
//!
//! Each hash is one permutation truncated to [`WIDE_DIGEST_LEN`] = 15 elements (~231.8 bits of generic
//! collision resistance), so one row of the circuits computes it. The permutation is Plonky3's
//! `default_babybear_poseidon2_32`: 8 full and 30 partial rounds, computed by its designers' method for 128
//! bits. The algebraic claim is therefore 128 bits whatever the digest length; the round numbers and
//! constants are Plonky3's, unchanged.
//!
//! Layout of a tagged input (32 elements):
//!
//! | indices | content |
//! |---|---|
//! | `0..15` | primary input: K, N_e, or s (8 elements) followed by 7 zeros |
//! | `15..22` | election id (7 elements), or zeros |
//! | `22..31` | zeros; the receipt leaf puts the vote at 22 |
//! | `31` | domain tag ([`Domain`]) |
//!
//! Unlike the narrow suite ([`crate::poseidon2`]), Merkle nodes carry a tag: `left ‖ right ‖ 0 ‖ MERKLE`.
//! Every hash of this suite is domain-separated, so the tree's soundness does not rest on its fixed depth.

use std::sync::OnceLock;

use p3_baby_bear::{Poseidon2BabyBear, default_babybear_poseidon2_32};
use p3_field::PrimeCharacteristicRing;

use crate::field::{F, WIDE_DIGEST_LEN, WideDigest};
use crate::poseidon2::{Domain, EXT_LEN};
use crate::suite::{self, Wide};

/// Permutation width.
pub const WIDTH: usize = 32;
/// Start of the election-id field.
pub const EXT_OFFSET: usize = WIDE_DIGEST_LEN;
/// Where the receipt leaf puts the vote: right after the election-id field.
pub const VOTE_INDEX: usize = EXT_OFFSET + EXT_LEN;
/// Index of the domain tag.
pub const TAG_INDEX: usize = WIDTH - 1;

const _: () = assert!(VOTE_INDEX < TAG_INDEX);
const _: () = assert!(2 * WIDE_DIGEST_LEN < TAG_INDEX);

/// A permutation state.
pub type State = [F; WIDTH];

/// The shared permutation (`default_babybear_poseidon2_32`, the constants of the wide circuits' AIR).
pub fn perm() -> &'static Poseidon2BabyBear<WIDTH> {
    static PERM: OnceLock<Poseidon2BabyBear<WIDTH>> = OnceLock::new();
    PERM.get_or_init(default_babybear_poseidon2_32)
}

/// K = H(s ‖ 0⁷ ‖ 0⁷ ‖ 0⁹ ‖ REGISTRATION).
pub fn registration_input(secret: &[F]) -> State {
    suite::tagged_input::<Wide>(secret, &[F::ZERO; EXT_LEN], Domain::Registration)
}

/// Eligibility leaf = H(K ‖ election_id ‖ 0⁹ ‖ ELIGIBILITY).
pub fn eligibility_input(registration_key: &WideDigest, election_id: &[F; EXT_LEN]) -> State {
    suite::tagged_input::<Wide>(&registration_key.0, election_id, Domain::Eligibility)
}

/// C_e = H(s ‖ 0⁷ ‖ election_id ‖ 0⁹ ‖ COMMITMENT).
pub fn commitment_input(secret: &[F], election_id: &[F; EXT_LEN]) -> State {
    suite::tagged_input::<Wide>(secret, election_id, Domain::Commitment)
}

/// N_e = H(s ‖ 0⁷ ‖ election_id ‖ 0⁹ ‖ NULLIFIER).
pub fn nullifier_input(secret: &[F], election_id: &[F; EXT_LEN]) -> State {
    suite::tagged_input::<Wide>(secret, election_id, Domain::Nullifier)
}

/// Receipt leaf = H(N_e ‖ 0⁷ ‖ vote ‖ 0⁸ ‖ RECEIPT). N_e already binds the election.
pub fn receipt_input(nullifier: &WideDigest, vote: u32) -> State {
    let mut s = suite::tagged_input::<Wide>(&nullifier.0, &[F::ZERO; EXT_LEN], Domain::Receipt);
    s[VOTE_INDEX] = F::from_u32(vote);
    s
}

/// One permutation, truncated to a digest.
pub fn hash(input: State) -> WideDigest {
    suite::hash::<Wide>(input)
}

/// Merkle node: `left ‖ right ‖ 0 ‖ MERKLE`.
pub fn compress(left: &WideDigest, right: &WideDigest) -> WideDigest {
    suite::compress::<Wide>(left, right)
}

#[cfg(test)]
mod tests {
    use p3_symmetric::Permutation;

    use super::*;

    // Pins the permutation to Plonky3's own known answer (p3-baby-bear 0.9.0-rc.2,
    // `test_default_babybear_poseidon2_width_32`): if the constants ever changed, every stored value and every
    // circuit of the profile would change with them.
    #[test]
    fn permutation_matches_plonky3_known_answer() {
        let input: State = F::new_array([
            377682961, 1957793603, 980981814, 6565119, 1583211709, 176593168, 1672635515,
            226854190, 1096634172, 1317773742, 1472230830, 1621534427, 559807320, 1484241910,
            1847825942, 3491998, 950152427, 1935451636, 275759400, 227625951, 1271142011,
            1492341973, 1502961189, 147694103, 1939834518, 1449972249, 1822424048, 1518111482,
            714203295, 383863563, 411489861, 1253612091,
        ]);
        let expected: State = F::new_array([
            303440672, 985419733, 780962554, 1395263823, 188752116, 1348917749, 677984158,
            667170017, 97281439, 178741618, 1770541242, 1894441262, 847173187, 1374453653,
            1242356754, 1485142795, 1019698843, 334329175, 540395852, 918117757, 1288401072,
            508687761, 996827321, 1660764537, 546969284, 1848510002, 334793951, 736596659,
            1928951999, 1444080616, 55017699, 1832626373,
        ]);
        assert_eq!(perm().permute(input), expected);
        assert_eq!(hash(input).0, expected[..WIDE_DIGEST_LEN]);
    }

    #[test]
    fn receipt_puts_the_vote_after_the_election_field() {
        let n = WideDigest(core::array::from_fn(|i| F::from_u32(9 + i as u32)));
        let s = receipt_input(&n, 3);
        assert_eq!(&s[..WIDE_DIGEST_LEN], &n.0);
        assert!(s[EXT_OFFSET..VOTE_INDEX].iter().all(|x| *x == F::ZERO));
        assert_eq!(s[VOTE_INDEX], F::from_u32(3));
        assert!(s[VOTE_INDEX + 1..TAG_INDEX].iter().all(|x| *x == F::ZERO));
        assert_eq!(s[TAG_INDEX], Domain::Receipt.tag());
        assert_ne!(hash(receipt_input(&n, 0)), hash(receipt_input(&n, 1)));
    }

    #[test]
    fn same_inputs_different_domains_differ() {
        let x: [F; 8] = [F::from_u32(42); 8];
        let eid = [F::from_u32(9); EXT_LEN];
        assert_ne!(
            hash(commitment_input(&x, &eid)),
            hash(nullifier_input(&x, &eid))
        );
    }
}
