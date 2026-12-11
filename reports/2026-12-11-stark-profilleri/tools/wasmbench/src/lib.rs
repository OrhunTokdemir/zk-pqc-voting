// SPDX-License-Identifier: MIT OR Apache-2.0

//! Measurement only (B6); not product code. Randomness comes from the host through a custom
//! getrandom backend, which exists only in this harness.

use std::cell::RefCell;

use voter_stark::ballot::{Ballot, BallotBox, cast_ballot};
use voter_stark::registry::{Registrar, SignedRoot, Voter};
use voter_stark::stark::{BALLOT_QUERIES, EXT_D};
use voter_stark::tree::MerkleTree;

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    fn js_fill_random(ptr: *mut u8, len: usize);
}

/// One definition serves getrandom 0.3 and 0.4 (same symbol and layout).
#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(
    dest: *mut u8,
    len: usize,
) -> Result<(), getrandom::Error> {
    unsafe { js_fill_random(dest, len) };
    Ok(())
}

struct State {
    voters: Vec<Voter>,
    tree: MerkleTree,
    signed: SignedRoot,
    ballot_box: BallotBox,
    last: Option<Ballot>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

#[unsafe(no_mangle)]
pub extern "C" fn ext_degree() -> u32 {
    EXT_D as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn queries() -> u32 {
    BALLOT_QUERIES as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn setup(depth: u32) -> u32 {
    let reg = Registrar::new();
    let (voters, tree, signed) = reg.register_with_depth(2026, depth as usize);
    let ballot_box = BallotBox::new(signed.clone(), &reg.verifying_key()).unwrap();
    let n = voters.len() as u32;
    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            voters,
            tree,
            signed,
            ballot_box,
            last: None,
        })
    });
    n
}

/// Proves a ballot for voter `i`; returns the proof size in bytes.
#[unsafe(no_mangle)]
pub extern "C" fn prove(i: u32) -> u32 {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let st = s.as_mut().unwrap();
        let v = &st.voters[i as usize];
        let b = cast_ballot(v, &st.tree, &st.signed, v.index as u32 % 3).unwrap();
        let len = b.proof.len() as u32;
        st.last = Some(b);
        len
    })
}

/// Checks the last ballot (STARK verification included); 1 if accepted.
#[unsafe(no_mangle)]
pub extern "C" fn verify() -> u32 {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let st = s.as_mut().unwrap();
        let b = st.last.take().unwrap();
        u32::from(st.ballot_box.submit(&b).is_ok())
    })
}
