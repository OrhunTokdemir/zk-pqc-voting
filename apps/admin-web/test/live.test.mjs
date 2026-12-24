// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The live view of an election without a browser: which state every step has in every phase, how far the count, the
// uploads and the Ethereum write are from the services' notes, and that every note a service can write has a text.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { clock, events, liveSteps, NOTES, parts, secondsLeft, working } from '../src/core/live.mjs';
import en from '../messages/en.json' with { type: 'json' };
import tr from '../messages/tr.json' with { type: 'json' };

const read = (path) => readFileSync(new URL(`../../../${path}`, import.meta.url), 'utf8');
const ID = 'ab12cd34'.repeat(7);
const SCHEDULE = { registration_cutoff: 1_000, preparation_start: 1_500, preparation_end: 2_000, voting_start: 3_000, voting_end: 4_000 };
/** An election of eight voters; `uploaded` of its five ballot proofs are on Arweave. */
function election(phase, { root = 'signed', result = 'not_ready', uploaded = 5, items = [], layers = [0, 0], onEthereum = false, spending = null, wide = false } = {}) {
  return {
    phase, schedule: SCHEDULE, preparation_end: null, gates: { voting_root: root, result }, eligible: 8, spending,
    manifest: { election_id: ID, proof_profile: wide ? 'babybear8' : { babybear4: { group_size: 2 } } },
    commitments: { accepted: 6, pending: 0, rejected: {} }, ballots: { accepted: 5, pending: 0, rejected: {} },
    publication: { on_ethereum: onEthereum, items, ballot_proofs: { uploaded, total: 5 }, layer_proofs: { uploaded: layers[0], total: layers[1] } },
  };
}
/** Notes in the order they were written, `[at, step, event, done, total, item]`; the server sends the newest first. */
const notes = (...rows) => rows.map(([at, step, event, done = null, total = null, item = null], id) => ({ id, at, step, event, done, total, item })).reverse();
const steps = (e, written = [], now = 5_000, jobs = []) => Object.fromEntries(liveSteps(e, written, jobs, now).map(({ key, ...rest }) => [key, JSON.parse(JSON.stringify(rest))]));
const states = (...given) => Object.fromEntries(Object.entries(steps(...given)).map(([key, s]) => [key, s.state]));

test('before the closing the schedule says how far the election is', () => {
  const registration = steps(election('registration', { root: 'not_ready' }), [], 900);
  assert.deepEqual(registration.registration, { state: 'running', until: 1_000 });
  assert.deepEqual(registration.preparation, { state: 'waiting', until: 1_500 });
  assert.deepEqual(registration.voting, { state: 'waiting', until: 3_000 });

  const root = (now, gate = 'not_ready') => steps(election('preparation', { root: gate }), [], now);
  assert.deepEqual(root(1_200).preparation, { state: 'waiting', until: 1_500 });
  assert.deepEqual(root(1_600).preparation, { state: 'running', until: 2_000, done: 6, total: 8 });
  assert.deepEqual(root(1_600).voting_root, { state: 'waiting' });
  // Over, and the tree is not closed yet; then the signature is due before the voting starts.
  assert.deepEqual([root(2_010).preparation, root(2_010).voting_root], [{ state: 'done', done: 6, total: 8 }, { state: 'running', word: 'tree' }]);
  assert.deepEqual(root(2_100, 'waiting').voting_root, { state: 'yours', until: 3_000 });
  assert.deepEqual(root(2_100, 'signed').voting_root, { state: 'done' });

  const voting = steps(election('voting', { uploaded: 0 }), [], 3_500);
  assert.deepEqual(voting.voting, { state: 'running', until: 4_000, done: 5, total: 8 });
  // Nothing is claimed about what comes after the closing.
  assert.deepEqual(['proofs', 'groups', 'merge', 'result', 'ethereum', 'files', 'final'].map((k) => voting[k]), Array(7).fill({ state: 'waiting' }));
  // Without the voters' tree there is nothing to compare the numbers with.
  assert.deepEqual(steps({ ...election('voting'), eligible: null }, [], 3_500).voting, { state: 'running', until: 4_000 });
});

