// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The wasm build (`--target nodejs`) through the worker's message handler: derivations, both proofs,
// verification and the negative cases. Built and run by `make wasm-test`, which also writes the
// fixture (signed roots under public test keys).

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { test } from 'node:test';
import { createProver } from '../js/client.mjs';
import { handle, operations } from '../js/handler.mjs';

const root = new URL('../../../target/wasm-pkg/', import.meta.url);
const wasm = createRequire(import.meta.url)(new URL('node/zk_pqc_voting_wasm.js', root).pathname);
const raw = JSON.parse(readFileSync(new URL('fixture.json', root), 'utf8'));
const hex = (h) => Uint8Array.from(Buffer.from(h, 'hex'));
const fx = Object.fromEntries(
  Object.entries(raw).map(([k, v]) => [k, typeof v === 'string' && /^[0-9a-f]+$/.test(v) ? hex(v) : v]),
);

let nextId = 0;
function call(op, args) {
  const reply = handle(wasm, { id: nextId++, op, args });
  if (!reply.ok) throw new Error(reply.error);
  return reply.result;
}

const permitArgs = {
  signedEligibilityRoot: fx.signed_eligibility_root,
  edevletKey: fx.edevlet_key,
  secret: fx.secret,
  siblings: fx.eligibility_siblings,
  index: fx.eligibility_index,
};
const ballotArgs = (vote) => ({
  signedVotingRoot: fx.signed_voting_root,
  adminKey: fx.admin_key,
  secret: fx.secret,
  siblings: fx.voting_siblings,
  index: fx.voting_index,
  vote,
  choices: fx.choices,
});

test('derivations are deterministic and distinct', () => {
  const k = call('registrationKey', { secret: fx.secret });
  const c = call('commitment', { secret: fx.secret, electionId: fx.election_id });
  const n = call('nullifier', { secret: fx.secret, electionId: fx.election_id });
  const leaf = call('eligibilityLeaf', { secret: fx.secret, electionId: fx.election_id });
  for (const d of [k, c, n, leaf]) assert.equal(d.length, 32);
  assert.notDeepEqual(c, n);
  assert.deepEqual(n, call('nullifier', { secret: fx.secret, electionId: fx.election_id }));
  assert.match(call('version'), /^\d+\.\d+\.\d+/);
  assert.throws(() => call('commitment', { secret: fx.secret.slice(1), electionId: fx.election_id }), /32 bytes/);
});

test('permit proof: prove, verify, reject a wrong statement', () => {
  const { commitment, proof } = call('provePermit', permitArgs);
  assert.deepEqual(commitment, call('commitment', { secret: fx.secret, electionId: fx.election_id }));
  const v = { proof, eligibilityRoot: fx.eligibility_root, electionId: fx.election_id, commitment, depth: fx.depth };
  assert.equal(call('verifyPermit', v), true);
  const other = call('commitment', { secret: new Uint8Array(32).fill(9), electionId: fx.election_id });
  assert.throws(() => call('verifyPermit', { ...v, commitment: other }));
  assert.throws(() => call('verifyPermit', { ...v, eligibilityRoot: fx.voting_root }));
  assert.throws(() => call('verifyPermit', { ...v, depth: fx.depth + 1 }));
});

test('permit refused against a root signed by another key', () => {
  assert.throws(() => call('provePermit', { ...permitArgs, edevletKey: fx.rogue_key }), /refused: bad signature/);
  // The admin's voting root is not an eligibility root (domain separation).
  assert.throws(() => call('provePermit', { ...permitArgs, signedEligibilityRoot: fx.signed_voting_root, edevletKey: fx.admin_key }));
  // A path of another depth.
  assert.throws(() => call('provePermit', { ...permitArgs, siblings: fx.eligibility_siblings.slice(32) }), /refused: path depth/);
});

test('ballot proof: prove, verify, reject wrong statements and tampering', () => {
  const vote = 2;
  const { nullifier, proof } = call('proveBallot', ballotArgs(vote));
  assert.deepEqual(nullifier, call('nullifier', { secret: fx.secret, electionId: fx.election_id }));
  const v = {
    proof, votingRoot: fx.voting_root, electionId: fx.election_id, nullifier, vote, depth: fx.depth, choices: fx.choices,
  };
  assert.equal(call('verifyBallot', v), true);
  for (const other of [0, 1, 3]) assert.throws(() => call('verifyBallot', { ...v, vote: other }), `vote ${other}`);
  assert.throws(() => call('verifyBallot', { ...v, vote: fx.choices }));
  assert.throws(() => call('verifyBallot', { ...v, votingRoot: fx.eligibility_root }));
  const wrongId = Uint8Array.from(fx.election_id);
  wrongId[0] ^= 1;
  assert.throws(() => call('verifyBallot', { ...v, electionId: wrongId }));
  const wrongNf = Uint8Array.from(nullifier);
  wrongNf[3] ^= 1;
  assert.throws(() => call('verifyBallot', { ...v, nullifier: wrongNf }));
  const bad = Uint8Array.from(proof);
  bad[Math.floor(bad.length / 2)] ^= 1;
  assert.throws(() => call('verifyBallot', { ...v, proof: bad }));
  assert.throws(() => call('verifyBallot', { ...v, proof: new Uint8Array(600 * 1024) }), /too large/);
});

test('ballot refused outside the choices or against an unsigned root', () => {
  assert.throws(() => call('proveBallot', ballotArgs(fx.choices)));
  assert.throws(() => call('proveBallot', { ...ballotArgs(0), adminKey: fx.edevlet_key }), /refused: bad signature/);
  const tampered = Uint8Array.from(fx.signed_voting_root);
  tampered[40] ^= 1;
  assert.throws(() => call('proveBallot', { ...ballotArgs(0), signedVotingRoot: tampered }));
});

test('handler never throws and rejects unknown operations', () => {
  assert.deepEqual(handle(wasm, { id: 1, op: 'nope' }), { id: 1, ok: false, error: 'unknown operation: nope' });
  assert.equal(handle(wasm, { id: 2, op: 'proveBallot', args: {} }).ok, false);
  assert.ok(operations.includes('proveBallot') && operations.includes('verifyReceipt'));
});

test('client round trip through a worker-like channel', async () => {
  // A stand-in for a Web Worker: same message contract, handled in-process.
  const worker = {
    postMessage(msg) {
      queueMicrotask(() => this.onmessage({ data: handle(wasm, msg) }));
    },
    terminate() {},
  };
  const prover = createProver(worker);
  const { nullifier, proof } = await prover.call('proveBallot', ballotArgs(1));
  assert.equal(
    await prover.call('verifyBallot', {
      proof, votingRoot: fx.voting_root, electionId: fx.election_id, nullifier, vote: 1, depth: fx.depth, choices: fx.choices,
    }),
    true,
  );
  await assert.rejects(prover.call('proveBallot', ballotArgs(99)));
});
