// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Message handler of the verification worker: maps `{ id, op, args }` to the public checks of the wasm
// module and answers `{ id, ok, result }` or `{ id, ok: false, error }`. No operation takes a secret: the
// voter's side is the `Voter` object, which only the voter application's own worker holds
// (apps/voter-web/src/core/worker.mjs). Kept free of worker globals so Node tests can drive it directly
// with the `--target nodejs` build.

const OPS = {
  version: (w) => w.version(),
  verifyPermit: (w, a) => {
    w.verify_permit(a.proof, a.eligibilityRoot, a.electionId, a.commitment, a.depth);
    return true;
  },
  verifyBallot: (w, a) => {
    w.verify_ballot(a.proof, a.votingRoot, a.electionId, a.nullifier, a.vote, a.depth, a.choices);
    return true;
  },
  verifyReceipt: (w, a) =>
    w.verify_receipt(a.nullifier, a.vote, a.siblings, a.index, a.group, a.groupRoots, a.commitment),
};

/** Run one request against the loaded wasm module. Never throws. */
export function handle(wasm, message) {
  const { id, op, args } = message ?? {};
  // `Object.hasOwn`: a name such as `constructor` is not an operation.
  if (!Object.hasOwn(OPS, op ?? '')) {
    return { id, ok: false, error: `unknown operation: ${String(op)}` };
  }
  try {
    return { id, ok: true, result: OPS[op](wasm, args ?? {}) };
  } catch (e) {
    return { id, ok: false, error: e instanceof Error ? e.message : String(e) };
  }
}

export const operations = Object.keys(OPS);
