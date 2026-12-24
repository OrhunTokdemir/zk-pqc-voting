// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Both languages say everything, every word the services can send has a sentence, and the build's headers
// allow the panel's own files and address only.

import assert from 'node:assert/strict';
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { createTranslator } from 'use-intl/core';
import { writeHeaders } from '../scripts/headers.mjs';
import en from '../messages/en.json' with { type: 'json' };
import tr from '../messages/tr.json' with { type: 'json' };

const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');
const keys = (messages) => Object.entries(messages).flatMap(([s, all]) => Object.keys(all).map((k) => `${s}.${k}`));
const snake = (name) => name.replace(/(?!^)[A-Z]/g, '_$&').toLowerCase();
/** The variants of a Rust enum without data, as the JSON interface writes them. */
const variants = (path, name) => [...read(path).match(new RegExp(`pub enum ${name} \\{([^}]*)\\}`))[1].matchAll(/^\s+([A-Z]\w+),/gm)].map((m) => snake(m[1]));

test('both languages have the same texts with the same values in them, and none is empty', () => {
  assert.deepEqual(keys(tr), keys(en));
  const values = (text) => [...new Set([...text.matchAll(/\{(\w+)[,}]/g)].map((m) => m[1]))].sort();
  for (const key of keys(tr)) {
    const [section, name] = key.split('.');
    assert.ok(tr[section][name].trim() && en[section][name].trim(), key);
    assert.deepEqual(values(tr[section][name]), values(en[section][name]), key);
  }
  const given = { count: 2, number: 1, most: 3, minutes: 5, min: 18, max: 65, done: 1, files: 2, uploaded: 1, total: 2, what: 'x', name: 'x', role: 'x', phase: 'x', group: '8', profile: 'anvil', code: 'x', date: '2026-12-20', duration: '5 s', hours: 1, seconds: 5, time: () => '12:00', step: () => '0,1' };
  for (const [locale, messages] of [['tr', tr], ['en', en]]) {
    const t = createTranslator({ locale, messages, onError: (e) => assert.fail(`${locale}: ${e.message}`) });
    for (const key of keys(messages)) t.markup(key, given);
  }
});

test('every word of the services has a text', () => {
  const missing = (section, names, prefix = '') => names.filter((n) => !(`${prefix}${n}` in tr[section]));
  const api = '../../../crates/api/src/';
  const codes = variants(`${api}lib.rs`, 'ErrorCode');
  assert.equal(codes.length, 11);
  assert.deepEqual(missing('errors', codes), []);
  const reasons = ['CommitmentRejection', 'BallotRejection'].flatMap((name) => variants(`${api}voting.rs`, name));
  assert.ok(reasons.length >= 10);
  assert.deepEqual(missing('reasons', reasons), []);
  assert.deepEqual(missing('phase', variants(`${api}voting.rs`, 'ElectionPhase')), []);
  assert.deepEqual(missing('kind', variants(`${api}publication.rs`, 'Kind').map((k) => k.replace('_', '-'))), []);
  const jobs = [...read('../../../crates/db/src/queue.rs').matchAll(/Self::\w+ => "([a-z_]+)"/g)].map((m) => m[1]);
  assert.equal(jobs.length, 5);
  assert.deepEqual(missing('jobs', jobs, 'kind_'), []);
  const actions = [...read('../../../crates/db/src/audit.rs').matchAll(/Self::\w+ => "([a-z_]+)"/g)].map((m) => m[1]);
  assert.equal(actions.length, 13);
  assert.deepEqual(missing('audit', actions, 'action_'), []);
  const kinds = variants('../../admin-cli/src/flow.rs', 'Kind').map((k) => k.replace('_', '-'));
  assert.equal(kinds.length, 4);
  for (const prefix of ['kind_', 'open_', 'title_', 'confirm_', 'signed_']) assert.deepEqual(missing('sign', kinds, prefix), []);
});

test('every error and every problem the panel itself can name has a sentence', () => {
  const found = new Set();
  for (const folder of ['../src/core/', '../src/ui/']) {
    for (const file of readdirSync(new URL(folder, import.meta.url))) {
      for (const [, code] of read(folder + file).matchAll(/(?:Refused|new Error)\('([a-z_]+)'|message: '([a-z_]+)'/g)) if (code) found.add(code);
    }
  }
  assert.ok(found.size >= 4);
  assert.deepEqual([...found, 'link_used'].filter((c) => !(c in tr.errors)), []);
  const problems = [...read('../src/core/draft.mjs').matchAll(/(?:code: |say\()'([a-z_]+)'/g)].map((m) => m[1]);
  assert.ok(problems.length >= 12);
  assert.deepEqual(problems.filter((p) => !(`problem_${p}` in tr.wizard)), []);
});

test('the headers allow the panel itself and nothing else', (t) => {
  const out = mkdtempSync(join(tmpdir(), 'zkv-panel-'));
  t.after(() => rmSync(out, { recursive: true, force: true }));
  writeFileSync(join(out, 'index.html'), '<script>self.x=[1]</script>');
  const headers = writeHeaders(out);
  assert.deepEqual(JSON.parse(readFileSync(join(out, 'headers.json'), 'utf8')), headers);
  const policy = headers['Content-Security-Policy'];
  // `admin-cli panel` starts only with a policy that begins like this.
  assert.ok(policy.startsWith("default-src 'none'; "));
  assert.match(policy, /script-src 'self' 'sha256-[^']+';/);
  assert.match(policy, /connect-src 'self';/);
  assert.match(policy, /worker-src 'none';/);
  assert.ok(!/unsafe|http|\*/.test(policy), policy);
});