test('the uploads: how many are through, about how long the rest takes, and why they stand still', () => {
  const up = election('counting', { uploaded: 3 });
  assert.deepEqual(steps(up).proofs, { since: 4_000, state: 'running', word: 'arweave_uploaded', done: 3, total: 5 });
  assert.deepEqual(states(up).groups, 'waiting');
  // Two of five took 20 seconds, the last of them 5 seconds ago: the other three take 30, 5 of them are over.
  const going = notes([4_020, 'arweave', 'uploaded', 2, 5, 'ballot-proof']);
  assert.equal(steps(up, going, 4_025).proofs.left, 25);
  const silent = notes([4_020, 'arweave', 'uploaded', 2, 5, 'ballot-proof'], [4_050, 'arweave', 'silent', null, null, 'ballot-proof']);
  assert.deepEqual(steps(up, silent, 4_058).proofs, { since: 4_050, state: 'stuck', word: 'arweave_silent', done: 3, total: 5 });
  assert.equal(steps(up, notes([4_050, 'arweave', 'retry'])).proofs.word, 'arweave_retry');
  assert.equal(steps(up, notes([4_050, 'arweave', 'at_limit'])).proofs.state, 'yours');

  // A job that failed for good is on the list, whatever was uploaded after it; another election's is not.
  const job = (rest) => [{ id: 1, kind: 'arweave_upload', election_id: ID, ...rest }];
  assert.deepEqual(steps(up, going, 4_025, job()).proofs, { since: 4_000, state: 'failed', word: 'arweave_failed', done: 3, total: 5 });
  assert.equal(states(up, going, 4_025, job({ election_id: 'ff'.repeat(28) })).proofs, 'running');
  // Also one from before the closing.
  assert.equal(states(election('voting'), [], 3_500, job()).files, 'failed');
});

test('the count: the checks, every group, every merge, and an estimate that does not grow while it waits', () => {
  const e = election('counting');
  assert.deepEqual(steps(e).groups, { state: 'running', word: 'count_soon' });
  // Five groups and four merges: nine parts.
  const begun = [[4_100, 'count', 'started', 0, 9], [4_101, 'count', 'checking', 0, 9], [4_105, 'count', 'preparing', 0, 9]];
  assert.deepEqual(steps(e, notes(...begun), 4_110).groups, { state: 'running', word: 'count_preparing', since: 4_100, done: 0, total: 5 });
  const proving = [...begun, [4_130, 'count', 'proving', 0, 9], [4_190, 'count', 'group', 1, 9], [4_250, 'count', 'group', 2, 9]];
  const left = (now) => steps(e, notes(...proving), now).groups.left;
  assert.deepEqual(steps(e, notes(...proving), 4_250).groups, { state: 'running', word: 'count_group', since: 4_100, left: 180, done: 2, total: 5 });
  assert.deepEqual([left(4_260), left(4_310), left(4_430)], [170, 120, undefined]);
  assert.deepEqual(steps(e, notes(...proving), 4_250).merge, { state: 'waiting' });

  const merging = [...proving, [4_430, 'count', 'group', 5, 9], [4_431, 'count', 'merging', 5, 9], [4_471, 'count', 'merging', 6, 9]];
  const both = steps(e, notes(...merging), 4_480);
  assert.deepEqual(both.groups, { state: 'done', done: 5, total: 5 });
  assert.deepEqual(both.merge, { state: 'running', word: 'count_merging', since: 4_431, left: 111, done: 1, total: 4 });

  // An attempt that ended says so until the next one begins; the older attempt's numbers are forgotten then.
  const again = steps(e, notes(...merging, [4_500, 'count', 'retry']), 4_501).merge;
  assert.deepEqual([again.state, again.word, again.left], ['running', 'count_retry', undefined]);
  assert.deepEqual(steps(e, notes(...merging, [4_500, 'count', 'retry'], [4_501, 'count', 'started', 0, 9]), 4_501).groups, { state: 'running', word: 'count_started', since: 4_501, done: 0, total: 5 });
  const failed = steps(e, notes(...merging, [4_500, 'count', 'failed']), 4_600, [{ kind: 'aggregate', election_id: ID }]);
  assert.deepEqual([failed.groups.state, failed.merge.state, failed.merge.word], ['done', 'failed', 'count_failed']);

  const over = steps(election('counting', { result: 'waiting' }), notes(...merging, [4_600, 'count', 'finished', 9, 9]));
  assert.deepEqual([over.groups, over.merge, over.result], [{ state: 'done', done: 5, total: 5 }, { state: 'done', done: 4, total: 4 }, { state: 'yours' }]);
});

test('an election of one group has no merging, and a BabyBear⁸ election is verified again instead', () => {
  const one = steps(election('counting'), notes([4_100, 'count', 'started', 0, 1], [4_101, 'count', 'proving', 0, 1]), 4_110);
  assert.ok('groups' in one && !('merge' in one));
  const wide = steps(election('counting', { wide: true }), notes([4_100, 'count', 'started', 0, 44], [4_110, 'count', 'verified', 32, 44]), 4_111);
  assert.ok(!('groups' in wide) && !('merge' in wide));
  assert.deepEqual(wide.recount, { state: 'running', word: 'count_verified', since: 4_100, left: 3, done: 32, total: 44 });
});

