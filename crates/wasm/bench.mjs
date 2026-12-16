// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Median times of the voter's heavy steps in the wasm build, in Node (docs/METRICS.md): both proofs, their
// verification, and the PIN's Argon2id. The same steps in real browsers: apps/voter-web (browser tests).
// Needs `make wasm-test` first (packages and fixture): `node crates/wasm/bench.mjs [runs]`.

import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';

const pkg = new URL('../../target/wasm-pkg', import.meta.url).pathname;
const wasm = createRequire(import.meta.url)(`${pkg}/node/zk_pqc_voting_wasm.js`);
const fx = JSON.parse(readFileSync(`${pkg}/fixture.json`, 'utf8'));
const hex = (h) => Uint8Array.from(Buffer.from(h, 'hex'));
const bytes = (text) => new TextEncoder().encode(text);
const median = (a) => a.sort((x, y) => x - y)[a.length >> 1];

const runs = Number(process.argv[2] ?? 11);
const times = {};
async function timed(name, run) {
  const start = performance.now();
  const result = await run();
  (times[name] ??= []).push(performance.now() - start);
  return result;
}

const s = fx.statement;
for (let i = 0; i < runs; i++) {
  // A new device each time: one device proves each step once.
  const voter = new wasm.Voter(fx.anchors.admin, fx.anchors.edevlet);
  voter.restore(fx.phrase, false);
  voter.acceptElections(200, bytes(fx.answers.elections));
  voter.acceptEligibilityTree(fx.election, 200, bytes(fx.answers.eligibility));
  voter.acceptVotingTree(fx.election, 200, bytes(fx.answers.voting_tree));
  await timed('permit prove', () => voter.provePermit(fx.election));
  await timed('ballot prove', () => voter.proveBallot(fx.election, 1));
  await timed('permit verify', () =>
    wasm.verify_permit(hex(s.permit_proof), hex(s.eligibility_root), hex(fx.election), hex(s.commitment), s.depth));
  await timed('ballot verify', () =>
    wasm.verify_ballot(hex(s.ballot_proof), hex(s.voting_root), hex(fx.election), hex(s.nullifier), s.vote, s.depth, s.choices));
  await timed('argon2id', () => wasm.pinKey('28461937'));
  voter.free();
}
console.log(`node ${process.version}, ${runs} runs, medians:`);
for (const [name, values] of Object.entries(times)) console.log(`  ${name}: ${median(values).toFixed(1)} ms`);
console.log(`  proof sizes: permit ${s.permit_proof.length / 2}, ballot ${s.ballot_proof.length / 2} bytes`);
