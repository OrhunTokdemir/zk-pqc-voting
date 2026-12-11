// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Page-side client of the prover worker: one promise per request.
//
//   const prover = createProver(new Worker(new URL('./worker.mjs', import.meta.url), { type: 'module' }));
//   const { nullifier, proof } = await prover.call('proveBallot', { ... });

export function createProver(worker) {
  let next = 0;
  const pending = new Map();
  worker.onmessage = ({ data }) => {
    const p = pending.get(data?.id);
    if (!p) return;
    pending.delete(data.id);
    if (data.ok) p.resolve(data.result);
    else p.reject(new Error(data.error));
  };
  worker.onerror = (e) => {
    for (const p of pending.values()) p.reject(new Error(`prover worker failed: ${e.message ?? e}`));
    pending.clear();
  };
  return {
    call(op, args = {}) {
      const id = next++;
      return new Promise((resolve, reject) => {
        pending.set(id, { resolve, reject });
        worker.postMessage({ id, op, args });
      });
    },
    terminate() {
      worker.terminate();
      for (const p of pending.values()) p.reject(new Error('prover worker terminated'));
      pending.clear();
    },
  };
}
