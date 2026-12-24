// SPDX-License-Identifier: MIT OR Apache-2.0
//
// What the panel decides without a browser: the wizard's limits and times, amounts of money, which buttons
// appear when, and the requests it sends.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { afterEach, test } from 'node:test';
import { amount } from '../src/core/amounts.mjs';
import { ask, loginToken } from '../src/core/api.mjs';
import { depthFor, emptyCandidate, emptyForm, LIMITS, planned, problems, request, TIMES } from '../src/core/draft.mjs';
import { PARTS, PRESETS, timesOf } from '../src/core/plan.mjs';
import { PROVINCES } from '../src/core/provinces.mjs';
import { earlyEnds, inForce, isClosed, nextStep, rejected, waiting } from '../src/core/steps.mjs';
import { parseLocal, toLocal } from '../src/core/times.mjs';

const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');
const NOW = 1_800_000_000;
const codes = (step, form, now = NOW) => problems(step, form, now).map((p) => p.code);
/** A form the server would accept. */
function filled(change = {}) {
  const named = (name) => ({ ...emptyCandidate(), name });
  return { ...emptyForm(NOW), name: 'Deneme', candidates: [named('A'), named('B')], ...change };
}

test('the wizard has the limits of the manifest and of the pictures', () => {
  const limit = (path, name) => Number(read(path).match(new RegExp(`pub const ${name}: \\w+ = ([\\d_]+);`))[1].replaceAll('_', ''));
  const manifest = '../../../crates/core/src/manifest.rs';
  assert.equal(LIMITS.candidates, limit(manifest, 'MAX_CANDIDATES'));
  assert.equal(LIMITS.name, limit(manifest, 'MAX_NAME_CHARS'));
  assert.equal(LIMITS.description, limit(manifest, 'MAX_DESCRIPTION_CHARS'));
  assert.equal(LIMITS.depth, limit('../../../crates/core/src/merkle.rs', 'MAX_ELECTION_DEPTH'));
  assert.equal(LIMITS.imageBytes, limit('../../../crates/api/src/images.rs', 'MAX_IMAGE_BYTES'));
  assert.equal(LIMITS.imagesBytes, limit('../../../crates/api/src/images.rs', 'MAX_IMAGES_BYTES'));
  assert.equal(PROVINCES.length, 81);
  assert.equal(new Set(PROVINCES).size, 81);
  assert.deepEqual([PROVINCES[5], PROVINCES[33], PROVINCES[80]], ['Ankara', 'İstanbul', 'Düzce']);
});

test('times are typed and read in Türkiye time, whatever this computer uses', () => {
  assert.equal(parseLocal('2026-12-17T15:30'), Date.UTC(2026, 11, 17, 12, 30) / 1000);
  assert.equal(toLocal(parseLocal('2026-12-17T01:05')), '2026-12-17T01:05');
  for (const bad of ['', '2026-12-17', '2026-13-17T10:00', '17.12.2026 10:00']) assert.equal(parseLocal(bad), null, bad);
});

test('a new form has a usable schedule; a finished one becomes the request', () => {
  const form = filled();
  for (const step of ['ballot', 'voters', 'schedule']) assert.deepEqual(codes(step, form), []);
  const body = request({
    ...form,
    name: ' Deneme ',
    candidates: [{ key: 'x', name: ' A', description: 'bir\r\niki ', image: { bytes: 3, data: 'AAAA' } }, form.candidates[1]],
    provinces: [34, 6],
    max_age: '65',
    max_voters: '100',
  });
  assert.deepEqual(body, {
    name: 'Deneme',
    candidates: [{ name: 'A', description: 'bir\niki', image: 'AAAA' }, { name: 'B', description: '', image: null }],
    blank_vote: true,
    voter_criteria: { min_age: 18, max_age: 65, provinces: [6, 34] },
    schedule: Object.fromEntries(TIMES.map((k) => [k, parseLocal(form[k])])),
    tree_depth: 7,
    // A new form asks for the default profile; the server adds BabyBear⁴'s group size.
    proof_profile: 'babybear4',
  });
  assert.equal(request({ ...form, proof_profile: 'babybear8' }).proof_profile, 'babybear8');
  assert.deepEqual([1, 2, 3, 4, 5, 1023, 1024].map(depthFor), [1, 1, 2, 2, 3, 10, 10]);
});

