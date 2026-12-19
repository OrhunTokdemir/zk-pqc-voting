// SPDX-License-Identifier: MIT OR Apache-2.0
// Measurement only (phase 11b, PR 5); not product code. The timing loop, shared by Node (node.mjs) and the
// browsers' Web Worker (worker.mjs): for each proof kind a fresh instance of the module (so that its linear memory
// is that kind's own peak: wasm memory only grows), one cold proof that is not counted (V8 and SpiderMonkey may
// still run baseline code), then `runs` proofs, each verified. Returns one result object per kind.

export const KINDS = ['babybear4-ballot', 'babybear4-permit', 'babybear8-ballot', 'babybear8-permit'];

const median = (a) => [...a].sort((u, v) => u - v)[a.length >> 1];

/** Measures every kind with the compiled `module` (a WebAssembly.Module). */
export async function measure(module, runs) {
  const results = [];
  for (let kind = 0; kind < KINDS.length; kind += 1) {
    let memory;
    const env = {
      // getrandom's custom backend: the host's randomness, at most 64 KiB per call (the Web Crypto limit).
      js_fill_random(ptr, len) {
        for (let off = 0; off < len; off += 65536) {
          crypto.getRandomValues(new Uint8Array(memory.buffer, ptr + off, Math.min(65536, len - off)));
        }
      },
    };
    const unknown = WebAssembly.Module.imports(module).filter((i) => !(i.module === 'env' && i.name in env));
    if (unknown.length) throw new Error(`unexpected imports: ${JSON.stringify(unknown)}`);
    const x = (await WebAssembly.instantiate(module, { env })).exports;
    memory = x.memory;
    x.prove(kind); // cold, not counted
    if (x.verify() !== 1) throw new Error(`${KINDS[kind]}: proof rejected`);
    const prove = [];
    const verify = [];
    const sizes = [];
    for (let k = 0; k < runs; k += 1) {
      let t = performance.now();
      sizes.push(x.prove(kind));
      prove.push(performance.now() - t);
      t = performance.now();
      if (x.verify() !== 1) throw new Error(`${KINDS[kind]}: proof rejected`);
      verify.push(performance.now() - t);
    }
    const [profile, proof] = KINDS[kind].split('-');
    results.push({
      profile,
      proof,
      depth: 10,
      runs,
      prove_ms: +median(prove).toFixed(1),
      verify_ms: +median(verify).toFixed(1),
      size_bytes_median: median(sizes),
      // The linear memory after the cold proof and every counted one: the peak this kind needed.
      linear_memory_mib: +(memory.buffer.byteLength / 2 ** 20).toFixed(1),
    });
  }
  return results;
}
