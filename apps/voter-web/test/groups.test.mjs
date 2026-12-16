// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The headings and dates of both election lists (src/core/groups.mjs): what a voter is told must follow the
// schedule, not only the server's phase.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { grouped, groupOf, nextDate, preparation } from '../src/core/groups.mjs';

const schedule = { registration_cutoff: 100, preparation_start: 200, preparation_end: 300, voting_start: 400, voting_end: 500 };
const at = (phase, now) => {
  const election = { phase, schedule };
  return [groupOf(election, now), nextDate(election, now)?.key];
};

test('an election stands under the heading of what can be done now', () => {
  assert.deepEqual(at('registration', 50), ['upcoming', 'registration_cutoff']);
  assert.equal(at('registration', 250)[0], 'upcoming');
  // Between the cutoff and the start the server already says "preparation", but nobody can prepare.
  assert.deepEqual(at('preparation', 150), ['upcoming', 'preparation_start']);
  assert.deepEqual(at('preparation', 200), ['open', 'preparation_end']);
  assert.deepEqual(at('preparation', 300), ['open', 'voting_start']);
  // The voting waits for the administration's signature: no time lies ahead.
  assert.deepEqual(at('preparation', 450), ['open', undefined]);
  assert.deepEqual(at('voting', 450), ['open', 'voting_end']);
  assert.deepEqual(at('counting', 600), ['finished', undefined]);
  assert.deepEqual(at('final', 600), ['finished', undefined]);
});

test('the preparation runs from its start to just before its end', () => {
  assert.deepEqual([199, 200, 299, 300].map((now) => preparation(schedule, now)), ['before', 'running', 'running', 'over']);
});

test('the headings keep their order, the elections theirs, and empty headings are left out', () => {
  const e = (id, phase) => ({ id, phase, schedule });
  const all = [e(1, 'final'), e(2, 'voting'), e(3, 'counting'), e(4, 'voting')];
  assert.deepEqual(grouped(all, 450).map(([g, es]) => [g, es.map((x) => x.id)]), [['open', [2, 4]], ['finished', [1, 3]]]);
  assert.deepEqual(grouped([], 450), []);
});