test('Ethereum and the files after it: transactions, the limit, and the last uploads', () => {
  const signed = (rest) => election('counting', { result: 'signed', ...rest });
  const items = [{ kind: 'manifest', arweave_id: 'x' }, { kind: 'ballot-list', arweave_id: 'y' }];
  // Everything so far is uploaded, but the result's files are published only after the write: not done yet.
  assert.deepEqual([steps(signed({ items })).ethereum, steps(signed({ items })).files], [{ state: 'running', word: 'ethereum_soon' }, { state: 'waiting' }]);
  const sent = notes([4_600, 'ethereum', 'started', 0, 19], [4_612, 'ethereum', 'transaction', 1, 19], [4_624, 'ethereum', 'transaction', 2, 19]);
  assert.deepEqual(steps(signed(), sent, 4_624).ethereum, { state: 'running', word: 'ethereum_transaction', since: 4_600, left: 204, done: 2, total: 19 });
  const spending = { needed_wei: '5', limit_wei: '1', spent_wei: '1', step_wei: '1' };
  assert.deepEqual(steps(signed({ spending }), sent).ethereum, { state: 'yours', word: 'ethereum_at_limit', done: 2, total: 19 });
  assert.equal(states(signed({ spending: { ...spending, needed_wei: null } }), sent).ethereum, 'running');
  // Nothing is estimated for what stands still.
  assert.deepEqual(steps(signed(), sent, 4_624, [{ kind: 'chain_write', election_id: ID }]).ethereum, { state: 'failed', word: 'ethereum_failed', since: 4_600, done: 2, total: 19 });

  const written = signed({ onEthereum: true, items: [...items, { kind: 'aggregate-proof', arweave_id: null }], layers: [1, 4] });
  assert.deepEqual(steps(written, sent).ethereum, { state: 'done', done: 19, total: 19 });
  assert.deepEqual(steps(written).files, { state: 'running', word: 'arweave_uploaded', done: 3, total: 7 });
  const final = election('final', { result: 'signed', onEthereum: true, items, layers: [4, 4] });
  assert.deepEqual([...new Set(Object.values(states(final)))], ['done']);
  assert.deepEqual([election('voting'), written, final].map(working), [false, true, false]);
});

test('the list: notes and the audit log together, newest first, with the numbers the steps show', () => {
  const written = notes([10, 'count', 'group', 5, 9], [20, 'count', 'merging', 6, 9], [30, 'ethereum', 'transaction', 2, 19], [30, 'arweave', 'uploaded', null, null, 'manifest']);
  const log = [{ id: 2, at: 30, action: 'phase_change' }, { id: 1, at: 5, action: 'login' }];
  const rows = events(written, log);
  assert.deepEqual(rows.map((r) => r.note?.event ?? r.entry.action), ['phase_change', 'uploaded', 'transaction', 'merging', 'group', 'login']);
  assert.deepEqual(rows.slice(1, 5).map((r) => r.numbers), [null, { done: 2, total: 19 }, { done: 1, total: 4 }, { done: 5, total: 5 }]);
  assert.equal(events(written, log, 3).length, 3);
  assert.deepEqual(parts({ done: 1, total: 1 }), { groups: { done: 1, total: 1 }, merges: { done: 0, total: 0 } });
  assert.equal(secondsLeft({ from: 0, at: 10, done: 0, total: 5 }, 20), undefined);
  assert.equal(secondsLeft({ from: undefined, at: 10, done: 2, total: 5 }, 20), undefined);
  assert.deepEqual(clock(7_384.9), { hours: 2, minutes: 3, seconds: 4 });
  assert.deepEqual(clock(-3), { hours: 0, minutes: 0, seconds: 0 });
});

test('every note that a service writes is known here and has its texts, and no other', () => {
  const list = read('crates/db/src/progress.rs');
  const words = Object.fromEntries([...list.matchAll(/pub const ([A-Z_]+): &str = "([a-z_]+)";/g)].map((m) => [m[1], m[2]]));
  const used = (path) => [...read(path).matchAll(/\bevent::([A-Z_]+)\b/g)].map((m) => words[m[1]]);
  // The two that `handle` in the aggregator writes for either of its steps.
  const ended = ['retry', 'failed'];
  const written = new Set([
    ...read('services/arweave-writer/src/progress.mjs').match(/EVENTS = \[([^\]]*)\]/)[1].match(/[a-z_]+/g).map((w) => `arweave_${w}`),
    ...[...used('services/aggregator/src/worker.rs').filter((w) => w !== 'at_limit'), ...used('services/aggregator/src/recount.rs'), ...ended].map((w) => `count_${w}`),
    ...[...used('services/aggregator/src/chain_cmd.rs'), ...ended, 'at_limit', 'finished'].map((w) => `ethereum_${w}`),
  ]);
  assert.deepEqual([...written].sort(), [...NOTES].sort());
  for (const messages of [tr, en]) {
    assert.deepEqual(NOTES.filter((n) => !(n in messages.doing) || !(n in messages.happened)), []);
    const more = ['tree', 'count_soon', 'ethereum_soon', 'arweave_uploaded_of'];
    assert.deepEqual(Object.keys({ ...messages.doing, ...messages.happened }).filter((n) => !NOTES.includes(n) && !more.includes(n)), []);
  }
  // Every step has a name.
  const names = [...liveSteps(election('counting'), [], [], 0), ...liveSteps(election('counting', { wide: true }), [], [], 0)].map((s) => `step_${s.key}`);
  assert.deepEqual([...new Set(names)].sort(), Object.keys(tr.live).filter((k) => k.startsWith('step_')).sort());
});
