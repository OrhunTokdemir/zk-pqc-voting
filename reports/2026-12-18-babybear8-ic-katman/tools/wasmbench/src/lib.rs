// SPDX-License-Identifier: MIT OR Apache-2.0

//! Measurement only (phase 11b); not product code. One ballot proof (voting tree of depth 10, 4 choices) per
//! call, with the BabyBear⁴ profile or the BabyBear⁸ profile and one of its three inner layers, so that the
//! layers are compared in the same single-threaded wasm32 build a browser runs. Randomness comes from the
//! host through a custom getrandom backend, which exists only in this harness.

use std::cell::RefCell;

use zk_pqc_voting_circuits::stark;
use zk_pqc_voting_circuits::stark_bb8::{self, blake3, poseidon2, sha256};
use zkv_core::derive::Secret;
use zkv_core::election::{ElectionId, Vote};
use zkv_core::merkle::{MerklePath, root_from_path};

const DEPTH: usize = 10;
const CHOICES: u32 = 4;

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    fn js_fill_random(ptr: *mut u8, len: usize);
}

/// getrandom's custom backend (`--cfg getrandom_backend="custom"`): the host's `crypto.getRandomValues`.
#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(
    dest: *mut u8,
    len: usize,
) -> Result<(), getrandom::Error> {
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

fn election() -> ElectionId {
    ElectionId::random().unwrap()
}

/// Proves one ballot with `layer` (0 BabyBear⁴, 1 Poseidon2-32, 2 SHA-256, 3 BLAKE3); returns its size.
#[unsafe(no_mangle)]
pub extern "C" fn prove(layer: u32) -> u32 {
    let e = election();
    let s = Secret::random().unwrap();
    let last = if layer == 0 {
        let path = MerklePath {
            siblings: (0..DEPTH).map(|_| Secret::random().unwrap().commitment(&e).0).collect(),
            bits: (0..DEPTH).map(|i| i % 3 == 1).collect(),
        };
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
                stark::decode_canonical(b)
                    .is_some_and(|p| stark::verify_ballot(&p, &public, DEPTH, CHOICES).is_ok())
            }),
        }
    } else {
        let path = MerklePath {
            siblings: (0..DEPTH).map(|_| Secret::random().unwrap().commitment_wide(&e).0).collect(),
            bits: (0..DEPTH).map(|i| i % 3 == 1).collect(),
        };
        let root = root_from_path(&s.commitment_wide(&e).0, &path).unwrap();
        let input = stark_bb8::BallotInput {
            secret: &s,
            election_id: &e,
            path: &path,
            voting_root: root,
            vote: Vote(1),
            choices: CHOICES,
        };
        macro_rules! layer {
            ($m:ident) => {{
                let (proof, public) = $m::prove_ballot(&input).unwrap();
                Last {
                    proof: $m::serialize(&proof),
                    verify: Box::new(move |b| {
                        $m::decode_canonical(b)
                            .is_some_and(|p| $m::verify_ballot(&p, &public, DEPTH, CHOICES).is_ok())
                    }),
                }
            }};
        }
        match layer {
            1 => layer!(poseidon2),
            2 => layer!(sha256),
            _ => layer!(blake3),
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
