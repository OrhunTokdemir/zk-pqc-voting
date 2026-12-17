// SPDX-License-Identifier: MIT OR Apache-2.0
//
// One verification at a time, each in a worker of its own: a new election ends the previous worker, so
// nothing of one election's records (or of a voter's receipt) stays in memory for the next.

import { createClient } from '../../../../crates/wasm/js/client.mjs';
import { takeLink } from '../core/link.mjs';

/** Starts a worker; `onEvent` gets the steps of its checks. */
export function startWorker(onEvent) {
  return createClient(new Worker('/verifier/worker.mjs', { type: 'module' }), { onEvent });
}

// React may run an effect twice in development; the address's fragment is read and removed only once.
let taken;
/** The link the page was opened with, if any: read once, then gone from the address bar and the history. */
export function linkOnce() {
  taken ??= takeLink(window) ?? false;
  return taken || null;
}
