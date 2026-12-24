// SPDX-License-Identifier: MIT OR Apache-2.0
//
// What can be checked of the screens without a browser: both languages say everything, every error code has
// a sentence, and the headers computed from the built files.

import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { createTranslator } from 'use-intl/core';
import { inlineScripts, securityHeaders } from '../scripts/headers.mjs';
import { serve } from '../scripts/serve.mjs';
import en from '../messages/en.json' with { type: 'json' };
import tr from '../messages/tr.json' with { type: 'json' };

const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');
const keys = (messages) => Object.entries(messages).flatMap(([s, all]) => Object.keys(all).map((k) => `${s}.${k}`));

test('both languages have the same texts with the same values in them, and none is empty', () => {
  assert.deepEqual(keys(tr), keys(en));
  const values = (text) => [...new Set([...text.matchAll(/\{(\w+)/g)].map((m) => m[1]))].sort();
  for (const key of keys(tr)) {
    const [section, name] = key.split('.');
    assert.ok(tr[section][name].trim() && en[section][name].trim(), key);
    assert.deepEqual(values(tr[section][name]), values(en[section][name]), key);
  }
  // Every text is valid ICU: a broken one would show its key to the voter.
  for (const [locale, messages] of [['tr', tr], ['en', en]]) {
    const onError = (e) => assert.fail(`${locale}: ${e.message}`);
    const t = createTranslator({ locale, messages, onError });
    for (const key of keys(messages)) {
      // `<time>` stands for a time that the screen writes itself.
      t.markup(key, { seconds: 2, count: 2, number: 1, uploaded: 1, done: 1, total: 2, choice: 'A', profile: 'anvil', chain: '1', code: 'x', answer: 'x', ago: 'x', time: () => 'x' });
    }
  }
});

test('every error code of the core and of the screens has a sentence', () => {
  const codes = new Set([...read('../../../crates/wasm/src/error.rs').matchAll(/#\[error\("([a-z_]+)"\)\]/g)].map((m) => m[1]));
  assert.ok(codes.size > 30);
  const folders = ['../src/core/', '../src/ui/', '../../../crates/wasm/js/'];
  for (const folder of folders) {
    for (const file of readdirSync(new URL(folder, import.meta.url))) {
      const source = read(folder + file);
      for (const [, code] of source.matchAll(/(?:failure|new Error|close)\('([a-z_]+)'\)/g)) codes.add(code);
    }
  }
  for (const code of ['another_tab', 'pins_differ', 'worker_failed']) assert.ok(codes.has(code), code);
  assert.deepEqual([...codes].filter((c) => !(c in tr.errors)), []);
});

test('the rejection reasons and progress steps that the screens can get have texts', () => {
  const source = read('../../../crates/api/src/voting.rs');
  for (const name of ['CommitmentRejection', 'BallotRejection']) {
    const body = source.match(new RegExp(`pub enum ${name} \\{([^}]*)\\}`))[1];
    const reasons = [...body.matchAll(/^\s+([A-Z]\w+),/gm)].map((m) => m[1].replace(/(?!^)[A-Z]/g, '_$&').toLowerCase());
    assert.ok(reasons.length >= 5);
    assert.deepEqual(reasons.filter((r) => !(r in tr.rejected)), []);
  }
  const steps = [...read('../src/core/flow.mjs').matchAll(/step: '([a-z_]+)' \}\)/g)].map((m) => m[1]);
  assert.ok(steps.length >= 8);
  assert.deepEqual(steps.filter((s) => !(s in tr.progress)), []);
});

test('the headers allow our own files, the four services and the known inline scripts only', async (t) => {
  const out = mkdtempSync(join(tmpdir(), 'zkv-headers-'));
  t.after(() => rmSync(out, { recursive: true, force: true }));
  mkdirSync(join(out, 'voter'));
  writeFileSync(join(out, 'index.html'), '<script src="/a.js"></script><script>self.x=[1]</script><script async>y()</script>');
  writeFileSync(join(out, '404.html'), '<p>404</p><script>self.x=[1]</script>');
  const services = {
    edevlet: 'https://e.example', edevletAnon: 'https://a.example', voting: 'https://v.example', relay: 'https://r.example',
  };
  const config = { v: 1, adminKey: 'k', edevletKey: 'k', services, verifier: 'https://check.example' };
  writeFileSync(join(out, 'voter/voter-config.json'), JSON.stringify(config));

  assert.deepEqual(inlineScripts(readFileSync(join(out, 'index.html'), 'utf8')), ['self.x=[1]', 'y()']);
  const headers = securityHeaders(out);
  const policy = Object.fromEntries(
    headers['Content-Security-Policy'].split('; ').map((d) => [d.split(' ')[0], d.split(' ').slice(1)]),
  );
  const hash = (body) => `'sha256-${createHash('sha256').update(body).digest('base64')}'`;
  assert.deepEqual(policy['script-src'], ["'self'", "'wasm-unsafe-eval'", ...[hash('self.x=[1]'), hash('y()')].sort()]);
  assert.deepEqual(policy['connect-src'], ["'self'", ...Object.values(services)]);
  // Pictures: our own files and what the page made from checked bytes, never another site's.
  assert.deepEqual(policy['img-src'], ["'self'", 'blob:']);
  assert.deepEqual([policy['default-src'], policy['frame-ancestors']], [["'none'"], ["'none'"]]);
  assert.ok(!/unsafe-inline|'unsafe-eval'|check\.example|\*/.test(headers['Content-Security-Policy']));

  // The server sends them with every file, also with "not found", and serves nothing outside the folder.
  const site = await serve({ out });
  t.after(() => site.close());
  for (const [path, status] of [['/', 200], ['/voter/voter-config.json', 200], ['/none', 404], ['/%2e%2e/%2e%2e/etc/hosts', 404]]) {
    const response = await fetch(site.origin + path);
    assert.equal(response.status, status, path);
    assert.equal(response.headers.get('content-security-policy'), headers['Content-Security-Policy']);
  }
  assert.equal((await fetch(site.origin, { method: 'POST' })).status, 405);

  // `/new` is only for mock elections. There the first visit forgets an earlier run's voter; a later one must
  // not delete this run's.
  assert.equal((await fetch(`${site.origin}/new`)).status, 404);
  const mock = await serve({ out, fresh: true });
  t.after(() => mock.close());
  const cleared = [];
  for (const path of ['/', '/new', '/new', '/']) cleared.push((await fetch(mock.origin + path)).headers.get('clear-site-data'));
  assert.deepEqual(cleared, [null, '"storage"', null, null]);
});
