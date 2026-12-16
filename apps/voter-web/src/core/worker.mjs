// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The voter's Web Worker (module worker): the wasm core with the secret, the network and the storage. The
// page talks to it in messages (handler.mjs) and never gets the secret; only the recovery words cross,
// when the voter asks to see them.
//
// It runs from static files next to each other (apps/voter-web/scripts/build-core.mjs): the wasm package,
// these modules and `voter-config.json`.

import init, * as core from './zk_pqc_voting_wasm.js';
import { parseConfig } from './config.mjs';
import { codeOf, failure } from './errors.mjs';
import { createFlow } from './flow.mjs';
import { handle } from './handler.mjs';
import { createNet } from './net.mjs';
import { openStore } from './store.mjs';

/** How long a new worker waits for the one before it to end (a locked page starts a new worker). */
const TAB_LOCK_MS = 2_000;

/**
 * One worker at a time for this browser: two tabs would overwrite each other's record. The lock is held
 * until the worker ends.
 */
function onlyTab() {
  return new Promise((resolve, reject) => {
    navigator.locks
      .request('zk-pqc-voting-device', { signal: AbortSignal.timeout(TAB_LOCK_MS) }, () => {
        resolve();
        return new Promise(() => {});
      })
      .catch(() => reject(failure('another_tab')));
  });
}

async function loadConfig() {
  try {
    const response = await fetch(new URL('./voter-config.json', import.meta.url), { credentials: 'omit' });
    return parseConfig(await response.json());
  } catch {
    throw failure('bad_config');
  }
}

async function start() {
  await onlyTab();
  const [config] = await Promise.all([loadConfig(), init()]);
  return createFlow({
    core,
    voter: new core.Voter(config.adminKey, config.edevletKey),
    net: createNet(config.services),
    store: await openStore(),
    maxDelayMs: config.maxDelayMs,
    verifier: config.verifier,
    onProgress: (event) => self.postMessage(event),
  });
}

const ready = start();
// Reported with the first request; without this line the browser would also log an unhandled rejection.
ready.catch(() => {});

self.onmessage = async ({ data }) => {
  try {
    self.postMessage(await handle(await ready, data));
  } catch (e) {
    self.postMessage({ id: data?.id, ok: false, error: codeOf(e) });
  }
};
