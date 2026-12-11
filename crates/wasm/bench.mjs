// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Median prove and verify times of both voter proofs in the wasm build, in Node (docs/METRICS.md).
// Needs `make wasm-test` first (packages and fixture): `node crates/wasm/bench.mjs [runs]`.

import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
const pkg = new URL('../../target/wasm-pkg', import.meta.url).pathname;
const wasm = createRequire(import.meta.url)(`${pkg}/node/zk_pqc_voting_wasm.js`);
const raw = JSON.parse(readFileSync(`${pkg}/fixture.json`, 'utf8'));
const fx = Object.fromEntries(Object.entries(raw).map(([k, v]) => [k, typeof v === 'string' && /^[0-9a-f]+$/.test(v) ? Uint8Array.from(Buffer.from(v, 'hex')) : v]));
const med = (a) => a.sort((x, y) => x - y)[a.length >> 1];
const runs = Number(process.argv[2] ?? 11);
const t = { pp: [], vp: [], pb: [], vb: [] };
let sizes;
for (let i = 0; i < runs; i++) {
  let s = performance.now();
  const p = wasm.prove_permit(fx.signed_eligibility_root, fx.edevlet_key, fx.secret, fx.eligibility_siblings, fx.eligibility_index);
  t.pp.push(performance.now() - s);
  s = performance.now();
  wasm.verify_permit(p.proof, fx.eligibility_root, fx.election_id, p.commitment, fx.depth);
  t.vp.push(performance.now() - s);
  s = performance.now();
  const b = wasm.prove_ballot(fx.signed_voting_root, fx.admin_key, fx.secret, fx.voting_siblings, fx.voting_index, 1, fx.choices);
  t.pb.push(performance.now() - s);
  s = performance.now();
  wasm.verify_ballot(b.proof, fx.voting_root, fx.election_id, b.nullifier, 1, fx.depth, fx.choices);
  t.vb.push(performance.now() - s);
  sizes = [p.proof.length, b.proof.length];
}
console.log(`node ${process.version}: permit prove ${med(t.pp).toFixed(0)} ms, verify ${med(t.vp).toFixed(1)} ms; ballot prove ${med(t.pb).toFixed(0)} ms, verify ${med(t.vb).toFixed(1)} ms; sizes ${sizes}`);
