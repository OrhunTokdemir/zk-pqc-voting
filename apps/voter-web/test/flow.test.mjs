// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The order of the voter's steps and what happens when something fails, with a stand-in for the wasm core
// that only keeps the steps (the real one: crates/wasm/tests/device.rs and the browser tests). Time does
// not pass: `sleep` moves a clock.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { afterWrongPin, FREE_ATTEMPTS, NO_ATTEMPTS, waitLeft } from '../src/core/attempts.mjs';
import { createFlow } from '../src/core/flow.mjs';
import { handle } from '../src/core/handler.mjs';

const ID = 'e1';
const fail = (code) => {
  throw new Error(code);
};
const ok = (inner) => ({ status: 200, body: inner, retryAfter: null });

/**
 * A voter, a network, a storage and a clock that write everything they are asked into `log`.
 * `relay(request, n)` answers the n-th relay request (default: `accepted`, everything counts at once).
 */
function world({ relay, ohttpKeys = () => ok('keys'), record = null, verifier } = {}) {
  const log = [];
  const state = { commitment: 'none', ballot: 'none', vote: null, keys: false, pin: '28461937', phase: 'voting' };
  const stored = { record, attempts: NO_ATTEMPTS };
  let clock = 1_000_000;
  let sent = 0;

  // An encrypted request: its body tells the test what it is; `open` gets the inner answer.
  const request = (what) => ({
    body: what,
    open(inner) {
      this.inner = inner;
      return inner.status;
    },
  });
  const decided = (r, set) => {
    if (r.inner.status === 404) fail('server_not_found');
    if (r.inner.status === 409) fail('server_conflict');
    if (r.inner.state === 'pending') return false;
    set(r.inner);
    return true;
  };
  class Voter {
    isUnlocked = true;
    isRegistered = true;
    get hasOhttpKeys() {
      return state.keys;
    }
    acceptOhttpKeys(_status, body) {
      state.keys = false;
      if (body === 'forged') fail('untrusted_ohttp_keys');
      state.keys = true;
    }
    fingerprint = () => 'AB-CD';
    generate = () => log.push('generate');
    restore = () => log.push('restore');
    phrase = () => 'words';
    phraseWordIs = (position, word) => word === `w${position}`;
    adopt = (opened) => log.push(`adopt ${opened}`);
    protect = (key) => log.push(`protect ${key}`);
    save = async () => ({ commitment: state.commitment, ballot: state.ballot });
    election = () =>
      JSON.stringify({
        phase: state.phase,
        commitment: { step: state.commitment },
        ballot: { step: state.ballot, vote: state.vote, receipt: state.receipt },
      });
    acceptEligibilityTree = () => log.push('check eligibility');
    provePermit = () => {
      log.push('prove permit');
      state.commitment = 'proved';
    };
    permitRequest = () => request('permit');
    permitAnswer = () => {
      state.commitment = 'permitted';
    };
    commitmentRequest = () => request('commitment');
    commitmentStatusRequest = () => request('commitment status');
    commitmentAnswer = (_id, r) => decided(r, () => (state.commitment = 'accepted'));
    acceptVotingTree = () => log.push('check voting tree');
    acceptImages = (_id, status, body) => {
      if (status !== 200) fail('server_unavailable');
      return [{ vote: 1, mediaType: 'image/png', data: body, free: () => log.push('free picture') }];
    };
    proveBallot = (_id, vote) => {
      log.push(`prove ballot ${vote}`);
      state.ballot = 'cast';
      state.vote = vote;
    };
    ballotRequest = () => request(`ballot ${state.vote}`);
    ballotStatusRequest = () => request('ballot status');
    proveSurvey = (_id, answer) => {
      log.push(`prove survey ${answer}`);
      state.survey = answer;
    };
    surveyRequest = () => request(`survey ${state.survey}`);
    surveyAnswer = (r) => JSON.stringify(r.inner.answer);
    ballotAnswer = (_id, r) =>
      decided(r, ({ vote }) => {
        state.ballot = state.ballot === 'cast' && vote === state.vote ? 'counted' : 'other';
      });
  }
  const counted = { status: 200, state: 'counted' };
  // Nothing is known before it is sent; everything sent is accepted at once.
  function accepted(r) {
    if (r.endsWith('status')) return ok({ status: 404 });
    return ok({ ...counted, vote: state.vote });
  }
  const tree = (name) => async () => {
    log.push(`get ${name}`);
    return ok(name);
  };
  const net = {
    eligibilityTree: tree('eligibility'),
    votingTree: tree('voting tree'),
    images: tree('images'),
    async ohttpKeys() {
      log.push('get keys');
      return ohttpKeys();
    },
    async relay(body) {
      log.push(`relay ${body}`);
      return (relay ?? accepted)(body, ++sent);
    },
  };
  const store = {
    record: async () => stored.record,
    async saveRecord(r) {
      stored.record = r;
      log.push(`save ${r.commitment}/${r.ballot}`);
    },
    attempts: async () => stored.attempts,
    async saveAttempts(a) {
      stored.attempts = a;
    },
  };
  const core = {
    randomDelay: (max) => max,
    openRecord: async (_record, pin) => (pin === state.pin ? 'opened' : fail('wrong_pin')),
    pinKey: async (pin) => (pin.length < 8 ? fail('pin_too_short') : `key ${pin}`),
  };
  const waits = [];
  const flow = createFlow({
    core,
    voter: new Voter(),
    net,
    store,
    maxDelayMs: 10_000,
    verifier,
    now: () => clock,
    async sleep(ms) {
      waits.push(ms);
      clock += ms;
    },
  });
  return { flow, log, state, stored, waits, counted, tick: (ms) => (clock += ms) };
}