test('each mistake in the form is named', () => {
  const c = (name, rest = {}) => ({ ...emptyCandidate(), name, ...rest });
  assert.deepEqual(codes('ballot', filled({ name: ' ' })), ['name_missing']);
  assert.deepEqual(codes('ballot', filled({ name: 'a\tb' })), ['control_characters']);
  // Characters are counted as the server counts them: an emoji is one.
  assert.deepEqual(codes('ballot', filled({ name: '😀'.repeat(200) })), []);
  assert.deepEqual(codes('ballot', filled({ name: 'a'.repeat(201) })), ['name_long']);
  assert.deepEqual(codes('ballot', filled({ candidates: [c('A'), c('A ')] })), ['candidate_twice']);
  assert.deepEqual(codes('ballot', filled({ candidates: [c(''), c('B', { description: 'a'.repeat(2_001) })] })), ['candidate_missing', 'description_long']);
  assert.deepEqual(codes('ballot', filled({ candidates: [c('A')] })), []);
  assert.deepEqual(codes('ballot', filled({ candidates: [c('A')], blank_vote: false })), ['choices_few']);
  const many = Array.from({ length: 21 }, (_, i) => c(`A${i}`, { image: { bytes: 99_000, data: '' } }));
  assert.deepEqual(codes('ballot', filled({ candidates: many })), ['pictures_large']);

  for (const bad of [{ min_age: '' }, { min_age: '151' }, { min_age: '-1' }]) assert.deepEqual(codes('voters', filled(bad)), ['min_age']);
  for (const max of ['17', 'x', '256']) assert.deepEqual(codes('voters', filled({ max_age: max })), ['max_age'], max);
  for (const most of ['', '0', '1025', '1.5']) assert.deepEqual(codes('voters', filled({ max_voters: most })), ['max_voters'], most);

  const typed = (times) => filled({ ...times, plan: { ...emptyForm(NOW).plan, by: 'dates' } });
  const at = (...minutes) => typed(Object.fromEntries(TIMES.map((k, i) => [k, toLocal(NOW + minutes[i] * 60)])));
  assert.deepEqual(codes('schedule', at(1, 1, 2, 2, 3)), []);
  assert.deepEqual(codes('schedule', at(0, 1, 2, 2, 3)), ['cutoff_past']);
  assert.deepEqual(codes('schedule', at(2, 1, 3, 3, 4)), ['preparation_early']);
  assert.deepEqual(codes('schedule', at(1, 2, 2, 2, 3)), ['preparation_order']);
  assert.deepEqual(codes('schedule', at(1, 1, 3, 2, 4)), ['voting_early']);
  assert.deepEqual(codes('schedule', at(1, 1, 2, 3, 3)), ['voting_order']);
  assert.deepEqual(codes('schedule', typed({ voting_end: '' })), ['time_missing']);
});

