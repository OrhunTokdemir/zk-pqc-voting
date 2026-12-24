// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The writer's notes for the panel's live view, without a database: which uploads are noted, that a pause of Turbo is
// one note and always ends with one, and that a note that cannot be written stops nothing. The rows themselves are
// checked on PostgreSQL in arlocal.integration.test.mjs.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { EVENTS, Notes } from '../src/progress.mjs';

/** A pool whose one item is of `kind`, `total` of them in all; `rows` collects what is noted, `state.done` moves on. */
function fakePool(kind, total) {
  const rows = [];
  const state = { done: 0, broken: false };
  return {
    rows,
    state,
    async query(sql, values) {
      if (state.broken) throw new Error('connection lost');
      if (sql.includes('SELECT')) return { rows: [{ election_id: Buffer.alloc(28), kind, done: state.done, total }] };
      const [, event, item, done, of] = values;
      rows.push(done === null ? [event, item] : [event, item, done, of]);
      return { rows: [] };
    },
  };
}
/** Uploads the next item of `pool`'s election and waits for its note. */
async function next(notes, pool) {
  pool.state.done += 1;
  notes.uploaded(1);
  await notes.settled();
}

test('the words are those of the services\' list', () => {
  const source = readFileSync(new URL('../../../crates/db/src/progress.rs', import.meta.url), 'utf8');
  const words = [...source.matchAll(/pub const [A-Z_]+: &str = "([a-z_]+)";/g)].map((m) => m[1]);
  assert.ok(words.length >= 15);
  assert.deepEqual(EVENTS.filter((e) => !words.includes(e)), []);
  assert.ok(source.includes('Self::Arweave => "arweave"'));
});

test('of many ballot proofs the first of a run, about every tenth part and the last are noted', async () => {
  const pool = fakePool('ballot-proof', 44);
  const notes = new Notes(pool);
  while (pool.state.done < 44) await next(notes, pool);
  assert.deepEqual(pool.rows.map((r) => r[2]), [1, 5, 10, 15, 20, 25, 30, 35, 40, 44]);
  assert.deepEqual(pool.rows.at(-1), ['uploaded', 'ballot-proof', 44, 44]);

  const single = fakePool('voting-tree', 1);
  await next(new Notes(single), single);
  assert.deepEqual(single.rows, [['uploaded', 'voting-tree']]);
});

test('a silence is one note, and the next upload is always noted, so that it does not seem to go on', async () => {
  const pool = fakePool('ballot-proof', 1_000);
  const notes = new Notes(pool);
  await next(notes, pool);
  for (let tries = 0; tries < 3; tries++) notes.silent(1);
  await next(notes, pool);
  await next(notes, pool);
  notes.silent(1);
  notes.failed(1, false);
  notes.silent(1);
  notes.failed(1, true);
  await next(notes, pool);
  notes.atLimit(1);
  await next(notes, pool);
  assert.deepEqual(pool.rows.map(([event, , done]) => (done ? `${event} ${done}` : event)), [
    'uploaded 1', 'silent', 'uploaded 2', 'silent', 'retry', 'silent', 'failed', 'uploaded 4', 'at_limit', 'uploaded 5',
  ]);
});

test('a note that cannot be written is lost, and the next one is written', async () => {
  const pool = fakePool('manifest', 1);
  const notes = new Notes(pool);
  pool.state.broken = true;
  notes.uploaded(1);
  notes.failed(1, true);
  await notes.settled();
  pool.state.broken = false;
  notes.silent(1);
  await notes.settled();
  assert.deepEqual(pool.rows, [['silent', 'manifest']]);
});
