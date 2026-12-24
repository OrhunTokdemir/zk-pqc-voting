// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The page's side of the worker: requests and answers are matched, and locking (by hand or after idle
// time) ends the worker, so that the decrypted state does not outlive it.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createClient } from '../../../crates/wasm/js/client.mjs';
import { createSession } from '../src/core/session.mjs';

/** A stand-in for a Web Worker that answers with `reply(message)` (a promise may take its time). */
function fakeWorker(reply) {
  return {
    ended: false,
    async postMessage(message) {
      const answer = await reply(message);
      if (answer && !this.ended) this.onmessage({ data: answer });
    },
    terminate() {
      this.ended = true;
    },
  };
}

test('answers reach their own request, errors reject, events go to the listener', async () => {
  const events = [];
  const worker = fakeWorker(({ id, op }) =>
    op === 'bad' ? { id, ok: false, error: 'wrong_pin' } : { id, ok: true, result: op });
  const client = createClient(worker, { onEvent: (e) => events.push(e) });
  assert.deepEqual(await Promise.all([client.call('a'), client.call('b')]), ['a', 'b']);
  await assert.rejects(client.call('bad'), { message: 'wrong_pin' });
  worker.onmessage({ data: { election: 'e1', step: 'ballot' } });
  worker.onmessage({ data: { id: 999, ok: true, result: 'nobody asked' } });
  assert.deepEqual(events, [{ election: 'e1', step: 'ballot' }]);
});

test('an ended or failed worker rejects waiting and later calls', async () => {
  for (const [end, code] of [
    [(client) => client.terminate(), 'worker_ended'],
    [(_client, worker) => worker.onerror({}), 'worker_failed'],
  ]) {
    const worker = fakeWorker(() => null);
    const client = createClient(worker);
    const waiting = client.call('a');
    end(client, worker);
    await assert.rejects(waiting, { message: code });
    await assert.rejects(client.call('b'), { message: code });
  }
});

test('locking ends the worker and starts a new one; idle time locks, a running operation does not', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const workers = [];
  let finish;
  const connect = () => {
    const worker = fakeWorker(({ id, op }) =>
      op === 'slow' ? new Promise((r) => (finish = () => r({ id, ok: true }))) : { id, ok: true });
    workers.push(worker);
    return createClient(worker);
  };
  let locked = 0;
  const session = createSession({ connect, onLock: () => locked++, idleMs: 1_000 });
  await session.call('status');
  t.mock.timers.tick(999);
  session.touch();
  t.mock.timers.tick(999);
  assert.equal(locked, 0);
  t.mock.timers.tick(1);
  assert.deepEqual([locked, workers.length, workers[0].ended], [1, 2, true]);

  const slow = session.call('slow');
  t.mock.timers.tick(5_000);
  assert.equal(locked, 1);
  finish();
  await slow;
  t.mock.timers.tick(1_000);
  assert.equal(locked, 2);

  session.lock();
  assert.deepEqual([locked, workers.length, workers[2].ended], [2, 4, true]);
});

test('what the page asks by itself does not keep the device unlocked, and the lock does not wait for it', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const connect = () => createClient(fakeWorker(({ id, op }) => (op === 'slow' ? null : { id, ok: true, result: op })));
  let locked = 0;
  const session = createSession({ connect, onLock: () => locked++, idleMs: 1_000 });
  await session.call('status');
  t.mock.timers.tick(900);
  assert.equal(await session.ask('elections'), 'elections');
  // Still open when the time is over: the question ends with the worker.
  const open = assert.rejects(session.ask('slow'), { message: 'worker_ended' });
  t.mock.timers.tick(100);
  assert.equal(locked, 1);
  await open;
});
