// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Prover Web Worker (module worker). Proving takes ~0.5 s single-threaded, so it never runs on the
// page's main thread. Load with `new Worker(new URL('./worker.mjs', import.meta.url), { type: 'module' })`
// next to the `wasm-bindgen --target web` output (`zk_pqc_voting_wasm.js`). Requests are answered in
// order; the secret seed only ever travels page → worker inside a request.

/* global self */
import init, * as wasm from './zk_pqc_voting_wasm.js';
import { handle, transferables } from './handler.mjs';

const ready = init();

self.onmessage = async (event) => {
  try {
    await ready;
  } catch (e) {
    self.postMessage({ id: event.data?.id, ok: false, error: `wasm failed to load: ${e}` });
    return;
  }
  const reply = handle(wasm, event.data);
  self.postMessage(reply, reply.ok ? transferables(reply.result) : []);
};
