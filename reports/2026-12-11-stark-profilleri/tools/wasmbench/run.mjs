// SPDX-License-Identifier: MIT OR Apache-2.0
// Measurement only (B6); not product code. node run.mjs <module.wasm> <depth> <runs>
// Reports every proof; the first is the cold one (V8 may still run baseline Liftoff code).
import { readFileSync } from 'node:fs';
import { performance } from 'node:perf_hooks';

const [path, depthArg, runsArg] = process.argv.slice(2);
const depth = Number(depthArg);
const runs = Number(runsArg ?? 5);
let memory;
let peakRss = 0;
const rss = () => { peakRss = Math.max(peakRss, process.memoryUsage().rss); };
const env = {
  js_fill_random(ptr, len) {
    for (let off = 0; off < len; off += 65536) {
      crypto.getRandomValues(new Uint8Array(memory.buffer, ptr + off, Math.min(65536, len - off)));
    }
  },
};
const module = await WebAssembly.compile(readFileSync(path));
const imports = WebAssembly.Module.imports(module);
const unknown = imports.filter((i) => !(i.module === 'env' && i.name in env));
if (unknown.length) throw new Error(`unexpected imports: ${JSON.stringify(unknown)}`);
const instance = await WebAssembly.instantiate(module, { env });
const x = instance.exports;
memory = x.memory;
const t0 = performance.now();
const n = x.setup(depth);
const setupMs = performance.now() - t0;
rss();
const prove = [], verify = [], size = [];
const step = Math.max(1, Math.floor(n / runs));
const median = (a) => { const b = [...a].sort((u, v) => u - v); return b[Math.floor(b.length / 2)]; };
for (let k = 0; k < runs; k += 1) {
  let t = performance.now();
  size.push(x.prove(k * step));
  prove.push(+(performance.now() - t).toFixed(1));
  rss();
  t = performance.now();
  if (x.verify() !== 1) throw new Error('ballot rejected');
  verify.push(+(performance.now() - t).toFixed(1));
  rss();
}
console.log(JSON.stringify({
  kind: 'wasm-ballot', ext: x.ext_degree(), queries: x.queries(), depth, setup_ms: +setupMs.toFixed(1),
  prove_ms: prove, verify_ms: verify, first_prove_ms: prove[0], warm_prove_median_ms: median(prove.slice(-5)),
  warm_verify_median_ms: median(verify.slice(-5)), size_bytes: size,
  linear_memory_bytes: memory.buffer.byteLength, peak_rss_bytes: peakRss, node: process.version,
}));