test('preparation: each step is stored before the request that follows it', async () => {
  const w = world();
  assert.equal((await w.flow.prepare(ID)).commitment.step, 'accepted');
  assert.deepEqual(w.log, [
    'get eligibility', 'check eligibility', 'prove permit', 'save proved/none',
    'get keys', 'relay permit', 'save permitted/none',
    'relay commitment', 'save accepted/none',
  ]);
  // A random wait (here its longest) before the tree and before each relay request.
  assert.equal(w.waits.filter((ms) => ms === 10_000).length, 3);
});

test('voting: an earlier ballot is looked for, then the ballot is stored before it is sent', async () => {
  const w = world();
  assert.equal((await w.flow.vote(ID, 1)).ballot.step, 'counted');
  assert.deepEqual(w.log, [
    'get keys', 'relay ballot status', 'get voting tree', 'check voting tree', 'prove ballot 1',
    'save none/cast', 'relay ballot 1', 'save none/counted',
  ]);
});

test('the survey: only after the final result and for a counted ballot; nothing is stored', async () => {
  const w = world({ relay: (body) => (body.startsWith('survey') ? ok({ status: 200, answer: { answer: 'confirm', first: false } }) : undefined) });
  await assert.rejects(w.flow.survey(ID, 'dispute'), { message: 'wrong_step' });
  w.state.phase = 'final';
  await assert.rejects(w.flow.survey(ID, 'dispute'), { message: 'wrong_step' });
  w.state.ballot = 'counted';
  assert.deepEqual(await w.flow.survey(ID, 'dispute'), { answer: 'confirm', first: false });
  assert.deepEqual(w.log, ['get voting tree', 'check voting tree', 'prove survey dispute', 'get keys', 'relay survey dispute']);
});

test('a ballot that counted from another device is shown instead of proving a new one', async () => {
  const w = world({ relay: () => ok({ status: 200, state: 'counted', vote: 0 }) });
  assert.equal((await w.flow.vote(ID, 1)).ballot.step, 'other');
  assert.ok(!w.log.some((l) => l.startsWith('prove')));
  assert.equal(w.log.at(-1), 'save none/other');
});

test('an earlier ballot can be looked for without casting one', async () => {
  const none = world();
  assert.equal((await none.flow.findBallot(ID)).ballot.step, 'none');
  assert.deepEqual(none.log, ['get keys', 'relay ballot status']);
  const found = world({ relay: () => ok({ status: 200, state: 'counted', vote: 0 }) });
  assert.equal((await found.flow.findBallot(ID)).ballot.step, 'other');
  assert.equal(found.log.at(-1), 'save none/other');
  // With a ballot of its own the device asks for that one (`resumeBallot`).
  await assert.rejects(found.flow.findBallot(ID), { message: 'wrong_step' });
});

