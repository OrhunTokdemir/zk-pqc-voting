// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Writing .env (scripts/lib/envfile.mjs `applyChanges`, `updateEnvFile`; task.md Faz 13): only the KEY= lines
// that change are touched and every other byte stays; a missing .env starts from .env.example; the result is
// mode 0600 and no temporary file is left behind; what is written reads back exactly; the CI and end-to-end
// layers are never written; no error message carries a value.

import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { chmodSync, existsSync, readdirSync, readFileSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { applyChanges, EnvFileError, formatValue, parseEnv, updateEnvFile } from '../lib/envfile.mjs';
import { NO_CI, ROOT, WITH_CI, tempRoot } from './helpers.mjs';

const SAMPLE = [
  '# A comment with KEY=value inside it, which is not a line to change',
  '',
  'APP_ENV=dev',
  'export ETH_PROFILE=anvil',
  '  # an indented comment',
  'SEPOLIA_RPC_URL=',
  "QUOTED='kept as it is'",
  'LAST=1',
  '',
].join('\n');

const mode = (p) => (statSync(p).mode & 0o777).toString(8);

test('only the changed lines change; comments, blanks, order, quotes and export prefixes stay', () => {
  const { text, changed } = applyChanges(SAMPLE, { set: { ETH_PROFILE: 'sepolia', APP_ENV: 'dev' } });
  assert.deepEqual(changed, ['ETH_PROFILE']); // APP_ENV had that value already
  const before = SAMPLE.split('\n');
  const after = text.split('\n');
  assert.equal(after.length, before.length);
  for (let i = 0; i < before.length; i += 1) {
    if (i === 3) assert.equal(after[i], 'export ETH_PROFILE=sepolia');
    else assert.equal(after[i], before[i], `line ${i + 1} changed`);
  }
});

test('a missing key is appended; replace keeps the place; remove deletes the line', () => {
  const { text, changed } = applyChanges(SAMPLE, {
    set: { NEW_KEY: 'x' },
    replace: { SEPOLIA_RPC_URL: ['SEPOLIA_RPC_FILE', 'secrets/x'] },
    remove: ['QUOTED'],
  });
  assert.deepEqual(changed.sort(), ['NEW_KEY', 'QUOTED', 'SEPOLIA_RPC_FILE', 'SEPOLIA_RPC_URL'].sort());
  const lines = text.split('\n');
  assert.equal(lines[5], 'SEPOLIA_RPC_FILE=secrets/x');
  assert.ok(!text.includes('QUOTED='));
  assert.ok(text.endsWith('LAST=1\nNEW_KEY=x\n'));
  // A replacement whose old key is absent sets the new key.
  assert.match(applyChanges('A=1\n', { replace: { GONE: ['B', '2'] } }).text, /^A=1\nB=2\n$/);
  // Appending to text without a final newline keeps the last line whole.
  assert.equal(applyChanges('A=1', { set: { B: '2' } }).text, 'A=1\nB=2\n');
});

test('Windows line endings are kept on the lines that change', () => {
  const { text } = applyChanges('# c\r\nA=1\r\nB=2\r\n', { set: { A: '3' } });
  assert.equal(text, '# c\r\nA=3\r\nB=2\r\n');
});

test('values read back exactly, whatever they contain (spaces, #, =, quotes, non-ASCII)', () => {
  const tricky = [
    '', 'plain', 'has space inside', ' leading', 'trailing ', '#not-a-comment', 'a=b=c', "it's", '"double"',
    "'single'", 'https://x.example/v2/abc?k=1&b=2', 'çğıöşü ÇĞİÖŞÜ', `0x${randomBytes(32).toString('hex')}`,
  ];
  for (const v of tricky) {
    const { text } = applyChanges('K=old\n', { set: { K: v } });
    assert.equal(parseEnv(text).get('K'), v, JSON.stringify(v));
  }
});

test('values that cannot be written are refused without being echoed', () => {
  const secret = randomBytes(12).toString('hex');
  for (const v of [`${secret}\nX=1`, `${secret}\r`, `'${secret}"`, `a${secret}\0`]) {
    assert.throws(() => formatValue('K', v), (e) => e instanceof EnvFileError && e.message.startsWith('K:') && !e.message.includes(secret));
  }
  // Bad keys, duplicate keys, a key changed twice: refused before anything is written, no value echoed.
  assert.throws(() => applyChanges('A=1\n', { set: { [`lower${secret}`]: 'x' } }), (e) => !e.message.includes(secret));
  assert.throws(() => applyChanges(`A=${secret}\nA=2\n`, { set: { B: '1' } }), (e) => /more than once/.test(e.message) && !e.message.includes(secret));
  assert.throws(() => applyChanges('A=1\n', { set: { A: '2' }, remove: ['A'] }), /changed twice/);
  assert.throws(() => applyChanges('A=1\nB=2\n', { replace: { A: ['B', '3'] } }), /already in/);
});

test('updateEnvFile: a missing .env starts from .env.example, every other line identical; mode 0600', (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  const { created, changed } = updateEnvFile(r.dir, { set: { ETHERSCAN_API_KEY: 'x' } }, NO_CI);
  assert.equal(created, true);
  assert.deepEqual(changed, ['ETHERSCAN_API_KEY']);
  const example = readFileSync(join(ROOT, '.env.example'), 'utf8').split('\n');
  const written = readFileSync(join(r.dir, '.env'), 'utf8').split('\n');
  assert.equal(written.length, example.length);
  const diff = example.map((l, i) => (l === written[i] ? null : i)).filter((i) => i !== null);
  assert.deepEqual(diff.map((i) => written[i]), ['ETHERSCAN_API_KEY=x']);
  assert.equal(mode(join(r.dir, '.env')), '600');
  assert.deepEqual(readdirSync(r.dir).filter((f) => f.startsWith('.env.tmp')), []);
});

test('updateEnvFile: an open .env becomes 0600; no change leaves the file untouched', (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  const env = join(r.dir, '.env');
  writeFileSync(env, SAMPLE);
  chmodSync(env, 0o644);
  const ino = statSync(env).ino;
  assert.deepEqual(updateEnvFile(r.dir, { set: { APP_ENV: 'dev' } }, NO_CI).changed, []);
  assert.equal(statSync(env).ino, ino); // not rewritten
  updateEnvFile(r.dir, { set: { APP_ENV: 'test' } }, NO_CI);
  assert.equal(mode(env), '600');
  assert.equal(readFileSync(env, 'utf8'), SAMPLE.replace('APP_ENV=dev', 'APP_ENV=test'));
});

test('updateEnvFile: a linked .env, the CI layer and the end-to-end layer are refused', (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  writeFileSync(join(r.dir, 'elsewhere'), 'A=1\n', { mode: 0o600 });
  symlinkSync(join(r.dir, 'elsewhere'), join(r.dir, '.env'));
  assert.throws(() => updateEnvFile(r.dir, { set: { A: '2' } }, NO_CI), /not a regular file/);
  assert.equal(readFileSync(join(r.dir, 'elsewhere'), 'utf8'), 'A=1\n');
  const r2 = tempRoot();
  t.after(r2.cleanup);
  assert.throws(() => updateEnvFile(r2.dir, { set: { A: '2' } }, WITH_CI), /never written/);
  assert.throws(() => updateEnvFile(r2.dir, { set: { A: '2' } }, { ...NO_CI, ZKV_CONFIG: 'e2e' }), /never written/);
  // The demo replaces some lines of .env for one run only: nothing of that may end up in the file.
  assert.throws(() => updateEnvFile(r2.dir, { set: { A: '2' } }, { ...NO_CI, ZKV_CONFIG: 'demo-sepolia' }), /never written/);
  assert.equal(existsSync(join(r2.dir, '.env')), false);
});

test('setting every key of .env.example to its own value changes nothing', () => {
  const text = readFileSync(join(ROOT, '.env.example'), 'utf8');
  const all = Object.fromEntries(parseEnv(text, '.env.example'));
  const out = applyChanges(text, { set: all }, '.env.example');
  assert.deepEqual(out.changed, []);
  assert.equal(out.text, text);
});
