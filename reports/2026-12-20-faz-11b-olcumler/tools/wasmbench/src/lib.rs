// SPDX-License-Identifier: MIT OR Apache-2.0

//! Measurement only (phase 11b, PR 5); not product code. Proves one voter proof per call: the ballot or the permit
//! proof (trees of depth 10, the largest an election may use; 4 choices), of the BabyBear⁴ or the BabyBear⁸
//! profile, in the same single-threaded wasm32 build a browser runs. `verify` then decodes and verifies the last
//! proof as a verifier would. Randomness comes from the host (`crypto.getRandomValues`) through a custom getrandom
//! backend, which exists only in this harness.

use std::cell::RefCell;

use zk_pqc_voting_circuits::{stark, stark_bb8};
use zkv_core::derive::Secret;
use zkv_core::election::{ElectionId, Vote};
use zkv_core::field::{Digest, WideDigest};
use zkv_core::merkle::{MerklePath, root_from_path};

/// Depth of both trees.
const DEPTH: usize = 10;
/// Choices of the ballot proof.
const CHOICES: u32 = 4;

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    /// Fills `len` bytes at `ptr` with the host's cryptographic randomness.
    fn js_fill_random(ptr: *mut u8, len: usize);
}

/// getrandom's custom backend (`--cfg getrandom_backend="custom"`): the host's `crypto.getRandomValues`.
#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(dest: *mut u8, len: usize) -> Result<(), getrandom::Error> {
    unsafe { js_fill_random(dest, len) };
    Ok(())
}

/// The last proof's bytes, and how to verify them against what it states.
struct Last {
    proof: Vec<u8>,
    verify: Box<dyn Fn(&[u8]) -> bool>,
}

thread_local! {
    static LAST: RefCell<Option<Last>> = const { RefCell::new(None) };
}

/// A random path of `DEPTH` levels with narrow digests (only the shape matters for the cost).
fn narrow_path(e: &ElectionId) -> MerklePath<Digest> {
    MerklePath {
        siblings: (0..DEPTH).map(|_| Secret::random().unwrap().commitment(e).0).collect(),
        bits: (0..DEPTH).map(|i| i % 3 == 1).collect(),
    }
}

/// The same with wide digests (BabyBear⁸).
fn wide_path(e: &ElectionId) -> MerklePath<WideDigest> {
    MerklePath {
        siblings: (0..DEPTH).map(|_| Secret::random().unwrap().commitment_wide(e).0).collect(),
        bits: (0..DEPTH).map(|i| i % 3 == 1).collect(),
    }
}

/// Proves one proof of `kind` (0 BabyBear⁴ ballot, 1 BabyBear⁴ permit, 2 BabyBear⁸ ballot, 3 BabyBear⁸ permit) and
/// keeps it for `verify`; returns its size in bytes.
#[unsafe(no_mangle)]
pub extern "C" fn prove(kind: u32) -> u32 {
    let e = ElectionId::random().unwrap();
    let s = Secret::random().unwrap();
    let last = match kind {
        0 => {
            let path = narrow_path(&e);
            let root = root_from_path(&s.commitment(&e).0, &path).unwrap();
            let (proof, public) = stark::prove_ballot(&stark::BallotInput {
                secret: &s,
                election_id: &e,
                path: &path,
                voting_root: root,
                vote: Vote(1),
                choices: CHOICES,
            })
            .unwrap();
            Last {
                proof: stark::serialize(&proof),
                verify: Box::new(move |b| {
                    stark::decode_canonical(b).is_some_and(|p| stark::verify_ballot(&p, &public, DEPTH, CHOICES).is_ok())
                }),
            }
        }
        1 => {
            let path = narrow_path(&e);
            let root = root_from_path(&s.registration_key().eligibility_leaf(&e).0, &path).unwrap();
            let (proof, public) = stark::prove_permit(&stark::PermitInput {
                secret: &s,
                election_id: &e,
                path: &path,
                eligibility_root: root,
            })
            .unwrap();
            Last {
                proof: stark::serialize(&proof),
                verify: Box::new(move |b| {
                    stark::decode_canonical(b).is_some_and(|p| stark::verify_permit(&p, &public, DEPTH).is_ok())
                }),
            }
        }
        2 => {
            let path = wide_path(&e);
            let root = root_from_path(&s.commitment_wide(&e).0, &path).unwrap();
            let (proof, public) = stark_bb8::prove_ballot(&stark_bb8::BallotInput {
                secret: &s,
                election_id: &e,
                path: &path,
                voting_root: root,
                vote: Vote(1),
                choices: CHOICES,
            })
            .unwrap();
            Last {
                proof: stark_bb8::serialize(&proof),
                verify: Box::new(move |b| {
                    stark_bb8::decode_canonical(b)
                        .is_some_and(|p| stark_bb8::verify_ballot(&p, &public, DEPTH, CHOICES).is_ok())
                }),
            }
        }
        _ => {
            let path = wide_path(&e);
            let root = root_from_path(&s.registration_key_wide().eligibility_leaf(&e).0, &path).unwrap();
            let (proof, public) = stark_bb8::prove_permit(&stark_bb8::PermitInput {
                secret: &s,
                election_id: &e,
                path: &path,
                eligibility_root: root,
            })
            .unwrap();
            Last {
                proof: stark_bb8::serialize(&proof),
                verify: Box::new(move |b| {
                    stark_bb8::decode_canonical(b).is_some_and(|p| stark_bb8::verify_permit(&p, &public, DEPTH).is_ok())
                }),
            }
        }
    };
    let size = last.proof.len() as u32;
    LAST.with(|l| *l.borrow_mut() = Some(last));
    size
}

/// Decodes and verifies the last proof: 1 if it verifies.
#[unsafe(no_mangle)]
pub extern "C" fn verify() -> u32 {
    LAST.with(|l| {
        let l = l.borrow();
        let last = l.as_ref().unwrap();
        u32::from((last.verify)(&last.proof))
    })
}
