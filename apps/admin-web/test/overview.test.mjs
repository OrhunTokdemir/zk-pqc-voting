// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The home screen's warnings and dates, the search in the list, the pages of the audit log and one election's
// timeline, without a browser.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { ACTIONS, addNewest, addOlder, auditPath, timeline } from '../src/core/history.mjs';
import { alerts, matches, MOST_LISTED, NEAR, nextDates, passes, SHOWN } from '../src/core/overview.mjs';

const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');
const NOW = 1_800_000_000;
const HOUR = 3_600;
const ID = 'ab12cd34'.repeat(7);
/** An election whose five times lie the given hours from `NOW`. */
function election(phase, hours, rest = {}) {
  const [registration_cutoff, preparation_start, preparation_end, voting_start, voting_end] = hours.map((h) => NOW + h * HOUR);
  return {
    election_id: ID, name: 'Deneme', phase, preparation_end: null, gates: { voting_root: 'not_ready', result: 'not_ready' },
    schedule: { registration_cutoff, preparation_start, preparation_end, voting_start, voting_end }, ...rest,
  };
}
const keys = (given, now = NOW) => alerts(given, now).map((a) => a.key);

test('a warning appears when a time is near, when it has passed, and not before', () => {
  const draft = { election_id: ID, name: 'Taslak', schedule: election('registration', [30, 30, 40, 40, 50]).schedule };
  const cutoff = draft.schedule.registration_cutoff;
  assert.deepEqual(keys({ drafts: [draft] }), []);
  assert.deepEqual(keys({ drafts: [draft] }, cutoff - NEAR), ['draft_due']);
  // The voting server refuses a manifest from this second on.
  assert.deepEqual(keys({ drafts: [draft] }, cutoff), ['draft_late']);

  const open = election('registration', [30, 30, 40, 40, 50]);
  assert.deepEqual(keys({ elections: [open] }), []);
  assert.deepEqual(keys({ elections: [open] }, cutoff - 1), ['cutoff']);
  assert.deepEqual(keys({ elections: [open] }, cutoff), []);

  const root = election('preparation', [-9, -9, -1, 30, 40], { gates: { voting_root: 'waiting', result: 'not_ready' } });
  assert.deepEqual(keys({ elections: [root] }), []);
  assert.deepEqual(keys({ elections: [root] }, NOW + 7 * HOUR), ['root_due']);
  const [late] = alerts({ elections: [root] }, root.schedule.voting_start);
  assert.deepEqual([late.key, late.kind, late.go], ['root_late', 'danger', { at: 'election', id: ID }]);
  assert.deepEqual(keys({ elections: [{ ...root, gates: { ...root.gates, voting_root: 'signed' } }] }, NOW + 7 * HOUR), []);
});

test('a balance that is low or unknown is a warning, an unknown one only where it should be known', () => {
  const wallet = (chain, profile, balance, low = false) => ({ role: 'x', chain, profile, balance, low });
  assert.deepEqual(keys({ wallets: [wallet('ethereum', 'sepolia', '5'), wallet('solana', 'arlocal', null)] }), []);
  assert.deepEqual(keys({ wallets: [wallet('ethereum', 'anvil', null), wallet('solana', 'turbo-dev', null)] }), ['wallet_unread', 'wallet_unread']);
  assert.deepEqual(keys({ wallets: [wallet('solana', 'turbo-dev', null, true)] }), ['wallet_low']);
  assert.deepEqual(alerts({ jobs: [{}, {}] }, NOW), [{ key: 'jobs', kind: 'warning', count: 2, go: { at: 'jobs' } }]);
  assert.deepEqual(keys({ jobs: [] }), []);
  // A write that waits at its spending limit leads to its election, and is not counted as a failed job.
  const held = { kind: 'chain_write', election_id: ID, last_error: 'spending_limit' };
  assert.deepEqual(alerts({ jobs: [held] }, NOW), [{ key: 'spending', kind: 'warning', name: ID, go: { at: 'election', id: ID } }]);
  const named = alerts({ jobs: [held, {}], elections: [election('counting', [-9, -9, -8, -7, -6])] }, NOW);
  assert.deepEqual(named.map((a) => [a.key, a.name ?? a.count]), [['spending', 'Deneme'], ['jobs', 1]]);
  // Nothing loaded yet: nothing is claimed. And the worst stands first.
  assert.deepEqual(keys({}), []);
  const root = election('preparation', [-9, -9, -5, -1, 4], { gates: { voting_root: 'waiting', result: 'not_ready' } });
  assert.deepEqual(keys({ elections: [election('registration', [1, 1, 2, 2, 3]), root], jobs: [{}] }), ['root_late', 'jobs', 'cutoff']);
});