test('the five dates follow from a start and three lengths', () => {
  const plan = (change) => ({ ...emptyForm(NOW).plan, ...change });
  const minutes = (p, now = NOW) => TIMES.map((k) => (parseLocal(timesOf(p, now)[k]) - now) / 60);
  // As soon as possible: five minutes to read and sign, at a whole minute.
  assert.deepEqual(minutes(plan(PRESETS.quick)), [5, 5, 13, 15, 20]);
  // The panel with the development key starts with that plan; the real one with a day's.
  assert.deepEqual(emptyForm(NOW, 'quick').plan, plan(PRESETS.quick));
  assert.equal(emptyForm(NOW).plan.start, PRESETS.day.start);
  assert.equal(parseLocal(timesOf(plan(PRESETS.quick), NOW + 1).registration_cutoff), NOW + 6 * 60);
  const chosen = plan({ start: 'at', at: toLocal(NOW + 3_600), preparation: { amount: '2', unit: 'hours' }, pause: { amount: '0', unit: 'days' }, voting: { amount: '1', unit: 'days' } });
  assert.deepEqual(minutes(chosen), [60, 60, 180, 180, 180 + 1_440]);

  // Every ready-made schedule is accepted at once, at any second of a minute.
  for (const preset of Object.values(PRESETS)) {
    for (const now of [NOW, NOW + 1, NOW + 59]) {
      const form = planned({ ...filled(), plan: { ...emptyForm(now).plan, ...preset } }, now);
      assert.deepEqual(codes('schedule', form, now), []);
    }
  }
  // Typed dates are left alone.
  const typed = filled({ voting_end: '2030-01-01T10:00', plan: plan({ by: 'dates' }) });
  assert.equal(planned(typed, NOW + 500), typed);

  for (const part of PARTS) {
    for (const amount of ['', '-1', '1.5', 'x', ...(part === 'pause' ? [] : ['0'])]) {
      const form = filled({ plan: plan({ [part]: { amount, unit: 'hours' } }) });
      assert.deepEqual(codes('schedule', planned(form, NOW)), [`length_${part}`], `${part} ${amount}`);
    }
  }
  assert.deepEqual(codes('schedule', filled({ plan: plan({ at: '' }) })), ['start_missing']);
  // Time passed since the dates were worked out.
  const soon = planned(filled({ plan: plan(PRESETS.quick) }), NOW);
  assert.deepEqual([codes('schedule', soon, NOW + 299), codes('schedule', soon, NOW + 300)], [[], ['moved']]);
  assert.deepEqual(codes('schedule', planned(soon, NOW + 300), NOW + 300), []);
});

test('the next step says who has to act, and until when', () => {
  const schedule = { registration_cutoff: 1_000, preparation_start: 1_500, preparation_end: 2_000, voting_start: 3_000, voting_end: 4_000 };
  const step = (phase, now, gates = {}, early = null, uploaded = 40) =>
    nextStep({ phase, schedule, preparation_end: early, gates: { voting_root: 'not_ready', result: 'not_ready', ...gates }, publication: { ballot_proofs: { uploaded, total: 40 } } }, now);
  assert.deepEqual(step('registration', 0), { key: 'registration', at: 1_000 });
  assert.deepEqual(step('preparation', 1_200), { key: 'before_preparation', at: 1_500 });
  assert.deepEqual(step('preparation', 1_600), { key: 'preparation', at: 2_000 });
  assert.deepEqual(step('preparation', 1_600, {}, 1_800), { key: 'preparation', at: 1_800 });
  assert.deepEqual(step('preparation', 2_000), { key: 'tree' });
  assert.deepEqual(step('preparation', 2_100, { voting_root: 'waiting' }), { key: 'sign_voting-root', sign: 'voting-root', at: 3_000 });
  assert.deepEqual(step('preparation', 2_200, { voting_root: 'signed' }), { key: 'before_voting', at: 3_000 });
  assert.deepEqual(step('voting', 3_100, { voting_root: 'signed' }), { key: 'voting', at: 4_000 });
  // Until the last ballot proof is on Arweave nothing is counted.
  assert.deepEqual(step('counting', 4_010, { voting_root: 'signed' }, null, 39), { key: 'uploading', numbers: { done: 39, total: 40 } });
  assert.deepEqual(step('counting', 4_100, { voting_root: 'signed' }), { key: 'counting' });
  assert.deepEqual(step('counting', 4_200, { voting_root: 'signed', result: 'waiting' }), { key: 'sign_result', sign: 'result' });
  assert.deepEqual(step('counting', 4_300, { voting_root: 'signed', result: 'signed' }), { key: 'publishing' });
  assert.deepEqual(step('final', 4_300, { voting_root: 'signed', result: 'signed' }), { key: 'final' });
});

