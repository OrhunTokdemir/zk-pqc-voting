// SPDX-License-Identifier: MIT OR Apache-2.0
// Measurement only (phase 11b, PR 5): the harness inside a Web Worker, where the voter application proves.
// Message in: { url, runs }; out: { results } or { error }.
/* global self */ // a Web Worker's global scope
import { measure } from './bench.mjs';

self.onmessage = async ({ data }) => {
  try {
    const module = await WebAssembly.compileStreaming(fetch(data.url));
    self.postMessage({ results: await measure(module, data.runs) });
  } catch (e) {
    self.postMessage({ error: String(e) });
  }
};
