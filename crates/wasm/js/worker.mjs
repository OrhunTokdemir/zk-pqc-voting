// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Verification Web Worker (module worker) over the public checks in handler.mjs. Load it with
// `new Worker(url, { type: 'module' })` next to the `wasm-bindgen --target web` output
// (`zk_pqc_voting_wasm.js`). Requests are answered in order.

/* global self */
import init, * as wasm from './zk_pqc_voting_wasm.js';
import { handle } from './handler.mjs';

const ready = init();

self.onmessage = async (event) => {
  try {
    await ready;
  } catch (e) {
    self.postMessage({ id: event.data?.id, ok: false, error: `wasm failed to load: ${e}` });
    return;
  }
  self.postMessage(handle(wasm, event.data));
};
