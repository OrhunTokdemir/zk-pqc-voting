// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The voter's way through an election as steps, the parts of a running operation, and when and how often the page asks
// by itself.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { complete, journey, operationParts, OPERATIONS, PAUSE, refreshes, repeat } from '../src/core/journey.mjs';
import en from '../messages/en.json' with { type: 'json' };
import tr from '../messages/tr.json' with { type: 'json' };

const schedule = { registration_cutoff: 100, preparation_start: 110, preparation_end: 200, voting_start: 210, voting_end: 300 };
const election = (phase, more = {}) => ({ phase, schedule, commitment: { step: 'none' }, ballot: { step: 'none' }, ...more });
const accepted = { commitment: { step: 'accepted' } };
const counted = { ...accepted, ballot: { step: 'counted' } };
/** The states in their order, as one line. */
const states = (e, now, device = {}) => journey(e, { registered: true, ...device }, now).map((s) => s.state).join(' ');

test('from the registration to the result, one step after the other', () => {
  assert.equal(states(election('registration'), 50, { registered: false }), 'yours waiting waiting waiting waiting');
  assert.equal(states(election('registration'), 50), 'done waiting waiting waiting waiting');
  // The registration is closed, the preparation has not begun.
  assert.equal(states(election('preparation'), 105), 'done waiting waiting waiting waiting');
  assert.equal(states(election('preparation'), 120), 'done yours waiting waiting waiting');
  assert.equal(states(election('preparation'), 120, { running: 'prepare' }), 'done running waiting waiting waiting');
  assert.equal(states(election('preparation', accepted), 120), 'done done waiting waiting waiting');
  assert.equal(states(election('voting', accepted), 250), 'done done yours waiting waiting');
  assert.equal(states(election('voting', accepted), 250, { running: 'vote' }), 'done done running waiting waiting');
  assert.equal(states(election('voting', counted), 250), 'done done done waiting waiting');
  assert.equal(states(election('counting', counted), 310), 'done done done running waiting');
  assert.equal(states(election('final', counted), 400), 'done done done done done');
});

test('what this device did not do in time is said, and what can still be done stays open', () => {
  assert.equal(states(election('preparation'), 205, { registered: false }), 'missed missed waiting waiting waiting');
  // Another device with the same words may have prepared, so the ballot stays open.
  assert.equal(states(election('voting'), 250), 'done missed yours waiting waiting');
  assert.equal(states(election('counting', accepted), 310), 'done done missed running waiting');
  // A commitment that was sent in time may still wait for its answer.
  assert.equal(states(election('preparation', { commitment: { step: 'permitted' } }), 205), 'done yours waiting waiting waiting');
  assert.equal(states(election('preparation', { commitment: { step: 'rejected' } }), 205), 'done missed waiting waiting waiting');
  // A ballot without its receipt is asked for also after the closing.
  assert.equal(states(election('counting', { ballot: { step: 'cast' } }), 310), 'done done yours running waiting');
  // Found on a restored device: another one prepared and voted.
  assert.equal(states(election('final', { ballot: { step: 'other', sent: null } }), 400, { registered: false }), 'done done done done done');
  // This device sent a ballot too, and that one was not counted.
  assert.equal(states(election('voting', { ...accepted, ballot: { step: 'other', sent: 0 } }), 250), 'done done failed waiting waiting');
});

test('a voting whose time has come but that is not open says so', () => {
  const word = (e, now) => journey(e, { registered: true }, now)[2].word;
  assert.deepEqual([209, 210, 250].map((now) => word(election('preparation', accepted), now)), [undefined, 'opening', 'opening']);
  assert.equal(word(election('voting', accepted), 250), undefined);
});

test('the count: uploads, counting and the last files, each with its numbers', () => {
  const at = (publication) => {
    const { key, state, ...rest } = journey(election('counting', counted), { registered: true, publication }, 310)[3];
    assert.deepEqual([key, state], ['counting', 'running']);
    return rest;
  };
  const publication = (uploaded, more = {}) => ({ on_ethereum: false, items: [{ arweave_id: 'a' }, {}], ballot_proofs: { uploaded, total: 40 }, layer_proofs: { uploaded: 0, total: 0 }, ...more });
  // Before the first answer, or without one, it only says that the count goes on.
  assert.deepEqual(at(null), {});
  assert.deepEqual(at(publication(12)), { word: 'uploading', done: 12, total: 40 });
  assert.deepEqual(at(publication(40)), { word: 'counting' });
  const last = publication(40, { on_ethereum: true, layer_proofs: { uploaded: 3, total: 6 } });
  assert.deepEqual(at(last), { word: 'publishing', done: 4, total: 8 });
  // Complete once it is on Ethereum and every item and every proof below the last one is uploaded.
  const all = publication(40, { on_ethereum: true, items: [{ arweave_id: 'a' }], layer_proofs: { uploaded: 6, total: 6 } });
  assert.deepEqual([publication(40), last, { ...all, items: [{}] }, { ...all, on_ethereum: false }, all].map(complete), [false, false, false, false, true]);
});

