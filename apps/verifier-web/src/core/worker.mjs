// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The Web Worker that verifies one election: crates/verify-wasm over net.mjs. The page ends it and starts a
// new one for the next election, so nothing of one election's records stays for the next. Requests and
// answers as crates/wasm/js/client.mjs expects them; the steps of a check are events without an id.

import init, { fingerprint, Verifier } from './zk_pqc_voting_verify_wasm.js';
import { parseConfig } from './config.mjs';
import { failure } from './errors.mjs';
import { createNet } from './net.mjs';

const started = (async () => {
  const response = await fetch('./verifier-config.json', { cache: 'no-store', credentials: 'omit' });
  if (!response.ok) throw failure('bad_config');
  const config = parseConfig(await response.json().catch(() => null));
  await init();
  return config;
})();
started.catch(() => {}); // reported by the first call

const onEvent = (text) => self.postMessage(JSON.parse(text));
let verifier = null;
const opened = () => {
  if (!verifier) throw failure('no_election');
  return verifier;
};

const OPS = {
  /** What the page shows before any election: whose key it trusts and where it reads. */
  async settings() {
    const { adminKey, gateway, node, recountBytes } = await started;
    return { fingerprint: fingerprint(adminKey), gateway, node: node && new URL(node).origin, rpc: node, recountBytes };
  },
  async open({ election }) {
    const config = await started;
    verifier = await Verifier.open(config.adminKey, election, createNet(config), onEvent);
    return JSON.parse(verifier.report());
  },
  /** Looked up in the downloaded list: nothing is sent. */
  own: ({ nullifier }) => JSON.parse(opened().own(nullifier)),
  /** A receipt file's bytes, read by the page; nothing is sent. */
  receipt: ({ file }) => JSON.parse(opened().ownReceipt(new Uint8Array(file))),
  async recount() {
    await opened().recount(onEvent);
    return JSON.parse(verifier.report());
  },
};

self.onmessage = async ({ data }) => {
  const { id, op, args } = data ?? {};
  try {
    // `Object.hasOwn`: a name such as `constructor` is not an operation.
    if (!Object.hasOwn(OPS, op ?? '')) throw failure('unknown');
    self.postMessage({ id, ok: true, result: await OPS[op](args ?? {}) });
  } catch (e) {
    self.postMessage({ id, ok: false, error: e instanceof Error ? e.message : 'unknown' });
  }
};
