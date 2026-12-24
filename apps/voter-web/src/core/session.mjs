// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The page's side of the voter's worker: one function per operation, and locking. Locking ends the worker,
// so the decrypted state and the key are gone with its memory, and starts a new, locked one.

/** Locked after this long without `touch()` (docs/decisions.md, "Faz 9"). */
export const IDLE_MS = 10 * 60_000;

/**
 * @param connect  () => a client of a new worker: `createClient(new Worker('/voter/worker.mjs',
 *                 { type: 'module' }), { onEvent })` (crates/wasm/js/client.mjs)
 * @param onLock   called after an automatic lock
 */
export function createSession({ connect, onLock = () => {}, idleMs = IDLE_MS }) {
  let client = connect();
  let timer = null;
  let running = 0;

  function lock() {
    clearTimeout(timer);
    timer = null;
    client.terminate();
    client = connect();
  }

  /** The voter did something: the idle time starts again. */
  function touch() {
    clearTimeout(timer);
    timer = setTimeout(() => {
      // A proof, a request or a wait for a decision still runs: not idle yet.
      if (running > 0) {
        touch();
        return;
      }
      lock();
      onLock();
    }, idleMs);
  }

  async function call(op, ...args) {
    touch();
    running++;
    try {
      return await client.call(op, args);
    } finally {
      running--;
    }
  }

  /**
   * A question that the page asks by itself, without the voter. It is no use of the device: it does not keep it
   * unlocked, and the lock does not wait for it.
   */
  const ask = (op, ...args) => client.call(op, args);

  return Object.freeze({ call, ask, lock, touch });
}
