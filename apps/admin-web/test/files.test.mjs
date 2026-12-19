// SPDX-License-Identifier: MIT OR Apache-2.0
//
// What leaves the panel as a file, and what a copied election brings along.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { copied, lacksPictures, problems, request } from '../src/core/draft.mjs';
import { resultCsv, resultJson, resultName } from '../src/core/files.mjs';

const WORDS = { number: 'Sıra', choice: 'Seçenek', votes: 'Oy', blank: 'Boş oy' };
const candidate = (number, name, image = null) => ({ number, name, description: `${name}\nikinci satır`, image });

test('the table opens in a spreadsheet, and no name in it runs as a formula', () => {
  const names = ['Ayşe; "Deneme"', '=1+1', '+90', '-1', '@x', '＝1', 'A=B'];
  const manifest = { candidates: names.map((name, i) => candidate(i + 1, name)) };
  const text = resultCsv(manifest, [4, 2, 0, 0, 0, 0, 1, 7], WORDS);
  // UTF-8's byte order mark first.
  assert.deepEqual([...Buffer.from(text, 'utf8').subarray(0, 3)], [0xef, 0xbb, 0xbf]);
  assert.deepEqual(text.slice(1).split('\r\n'), [
    '"Sıra";"Seçenek";"Oy"',
    '1;"Ayşe; ""Deneme""";4',
    `2;"'=1+1";2`,
    `3;"'+90";0`,
    `4;"'-1";0`,
    `5;"'@x";0`,
    `6;"'＝1";0`,
    '7;"A=B";1',
    ';"Boş oy";7',
    '',
  ]);
});

test('the signed result is the same object that the services exchange', () => {
  const signed = { statement: { election_id: 'ab', tally: [1, 2], receipt_commitment: 'cd' }, signature: 'c2ln' };
  assert.deepEqual(JSON.parse(resultJson(signed)), signed);
  assert.equal(resultName('ab12cd34'.repeat(7), 'json'), 'result-ab12cd34.json');
});

test('a copy brings everything but the schedule, which has to be chosen', () => {
  const manifest = {
    name: 'Eski', candidates: [candidate(1, 'A', 'digest'), candidate(2, 'B')], blank_vote: false, tree_depth: 7,
    voter_criteria: { min_age: 18, max_age: 30, provinces: [6, 34] },
    schedule: { registration_cutoff: 1, preparation_start: 1, preparation_end: 2, voting_start: 2, voting_end: 3 },
    proof_profile: { babybear4: { group_size: 8 } },
  };
  const images = [{ number: 1, data: 'AAAA' }];
  const form = copied(manifest, images);
  const now = 1_800_000_000;
  assert.deepEqual(problems('ballot', form, now), []);
  assert.deepEqual(problems('voters', form, now), []);
  assert.deepEqual(problems('schedule', form, now).map((p) => p.field), ['at', 'preparation', 'pause', 'voting']);
  const { schedule, ...rest } = request(form);
  assert.ok(Object.values(schedule).every((at) => at === null));
  assert.deepEqual(rest, {
    name: 'Eski',
    candidates: [{ name: 'A', description: 'A\nikinci satır', image: 'AAAA' }, { name: 'B', description: 'B\nikinci satır', image: null }],
    blank_vote: false, voter_criteria: manifest.voter_criteria, tree_depth: 7, proof_profile: 'babybear4',
  });
  // The profile comes along as the name a draft asks for (the server sets the group size again).
  assert.equal(request(copied({ ...manifest, proof_profile: 'babybear8' }, images)).proof_profile, 'babybear8');
  assert.equal(form.candidates[0].image.bytes, 3);
  assert.equal(copied({ ...manifest, voter_criteria: { min_age: 0, max_age: null, provinces: [] } }, []).max_age, '');
  assert.equal(lacksPictures(manifest, images), false);
  assert.equal(lacksPictures(manifest, []), true);
});
