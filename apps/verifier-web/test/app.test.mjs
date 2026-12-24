// SPDX-License-Identifier: MIT OR Apache-2.0
//
// What can be checked of the verifier page without a browser: its settings, the voter's link, the HTTP rules,
// the headers computed from the built files, and that both languages say everything the checks can report.

import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { createTranslator } from 'use-intl/core';
import { allowedOrigins, parseConfig, RECOUNT_BYTES } from '../src/core/config.mjs';
import { parseInput, parseLink, takeLink } from '../src/core/link.mjs';
import { createNet, MAX_ITEM } from '../src/core/net.mjs';
import { securityHeaders } from '../scripts/headers.mjs';
import { serve } from '../scripts/serve.mjs';
import en from '../messages/en.json' with { type: 'json' };
import tr from '../messages/tr.json' with { type: 'json' };

const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');
/** Every key, `section.name`. */
const keys = (messages) => Object.entries(messages).flatMap(([s, all]) => Object.keys(all).map((k) => `${s}.${k}`));
/** The variants of a Rust enum, in kebab case as serde writes them. */
const variants = (source, name) => {
  const body = source.match(new RegExp(`pub enum ${name} \\{([\\s\\S]*?)\\n\\}`))[1];
  return [...body.matchAll(/^\s{4}([A-Z]\w*)[,{\s]/gm)].map((m) => m[1].replace(/[A-Z]/g, (c, i) => `${i ? '-' : ''}${c.toLowerCase()}`));
};

const GOOD = { v: 1, adminKey: 'a2V5', gateway: 'https://arweave.net', node: 'https://node.example/v1' };

test('the settings: https anywhere, plain http on this machine only, nothing secret in an address', () => {
  assert.deepEqual(parseConfig(GOOD), {
    adminKey: 'a2V5', gateway: 'https://arweave.net', node: 'https://node.example/v1', recountBytes: RECOUNT_BYTES,
  });
  assert.equal(parseConfig({ ...GOOD, node: undefined }).node, null);
  assert.equal(parseConfig({ ...GOOD, gateway: 'http://127.0.0.1:1984/' }).gateway, 'http://127.0.0.1:1984');
  for (const bad of [
    null,
    { ...GOOD, v: 2 },
    { ...GOOD, extra: 1 },
    { ...GOOD, adminKey: '' },
    { ...GOOD, gateway: 'http://arweave.net' },
    { ...GOOD, gateway: 'https://arweave.net/sub' },
    { ...GOOD, gateway: 'arweave.net' },
    { ...GOOD, node: 'https://user:pass@node.example' },
    { ...GOOD, node: 'https://node.example/?key=x' },
    { ...GOOD, node: 'http://node.example' },
    { ...GOOD, recountBytes: -1 },
    { ...GOOD, recountBytes: 1.5 },
  ]) {
    assert.throws(() => parseConfig(bad), /bad_config/, JSON.stringify(bad));
  }
});

test('the page may ask the gateway, its subdomains and the node, nothing else', () => {
  assert.deepEqual(allowedOrigins(parseConfig(GOOD)), ['https://arweave.net', 'https://*.arweave.net', 'https://node.example']);
  // A gateway on this machine has no subdomains to hand items out from.
  const local = parseConfig({ ...GOOD, gateway: 'http://127.0.0.1:1984', node: 'http://127.0.0.1:8545' });
  assert.deepEqual(allowedOrigins(local), ['http://127.0.0.1:1984', 'http://127.0.0.1:8545']);
  assert.deepEqual(allowedOrigins({ ...local, node: null }), ['http://127.0.0.1:1984']);
});

test('the link: read once, then gone from the address bar and from this entry of the history', () => {
  const election = 'ab'.repeat(28);
  const nullifier = 'cd'.repeat(32);
  assert.deepEqual(parseLink(`#e=${election}&n=${nullifier}`), { election, nullifier });
  assert.deepEqual(parseLink(`#e=${election}`), { election, nullifier: null });
  assert.equal(parseLink('#n=x'), null);
  assert.equal(parseLink(''), null);
  // What a person pastes.
  assert.deepEqual(parseInput(` https://verify.example/verify#e=${election}&n=${nullifier} `), { election, nullifier });
  assert.deepEqual(parseInput(`e=${election}`), { election, nullifier: null });
  assert.deepEqual(parseInput(election), { election, nullifier: null });
  assert.equal(parseInput('  '), null);

  const replaced = [];
  const location = { hash: `#e=${election}&n=${nullifier}`, pathname: '/verify' };
  const history = { state: { x: 1 }, replaceState: (...a) => replaced.push(a) };
  assert.deepEqual(takeLink({ location, history }), { election, nullifier });
  assert.deepEqual(replaced, [[{ x: 1 }, '', '/verify']]);
  // Without a fragment nothing is changed.
  assert.equal(takeLink({ location: { hash: '', pathname: '/' }, history }), null);
  assert.equal(replaced.length, 1);
});

/** A fake `fetch` answering with `answers` in turn (the last one again), and every request it got. */
function fakeFetch(answers) {
  const asked = [];
  const fetch = async (url, options) => {
    asked.push({ url, options });
    const next = answers[Math.min(asked.length, answers.length) - 1];
    if (next instanceof Error) throw next;
    const [status, body = ''] = next;
    return new Response(status === 204 ? null : body, { status });
  };
  return { fetch, asked };
}
const noWait = async () => {};
const SETTINGS = { gateway: 'https://gw.example', node: 'https://node.example/v2/secret-key' };

test('HTTP: only 200 is an answer; passing failures are tried three times, refusals once', async () => {
  let f = fakeFetch([[503], [202, 'Pending'], [200, 'item']]);
  let net = createNet(SETTINGS, { fetch: f.fetch, wait: noWait });
  assert.deepEqual(await net.item('abc'), new TextEncoder().encode('item'));
  assert.equal(f.asked.length, 3);
  assert.equal(f.asked[0].url, 'https://gw.example/abc');
  // Every request: no cookie, no address of the page, nothing kept in the cache.
  for (const { options } of f.asked) {
    assert.equal(options.credentials, 'omit');
    assert.equal(options.referrerPolicy, 'no-referrer');
    assert.equal(options.cache, 'no-store');
  }

  f = fakeFetch([[404]]);
  net = createNet(SETTINGS, { fetch: f.fetch, wait: noWait });
  await assert.rejects(net.item('abc'), { message: 'HTTP 404' });
  assert.equal(f.asked.length, 1);

  // Searches and the node do not follow redirects; an item may (to the gateway's subdomain).
  f = fakeFetch([[200, '{}']]);
  net = createNet(SETTINGS, { fetch: f.fetch, wait: noWait });
  await net.graphql('{"q":1}');
  await net.rpc('{"m":1}');
  await net.item('x');
  assert.deepEqual(f.asked.map((a) => [a.url, a.options.method, a.options.redirect]), [
    ['https://gw.example/graphql', 'POST', 'error'],
    ['https://node.example/v2/secret-key', 'POST', 'error'],
    ['https://gw.example/x', undefined, 'follow'],
  ]);
});

test('HTTP: no message names an address, an oversized answer is cut, no node means no request', async () => {
  const f = fakeFetch([new TypeError('Failed to fetch https://node.example/v2/secret-key')]);
  let net = createNet(SETTINGS, { fetch: f.fetch, wait: noWait });
  const error = await net.rpc('{}').catch((e) => e);
  assert.equal(error.message, 'could not connect');
  assert.equal(f.asked.length, 3);

  net = createNet(SETTINGS, { fetch: fakeFetch([[200, 'x'.repeat(MAX_ITEM + 1)]]).fetch, wait: noWait });
  await assert.rejects(net.item('big'), { message: 'the answer is too large' });

  const none = fakeFetch([[200, '{}']]);
  net = createNet({ ...SETTINGS, node: null }, { fetch: none.fetch, wait: noWait });
  await assert.rejects(net.rpc('{}'), (e) => !/https?:/.test(e.message));
  assert.equal(none.asked.length, 0);
});

test('both languages have the same texts with the same values in them, and none is empty', () => {
  assert.deepEqual(keys(tr), keys(en));
  const values = (text) => [...new Set([...text.matchAll(/\{(\w+)/g)].map((m) => m[1]))].sort();
  for (const key of keys(tr)) {
    const [section, name] = key.split('.');
    assert.ok(tr[section][name].trim() && en[section][name].trim(), key);
    assert.deepEqual(values(tr[section][name]), values(en[section][name]), key);
  }
  // Every text is valid ICU: a broken one would show its key to the reader.
  const given = { choice: 'A', receipt: 'A', listed: 'B', ballots: 3, megabytes: 1, done: 1, total: 2, code: 'x', file: 'receipt.json' };
  for (const [locale, messages] of [['tr', tr], ['en', en]]) {
    const t = createTranslator({ locale, messages, onError: (e) => assert.fail(`${locale}: ${e.message}`) });
    for (const key of keys(messages)) t(key, given);
  }
});

test('every check, every problem and every error the verifier can report has a sentence', () => {
  const lib = read('../../../crates/verify/src/lib.rs');
  const checks = variants(lib, 'CheckId');
  assert.ok(checks.includes('ethereum-nullifiers') && checks.length >= 10);
  assert.deepEqual(checks.filter((c) => !(c in tr.check)), []);
  const problems = variants(lib, 'Problem');
  assert.ok(problems.includes('invalid-proof') && problems.length >= 9);
  assert.deepEqual(problems.filter((p) => !(p in tr.problem)), []);
  for (const status of variants(lib, 'Status')) assert.ok(status in tr.status, status);

  const codes = new Set(['worker_failed', 'worker_ended']);
  for (const [, code] of read('../../../crates/verify-wasm/src/lib.rs').matchAll(/JsError::new\("([a-z_]+)"\)/g)) codes.add(code);
  for (const file of ['../src/core/worker.mjs', '../src/core/config.mjs', '../src/ui/verify.jsx']) {
    for (const [, code] of read(file).matchAll(/(?:failure|new Error)\('([a-z_]+)'\)/g)) codes.add(code);
  }
  assert.ok(codes.has('receipt_signature') && codes.has('bad_link'));
  assert.deepEqual([...codes].filter((c) => !(c in tr.errors)), []);
});

test('the headers allow our own files, the gateway and the node, and the known inline scripts only', async (t) => {
  const out = mkdtempSync(join(tmpdir(), 'zkv-verifier-headers-'));
  t.after(() => rmSync(out, { recursive: true, force: true }));
  mkdirSync(join(out, 'verifier'));
  writeFileSync(join(out, 'index.html'), '<script src="/a.js"></script><script>self.x=[1]</script>');
  writeFileSync(join(out, 'verify.html'), '<p>verify</p>');
  writeFileSync(join(out, '404.html'), '<p>404</p>');
  writeFileSync(join(out, 'verifier/verifier-config.json'), JSON.stringify(GOOD));

  const headers = securityHeaders(out);
  const policy = Object.fromEntries(headers['Content-Security-Policy'].split('; ').map((d) => [d.split(' ')[0], d.split(' ').slice(1)]));
  assert.deepEqual(policy['connect-src'], ["'self'", 'https://arweave.net', 'https://*.arweave.net', 'https://node.example']);
  assert.deepEqual(policy['worker-src'], ["'self'"]);
  assert.ok(policy['script-src'].includes("'wasm-unsafe-eval'"));
  assert.deepEqual([policy['default-src'], policy['frame-ancestors'], policy['form-action']], [["'none'"], ["'none'"], ["'none'"]]);
  assert.ok(!/unsafe-inline|'unsafe-eval'|\s\*(\s|;|$)/.test(headers['Content-Security-Policy']));
  assert.equal(headers['Referrer-Policy'], 'no-referrer');

  // The voter's link reaches the server as `/verify` only; the server sends the headers with every file.
  const site = await serve({ out });
  t.after(() => site.close());
  for (const [path, status, body] of [['/', 200, 'self.x'], ['/verify', 200, 'verify'], ['/verify.html', 200, 'verify'], ['/none', 404, '404'], ['/%2e%2e/%2e%2e/etc/hosts', 404, '404']]) {
    const response = await fetch(site.origin + path);
    assert.equal(response.status, status, path);
    assert.match(await response.text(), new RegExp(body.replace('.', '\\.')), path);
    assert.equal(response.headers.get('content-security-policy'), headers['Content-Security-Policy']);
  }
  assert.equal((await fetch(site.origin, { method: 'POST' })).status, 405);
});
