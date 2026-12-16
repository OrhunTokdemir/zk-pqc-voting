// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Message handler of the voter's worker: `{ id, op, args: [...] }` runs the flow's operation `op` and
// answers `{ id, ok, result }` or `{ id, ok: false, error: <code> }`. Free of worker globals, so that Node
// tests can drive it.

import { codeOf } from './errors.mjs';

/** Run one request. Never throws; an error is reduced to its fixed code. */
export async function handle(flow, message) {
  const { id, op, args = [] } = message ?? {};
  try {
    // Only the flow's own functions: not `constructor` or anything else every object has.
    if (!Object.hasOwn(flow, op ?? '') || !Array.isArray(args)) throw new Error('unknown_operation');
    return { id, ok: true, result: await flow[op](...args) };
  } catch (e) {
    return { id, ok: false, error: codeOf(e) };
  }
}