test('a running operation: which parts are done and how long they took', () => {
  const times = { eligibility_tree: 1_000, permit_proof: 3_400, permit: 9_000 };
  assert.deepEqual(operationParts({ op: 'prepare', step: 'permit', times }, 12_000), [
    { part: 'eligibility_tree', state: 'done', seconds: 2 },
    { part: 'permit_proof', state: 'done', seconds: 6 },
    { part: 'permit', state: 'running', seconds: 3 },
    { part: 'commitment', state: 'waiting' },
  ]);
  // Not begun yet, and one that goes on where it stopped.
  assert.deepEqual(operationParts({ op: 'resumeBallot', step: 'starting', times: {} }, 0), [{ part: 'ballot', state: 'waiting' }]);
  assert.deepEqual(operationParts({ op: 'prepare', step: 'commitment', times: { commitment: 1_000 } }, 2_000).map((p) => p.seconds), [undefined, undefined, undefined, 1]);
});

test('the parts are those that the flow reports, in its order, and each has its texts', () => {
  const source = readFileSync(new URL('../src/core/flow.mjs', import.meta.url), 'utf8');
  const reported = new Set([...source.matchAll(/step: '([a-z_]+)' \}\)/g)].map(([, step]) => step));
  assert.deepEqual(new Set(Object.values(OPERATIONS).flat()), reported);
  for (const messages of [tr, en]) {
    for (const step of reported) assert.equal(typeof messages.progress[step], 'string', step);
  }
});

test('every word of a step has its text', () => {
  const source = readFileSync(new URL('../src/core/journey.mjs', import.meta.url), 'utf8');
  const words = new Set([...source.matchAll(/word(?:: | = )'([a-z]+)'/g)].map(([, word]) => word));
  assert.deepEqual(words, new Set(['opening', 'uploading', 'counting', 'publishing']));
  for (const { journey: texts } of [tr, en]) {
    for (const word of words) assert.ok(texts[`now_${word}`], word);
    for (const state of ['done', 'running', 'yours', 'waiting', 'missed']) assert.ok(texts[state], state);
  }
});

test('the page asks by itself during the count and once a time of the schedule has passed, never while votes are cast', () => {
  for (const [phase, end] of [['registration', 100], ['preparation', 210], ['voting', 300]]) {
    assert.deepEqual([end - 1, end, end + 50].map((now) => refreshes(election(phase), now)), [false, true, true], phase);
  }
  for (let now = 210; now < 300; now += 10) assert.equal(refreshes(election('voting'), now), false);
  assert.equal(refreshes(election('counting'), 310), true);
  assert.equal(refreshes(election('final'), 400), false);
  // Nothing can be done in an election whose manifest changed.
  assert.equal(refreshes(election('counting', { changed_manifest: true }), 310), false);
});

test('what this device did has no say in when the page asks', () => {
  const steps = { commitment: ['none', 'proved', 'permitted', 'accepted', 'rejected'], ballot: ['none', 'cast', 'counted', 'other', 'rejected'] };
  for (const phase of ['registration', 'preparation', 'voting', 'counting', 'final']) {
    for (const now of [50, 150, 205, 250, 350]) {
      const answers = steps.commitment.flatMap((c) => steps.ballot.map((b) => refreshes(election(phase, { commitment: { step: c }, ballot: { step: b } }), now)));
      assert.equal(new Set(answers).size, 1, `${phase} at ${now}`);
    }
  }
});

test('one question at a time, a longer pause after each one without an answer, and none after the end', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  t.mock.method(Math, 'random', () => 0);
  let asked = 0;
  let answer;
  const end = repeat(() => new Promise((yes, no) => ((asked += 1), (answer = { yes, no }))), 3);
  const settle = () => new Promise((resolve) => setImmediate(resolve));
  /** Lets `seconds` pass and returns how many questions there have been. */
  const after = (seconds) => (t.mock.timers.tick(seconds * 1000), asked);
  assert.deepEqual([after(2), after(1)], [0, 1]);
  // The answer takes its time: nothing else is asked meanwhile.
  assert.equal(after(100), 1);
  answer.yes();
  await settle();
  assert.deepEqual([after(PAUSE - 1), after(1)], [1, 2]);
  for (const pause of [20, 40, 80, 160, 160]) {
    answer.no(new Error('network_failed'));
    await settle();
    const before = asked;
    assert.deepEqual([after(pause - 1), after(1)], [before, before + 1], `${pause} s`);
  }
  answer.yes();
  await settle();
  const before = asked;
  assert.equal(after(PAUSE), before + 1);
  // Ended while a question is open: its answer starts no other one.
  end();
  answer.yes();
  await settle();
  assert.equal(after(1_000), before + 1);
});