test('the verification link carries the election and N_e after the #, and needs a receipt', () => {
  const w = world({ verifier: 'https://verifier.example' });
  assert.throws(() => w.flow.verifyLink(ID), { message: 'wrong_step' });
  // Any text: nothing here knows how long an N_e is.
  w.state.receipt = { nullifier: 'a0&n=1' };
  assert.deepEqual(w.flow.verifyLink(ID), {
    url: `https://verifier.example/verify#e=${ID}&n=a0%26n%3D1`, fragment: `#e=${ID}&n=a0%26n%3D1`,
  });
  const without = world();
  without.state.receipt = { nullifier: 'a0' };
  assert.equal(without.flow.verifyLink(ID).url, null);
});

test('pictures: one request for all of them; only what the core let through comes out', async () => {
  const w = world();
  // Plain values that can be sent to the page; the core's own objects are given back to it.
  assert.deepEqual(await w.flow.images(ID), [{ vote: 1, mediaType: 'image/png', data: 'images' }]);
  assert.deepEqual(w.log, ['get images', 'free picture']);
  assert.deepEqual([w.state.commitment, w.state.ballot, w.stored.record], ['none', 'none', null]);
});

test('a ballot refused as a conflict brings the receipt of the one that counted', async () => {
  const w = world({
    relay: (r, n) => {
      if (n === 1) return ok({ status: 404 });
      return ok(r.startsWith('ballot status') ? { status: 200, state: 'counted', vote: 2 } : { status: 409 });
    },
  });
  assert.equal((await w.flow.vote(ID, 1)).ballot.step, 'other');
});

test('a closed page: the stored ballot is asked for first and sent again only if unknown', async () => {
  for (const [answer, requests] of [
    [{ status: 200, state: 'counted', vote: 1 }, ['relay ballot status']],
    [{ status: 404 }, ['relay ballot status', 'relay ballot 1']],
  ]) {
    const w = world({
      relay: (r) => ok(r === 'ballot status' ? answer : { status: 200, state: 'counted', vote: 1 }),
    });
    Object.assign(w.state, { ballot: 'cast', vote: 1 });
    assert.equal((await w.flow.resumeBallot(ID)).ballot.step, 'counted');
    assert.deepEqual(w.log.filter((l) => l.startsWith('relay')), requests);
    assert.ok(!w.log.some((l) => l.startsWith('prove')));
  }
});

test('a slow decision is asked for until it is made, and left for later after five minutes', async () => {
  const w = world({
    relay: (r, n) =>
      n === 1 ? ok({ status: 404 }) : ok(n < 5 ? { status: 200, state: 'pending' } : { status: 200, vote: 1 }),
  });
  assert.equal((await w.flow.vote(ID, 1)).ballot.step, 'counted');
  assert.equal(w.log.filter((l) => l === 'relay ballot status').length, 4);

  const never = world({ relay: (r, n) => ok(n === 1 ? { status: 404 } : { status: 200, state: 'pending' }) });
  assert.equal((await never.flow.vote(ID, 1)).ballot.step, 'cast');
  assert.equal(never.log.at(-1), 'save none/cast');
});

test('400: the gateway keys are fetched and checked again, once, and the request is made anew', async () => {
  const refused = { status: 400, body: null, retryAfter: null };
  const w = world({ relay: (r, n) => (n === 1 ? refused : ok({ status: 200, vote: null })) });
  w.state.commitment = 'proved';
  await w.flow.prepare(ID);
  assert.deepEqual(w.log.slice(0, 4), ['get keys', 'relay permit', 'get keys', 'relay permit']);

  const broken = world({ relay: () => refused });
  broken.state.commitment = 'proved';
  await assert.rejects(broken.flow.prepare(ID), { message: 'relay_refused' });
  assert.equal(broken.log.filter((l) => l === 'get keys').length, 2);
});

test('forged gateway keys stop the request; nothing is sent', async () => {
  const w = world({ ohttpKeys: () => ok('forged') });
  w.state.commitment = 'proved';
  await assert.rejects(w.flow.prepare(ID), { message: 'untrusted_ohttp_keys' });
  assert.deepEqual(w.log, ['get keys']);
});

test('a busy relay is tried again after the wait it names, and not forever', async () => {
  const w = world({
    relay: (r, n) => {
      if (n === 1) return { status: 429, body: null, retryAfter: 30 };
      if (n === 2) return { status: 503, body: null, retryAfter: 100_000 };
      if (n === 3) return fail('network_failed');
      // The service behind the gateway is busy: the relay says 200, the encrypted answer 503.
      if (n === 4) return ok({ status: 503 });
      return ok({ status: 200, vote: null });
    },
  });
  w.state.commitment = 'proved';
  await w.flow.prepare(ID);
  // Plus up to one second of chance; no wait is longer than two minutes.
  assert.deepEqual(w.waits.slice(1, 5), [31_000, 121_000, 9_000, 17_000]);

  const down = world({ relay: () => fail('network_failed') });
  down.state.commitment = 'proved';
  await assert.rejects(down.flow.prepare(ID), { message: 'network_failed' });
  assert.equal(down.log.filter((l) => l === 'relay permit').length, 6);
  assert.equal(down.state.commitment, 'proved');
});