test('amounts are never rounded up, and a small one is not shown as zero', () => {
  const shown = (text, unit) => amount(text, unit).value;
  assert.deepEqual(amount('0', 'ethereum'), { value: '0', name: 'ETH' });
  assert.equal(shown('10000000000000000000000', 'ethereum'), '10000');
  assert.equal(shown('1234567999999999999', 'ethereum'), '1.234567…');
  assert.equal(shown('9999999999999999999', 'ethereum'), '9.999999…');
  assert.equal(shown('5000000000000000001', 'ethereum'), '5…');
  assert.equal(shown('1', 'ethereum'), '0.000000000000000001');
  assert.equal(shown('1500000000', 'solana'), '1.5');
  assert.equal(shown('1000000007', 'gas'), '1…');
  assert.equal(shown('not a number', 'credit'), 'not a number');
});

test('buttons appear only while the administration can act', () => {
  const schedule = { registration_cutoff: 0, preparation_start: 1_000, preparation_end: 2_000, voting_start: 3_000, voting_end: 4_000 };
  const e = (phase, early = null) => ({ phase, schedule, preparation_end: early });
  assert.deepEqual(earlyEnds(e('preparation'), 1_000), [2, 5, 10]);
  assert.deepEqual(earlyEnds(e('preparation'), 1_700), [2]);
  assert.deepEqual(earlyEnds(e('preparation'), 1_880), []);
  // Before its start, after its end, ended before, and in another phase.
  assert.deepEqual([earlyEnds(e('preparation'), 999), earlyEnds(e('preparation'), 2_000), earlyEnds(e('preparation', 1_500), 1_000), earlyEnds(e('voting'), 1_000)], [[], [], [], []]);
  assert.equal(inForce(e('preparation', 1_500)).preparation_end, 1_500);
  assert.equal(inForce(e('preparation')).preparation_end, 2_000);
  assert.deepEqual(waiting({ gates: { voting_root: 'waiting', result: 'not_ready' } }), ['voting-root']);
  assert.deepEqual(waiting({ gates: { voting_root: 'signed', result: 'waiting' } }), ['result']);
  assert.deepEqual(['registration', 'preparation', 'voting', 'counting', 'final'].map((phase) => isClosed({ phase })), [false, false, false, true, true]);
  assert.equal(rejected({ rejected: { duplicate: 2, malformed: 1 } }), 3);
});

const realFetch = globalThis.fetch;
afterEach(() => {
  globalThis.fetch = realFetch;
});

test('requests stay on the own address, carry the version, and say when the page asks by itself', async () => {
  const sent = [];
  let answer = () => Response.json({ v: 1, ok: true });
  globalThis.fetch = async (path, options) => {
    sent.push([path, options]);
    return answer();
  };
  await ask('/v1/x', { background: true });
  await ask('/v1/y', { body: { a: 1 } });
  assert.deepEqual(sent.map(([path, o]) => [path, o.method, o.body, o.headers['x-zkv-background']]), [
    ['/v1/x', 'GET', undefined, '1'],
    ['/v1/y', 'POST', '{"v":1,"a":1}', undefined],
  ]);
  assert.ok(sent.every(([, o]) => o.credentials === 'same-origin' && o.redirect === 'error'));

  const refused = async (make, code, detail) => {
    answer = make;
    await assert.rejects(ask('/v1/x'), (e) => e.message === code && e.detail === detail);
  };
  await refused(() => Response.json({ v: 1, code: 'conflict', message: 'why' }, { status: 409 }), 'conflict', 'why');
  await refused(() => new Response('<html>', { status: 502 }), 'malformed_answer', undefined);
  await refused(() => new Response('<html>'), 'malformed_answer', undefined);
  await refused(() => Response.json({ v: 2 }), 'malformed_answer', undefined);
  await refused(() => Promise.reject(new TypeError()), 'network_failed', undefined);
});

test('only a whole token of a login link is taken', () => {
  const token = 'ab'.repeat(32);
  assert.equal(loginToken(`#login=${token}`), token);
  for (const bad of ['', '#', '#login=', `#login=${token}0`, `#x=${token}`, `#login=${token.toUpperCase()}`]) assert.equal(loginToken(bad), null);
});
