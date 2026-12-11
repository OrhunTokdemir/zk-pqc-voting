// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Message handler of the prover worker: maps `{ id, op, args }` to the wasm functions and answers
// `{ id, ok, result }` or `{ id, ok: false, error }`. Kept free of worker globals so Node tests can
// drive it directly with the `--target nodejs` build.

const OPS = {
  version: (w) => w.version(),
  registrationKey: (w, a) => w.registration_key(a.secret),
  eligibilityLeaf: (w, a) => w.eligibility_leaf(a.secret, a.electionId),
  commitment: (w, a) => w.commitment(a.secret, a.electionId),
  nullifier: (w, a) => w.nullifier(a.secret, a.electionId),
  provePermit: (w, a) => {
    const p = w.prove_permit(a.signedEligibilityRoot, a.edevletKey, a.secret, a.siblings, a.index);
    const out = { commitment: p.commitment, proof: p.proof };
    p.free();
    return out;
  },
  verifyPermit: (w, a) => {
    w.verify_permit(a.proof, a.eligibilityRoot, a.electionId, a.commitment, a.depth);
    return true;
  },
  proveBallot: (w, a) => {
    const p = w.prove_ballot(
      a.signedVotingRoot, a.adminKey, a.secret, a.siblings, a.index, a.vote, a.choices,
    );
    const out = { nullifier: p.nullifier, proof: p.proof };
    p.free();
    return out;
  },
  verifyBallot: (w, a) => {
    w.verify_ballot(a.proof, a.votingRoot, a.electionId, a.nullifier, a.vote, a.depth, a.choices);
    return true;
  },
  verifyReceipt: (w, a) =>
    w.verify_receipt(a.nullifier, a.vote, a.siblings, a.index, a.group, a.groupRoots, a.commitment),
};

/** Byte buffers of a result, to transfer instead of copy. */
export function transferables(result) {
  if (result instanceof Uint8Array) return [result.buffer];
  if (result && typeof result === 'object') {
    return Object.values(result).filter((v) => v instanceof Uint8Array).map((v) => v.buffer);
  }
  return [];
}

/** Run one request against the loaded wasm module. Never throws. */
export function handle(wasm, message) {
  const { id, op, args } = message ?? {};
  const run = OPS[op];
  if (!run) return { id, ok: false, error: `unknown operation: ${String(op)}` };
  try {
    return { id, ok: true, result: run(wasm, args ?? {}) };
  } catch (e) {
    return { id, ok: false, error: e instanceof Error ? e.message : String(e) };
  }
}

export const operations = Object.keys(OPS);
