// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Page-side client of a worker that answers `{ id, op, args }` with `{ id, ok, result | error }`: one
// promise per request. Messages without an id are events (progress) and go to `onEvent`.
//
//   const client = createClient(new Worker(url, { type: 'module' }), { onEvent: (e) => { ... } });
//   await client.call('verifyBallot', { ... });

export function createClient(worker, { onEvent = () => {} } = {}) {
  let next = 0;
  let closed = null;
  const pending = new Map();
  // A worker that failed or was ended answers nothing more: every waiting and every later call rejects.
  const close = (reason) => {
    closed ??= reason;
    for (const p of pending.values()) p.reject(new Error(closed));
    pending.clear();
  };
  worker.onmessage = ({ data }) => {
    if (data?.id === undefined) {
      onEvent(data);
      return;
    }
    const p = pending.get(data.id);
    if (!p) return;
    pending.delete(data.id);
    if (data.ok) p.resolve(data.result);
    else p.reject(new Error(data.error));
  };
  worker.onerror = () => close('worker_failed');
  return {
    call(op, args = {}) {
      if (closed !== null) return Promise.reject(new Error(closed));
      const id = next++;
      return new Promise((resolve, reject) => {
        pending.set(id, { resolve, reject });
        worker.postMessage({ id, op, args });
      });
    },
    /** Ends the worker with everything in its memory. */
    terminate() {
      worker.terminate();
      close('worker_ended');
    },
  };
}
