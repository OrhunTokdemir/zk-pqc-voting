// SPDX-License-Identifier: MIT OR Apache-2.0

import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { EnvFileError, isCI, loadConfig, parseEnv, parseSchema } from '../lib/envfile.mjs';
import { NO_CI, WITH_CI, tempRoot } from './helpers.mjs';

test('parseEnv: plain, quoted, export and empty values', () => {
  const m = parseEnv(['A=1', 'export B=two words', 'C="quoted # not a comment"', "D='single'", 'E=', '# comment', ''].join('\n'));
  assert.deepEqual(Object.fromEntries(m), { A: '1', B: 'two words', C: 'quoted # not a comment', D: 'single', E: '' });
});

test('parse errors carry line and key, never the value', () => {
  const secret = randomBytes(16).toString('hex');
  for (const text of [`${secret}`, `KEY="${secret}`, `KEY=${secret}\nKEY=${secret}`]) {
    assert.throws(() => parseEnv(text, '.env'), (e) => {
      assert.ok(e instanceof EnvFileError);
      assert.ok(!e.message.includes(secret), 'error message must not contain the value');
      return true;
    });
  }
});

test('parseSchema: [SIR] comment blocks mark the keys that follow them', () => {
  const s = parseSchema([
    '# header mentions [SIR] but is followed by a blank line',
    '',
    'PUBLIC=1',
    '# [SIR] a secret',
    '# second comment line of the same block',
    'SECRET_A=',
    'SECRET_B=',
    '# not secret',
    'AFTER=x',
    '# [SIR] seed file',
    'SEED_FILE=secrets/dev/x.seed',
    'PUB_FILE=secrets/dev/x.pub',
  ].join('\n'));
  assert.equal(s.get('PUBLIC').marked, false);
  assert.equal(s.get('SECRET_A').secret, true);
  assert.equal(s.get('SECRET_B').secret, true);
  assert.equal(s.get('AFTER').marked, false);
  assert.equal(s.get('SEED_FILE').secret, false);
  assert.equal(s.get('SEED_FILE').secretFile, true);
  assert.equal(s.get('PUB_FILE').secretFile, false);
});

test('isCI recognises CI and GITHUB_ACTIONS', () => {
  assert.equal(isCI({ CI: 'true' }), true);
  assert.equal(isCI({ GITHUB_ACTIONS: 'true' }), true);
  assert.equal(isCI({}), false);
});

test('loadConfig: .env overlays the defaults outside CI', (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  assert.equal(loadConfig({ root: r.dir, env: NO_CI }).source, '.env.example');
  writeFileSync(join(r.dir, '.env'), 'ANVIL_PORT=9545\n', { mode: 0o600 });
  const c = loadConfig({ root: r.dir, env: NO_CI });
  assert.equal(c.source, '.env');
  assert.equal(c.values.get('ANVIL_PORT'), '9545');
  assert.equal(c.values.get('POSTGRES_PORT'), '5432');
});

test('loadConfig: in CI the .env file is never opened', (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  // A .env that cannot even be parsed: if CI opened it, loadConfig would throw.
  writeFileSync(join(r.dir, '.env'), 'this is not an env file\n', { mode: 0o600 });
  assert.throws(() => loadConfig({ root: r.dir, env: NO_CI }), EnvFileError);
  const c = loadConfig({ root: r.dir, env: WITH_CI });
  assert.equal(c.source, '.env.ci');
});

test('loadConfig: in CI only the anvil and arlocal profiles are accepted', (t) => {
  for (const [key, bad] of [['ETH_PROFILE', 'sepolia'], ['ETH_PROFILE', 'mainnet'], ['ARWEAVE_PROFILE', 'turbo-dev'], ['ARWEAVE_PROFILE', 'arweave-mainnet']]) {
    const r = tempRoot(['.env.example']);
    t.after(r.cleanup);
    writeFileSync(join(r.dir, '.env.ci'), `${key}=${bad}\n`);
    assert.throws(() => loadConfig({ root: r.dir, env: WITH_CI }), /may only be/);
  }
});