test('the next dates: one of each election, the earliest first, with an early end taken into account', () => {
  const all = [
    election('voting', [-9, -9, -5, -4, 6], { name: 'a' }),
    election('preparation', [-1, -1, 9, 10, 12], { name: 'b', preparation_end: NOW + HOUR }),
    election('final', [-9, -9, -8, -7, -6], { name: 'c' }),
    election('registration', [3, 3, 4, 5, 6], { name: 'd' }),
  ];
  const found = nextDates(all, NOW).map((d) => [d.name, d.key, (d.at - NOW) / HOUR]);
  assert.deepEqual(found, [['b', 'preparation_end', 1], ['d', 'registration_cutoff', 3], ['a', 'voting_end', 6]]);
  assert.equal(nextDates(all, NOW, 2).length, 2);
});

test('the search ignores capitals and Turkish marks; the filters sort by what an election waits for', () => {
  const own = { name: 'IŞIK Öğrenci Seçimi', election_id: ID };
  for (const typed of ['', '  ', 'öğrenci', 'OGRENCI', 'ışık', 'ISIK', 'isik öğr', ID, 'AB12CD']) assert.ok(matches(own, typed), typed);
  for (const typed of ['başka', 'öğrenci yok', 'ab12', 'cd34ab']) assert.ok(!matches(own, typed), typed);
  const shown = (e) => SHOWN.filter((s) => passes(e, s, NOW));
  const waits = election('counting', [-9, -9, -8, -7, -6], { gates: { voting_root: 'signed', result: 'waiting' } });
  assert.deepEqual(shown(waits), ['all', 'waiting', 'finished']);
  assert.deepEqual(shown(election('registration', [1, 1, 2, 2, 3])), ['all', 'upcoming']);
  assert.deepEqual(shown(election('voting', [-9, -9, -8, -7, 6])), ['all', 'open']);
  const most = read('../../../services/admin-api/src/elections.rs').match(/const MAX_LISTED: i64 = (\d+);/)[1];
  assert.equal(MOST_LISTED, Number(most));
});

test('the pages of the audit log join without a gap and without doubles', () => {
  const page = (from, to, more) => ({ entries: Array.from({ length: from - to + 1 }, (_, i) => ({ id: from - i })), more });
  const ids = ({ entries }) => entries.map((e) => e.id);
  let known = addNewest(null, page(6, 4, true));
  known = addOlder(known, page(3, 1, false));
  assert.deepEqual([ids(known), known.more], [[6, 5, 4, 3, 2, 1], false]);
  // The first page comes again with a new entry: the older ones stay, and so does what is known about them.
  known = addNewest(known, page(7, 5, true));
  assert.deepEqual([ids(known), known.more], [[7, 6, 5, 4, 3, 2, 1], false]);
  // So many new ones that the page does not reach the known ones: the list starts over.
  known = addNewest(known, page(20, 18, true));
  assert.deepEqual([ids(known), known.more], [[20, 19, 18], true]);
  // The first entries of an empty log.
  assert.deepEqual(addNewest({ entries: [], more: false }, page(2, 1, false)), page(2, 1, false));

  assert.equal(auditPath(), '/v1/admin/audit');
  assert.equal(auditPath({ election: '', action: '' }), '/v1/admin/audit');
  assert.equal(auditPath({ election: ID, action: 'login', before: 5 }), `/v1/admin/audit?election_id=${ID}&action=login&before=5`);
  const actions = [...read('../../../crates/db/src/audit.rs').matchAll(/Self::\w+ => "([a-z_]+)"/g)].map((m) => m[1]);
  assert.deepEqual(ACTIONS.toSorted(), actions.toSorted());
});

test('a timeline is the log of the election, then what the schedule in force still holds', () => {
  const e = election('preparation', [-2, -2, 5, 6, 7], { preparation_end: NOW + HOUR });
  const entries = [{ id: 9, at: NOW - 10, action: 'end_preparation' }, { id: 4, at: NOW - 2 * HOUR, action: 'phase_change' }];
  const shown = timeline(entries, e, NOW);
  assert.deepEqual(shown.map((x) => x.entry?.id ?? x.key), [4, 9, 'preparation_end', 'voting_start', 'voting_end']);
  assert.equal(shown[2].at, NOW + HOUR);
  assert.ok(shown.every((x, i) => i === 0 || shown[i - 1].at <= x.at));
});