test('a second click while an operation runs is refused', async () => {
  const w = world();
  const first = w.flow.vote(ID, 1);
  await assert.rejects(w.flow.vote(ID, 2), { message: 'operation_running' });
  assert.equal((await first).ballot.vote, 1);
  assert.equal(w.log.filter((l) => l.startsWith('prove')).length, 1);
  // Afterwards the ballot counted: no other vote.
  await assert.rejects(w.flow.vote(ID, 2), { message: 'wrong_step' });
});

test('wrong PINs: five tries, then a growing wait; the record is never deleted', async () => {
  const w = world({ record: 'record' });
  for (let i = 1; i <= FREE_ATTEMPTS; i++) {
    await assert.rejects(w.flow.unlock('00000000'), { message: 'wrong_pin' });
    assert.equal(w.stored.attempts.failed, i);
  }
  // Even the right PIN waits now, and a refused try does not make the wait longer.
  await assert.rejects(w.flow.unlock('28461937'), { message: 'pin_wait' });
  assert.equal((await w.flow.status()).waitMs, 30_000);
  w.tick(30_000);
  await w.flow.unlock('28461937');
  assert.deepEqual(w.stored.attempts, NO_ATTEMPTS);
  assert.equal(w.stored.record, 'record');

  // 30 s, doubling, at most an hour; a clock set back does not wait longer than that.
  let attempts = { failed: 4, until: 0 };
  const waits = [];
  for (let i = 0; i < 9; i++) {
    attempts = afterWrongPin(attempts, 0);
    waits.push(attempts.until / 1000);
  }
  assert.deepEqual(waits, [30, 60, 120, 240, 480, 960, 1920, 3600, 3600]);
  assert.equal(waitLeft(attempts, -1e15), 3_600_000);
});

test('a new PIN needs the old one and must pass the rules before anything changes', async () => {
  const w = world({ record: 'record' });
  await assert.rejects(w.flow.changePin('00000000', '73519462'), { message: 'wrong_pin' });
  await assert.rejects(w.flow.changePin('28461937', '123'), { message: 'pin_too_short' });
  assert.equal(w.stored.record, 'record');
  await w.flow.changePin('28461937', '73519462');
  assert.deepEqual(w.log, ['protect key 73519462', 'save none/none']);
});

test('a stored secret is replaced only when the voter agreed', async () => {
  const w = world({ record: 'record' });
  await assert.rejects(w.flow.create(), { message: 'secret_exists' });
  await assert.rejects(w.flow.restore('words'), { message: 'secret_exists' });
  await w.flow.restore('words', true);
  assert.deepEqual(w.log, ['restore']);
  const empty = world();
  await assert.rejects(empty.flow.unlock('28461937'), { message: 'no_record' });
  assert.equal(await empty.flow.create(), 'words');
  assert.ok(empty.flow.checkWords([{ position: 3, word: 'w3' }]));
  assert.ok(!empty.flow.checkWords([{ position: 3, word: 'w4' }]));
  assert.ok(!empty.flow.checkWords([]));
});

test('the message handler runs only the flow\'s operations and answers with codes', async () => {
  const { flow } = world();
  assert.equal((await handle(flow, { id: 1, op: 'status' })).result.fingerprint, 'AB-CD');
  for (const op of ['constructor', 'toString', '__proto__', 'nope', undefined]) {
    assert.deepEqual(await handle(flow, { id: 2, op }), { id: 2, ok: false, error: 'unknown_operation' });
  }
  assert.equal((await handle(flow, { id: 3, op: 'vote', args: 'x' })).error, 'unknown_operation');
  // An unexpected error never carries its text out.
  const loud = { boom: () => fail('secret value 1234') };
  assert.deepEqual(await handle(loud, { id: 4, op: 'boom' }), { id: 4, ok: false, error: 'internal' });
  assert.equal((await handle(flow, undefined)).ok, false);
});
