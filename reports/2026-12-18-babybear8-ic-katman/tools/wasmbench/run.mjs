// SPDX-License-Identifier: MIT OR Apache-2.0
// Measurement only (phase 11b); not product code. node run.mjs <module.wasm> <runs>
// For each layer: one cold proof (not counted), then <runs> proofs; medians of prove and verify (decode + verify).
import { readFileSync } from 'node:fs';
import { performance } from 'node:perf_hooks';

const [path, runsArg] = process.argv.slice(2);
const runs = Number(runsArg ?? 7);
let memory;
const env = {
  js_fill_random(ptr, len) {
    for (let off = 0; off < len; off += 65536) {
      crypto.getRandomValues(new Uint8Array(memory.buffer, ptr + off, Math.min(65536, len - off)));
    }
  },
};
const module = await WebAssembly.compile(readFileSync(path));
const unknown = WebAssembly.Module.imports(module).filter((i) => !(i.module === 'env' && i.name in env));
if (unknown.length) throw new Error(`unexpected imports: ${JSON.stringify(unknown)}`);
const instance = await WebAssembly.instantiate(module, { env });
const x = instance.exports;
memory = x.memory;
const median = (a) => { const b = [...a].sort((u, v) => u - v); return b[Math.floor(b.length / 2)]; };
const names = ['babybear4', 'babybear8-poseidon2', 'babybear8-sha256', 'babybear8-blake3'];
for (let layer = 0; layer < names.length; layer += 1) {
  x.prove(layer); // cold: V8 may still run baseline code
  if (x.verify() !== 1) throw new Error(`${names[layer]}: proof rejected`);
  const prove = [], verify = [];
  let size = 0;
  for (let k = 0; k < runs; k += 1) {
    let t = performance.now();
    size = x.prove(layer);
    prove.push(performance.now() - t);
    t = performance.now();
    if (x.verify() !== 1) throw new Error(`${names[layer]}: proof rejected`);
    verify.push(performance.now() - t);
  }
  console.log(JSON.stringify({
    kind: 'wasm-ballot', profile: names[layer], depth: 10, runs,
    prove_ms: +median(prove).toFixed(1), verify_ms: +median(verify).toFixed(1), size_bytes: size,
    linear_memory_bytes: memory.buffer.byteLength, node: process.version,
  }));
}
