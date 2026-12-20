// SPDX-License-Identifier: MIT OR Apache-2.0
//
// scripts/config-shell.mjs hands settings to bash with `eval`: it must print only the allowlisted public
// keys, never a secret, and reject any value that could inject shell code.

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { cpSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { EnvFileError } from '../lib/envfile.mjs';
import { SHELL_KEYS, shellExports } from '../config-shell.mjs';
import { NO_CI, ROOT, assertNoLeak, tempRoot } from './helpers.mjs';

test('exports exactly the allowlisted keys, with absolute file paths', (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  const out = shellExports({ root: r.dir, env: NO_CI });
  const keys = out.split('\n').map((l) => l.match(/^export ([A-Z_]+)=/)?.[1]);
  assert.deepEqual(keys, Object.keys(SHELL_KEYS));
  assert.match(out, new RegExp(`^export POSTGRES_PASSWORD_FILE='${r.dir}/secrets/dev/postgres_password'$`, 'm'));
});

test('secrets in .env never reach the output', (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  const secrets = {
    SEPOLIA_PRIVATE_KEY: `0x${randomBytes(32).toString('hex')}`,
    ETHERSCAN_API_KEY: randomBytes(17).toString('hex'),
    SOLANA_RPC_URL: `https://devnet.example.invalid/?api-key=${randomBytes(16).toString('hex')}`,
  };
  writeFileSync(join(r.dir, '.env'), Object.entries(secrets).map(([k, v]) => `${k}=${v}`).join('\n'), { mode: 0o600 });
  assertNoLeak(shellExports({ root: r.dir, env: NO_CI }), secrets);
});

test('values that could inject shell code are rejected without being echoed', (t) => {
  for (const [key, value] of [
    ['POSTGRES_PORT', "5432'; touch /tmp/zkv-pwned; '"],
    ['VOTING_DB_NAME', 'voting$(id)'],
    ['ETH_PROFILE', 'anvil`id`'],
    ['POSTGRES_PASSWORD_FILE', "secrets/dev/x'$(id)'"],
  ]) {
    const r = tempRoot();
    t.after(r.cleanup);
    writeFileSync(join(r.dir, '.env'), `${key}=${value}\n`, { mode: 0o600 });
    assert.throws(() => shellExports({ root: r.dir, env: NO_CI }), (e) => {
      assert.ok(e instanceof EnvFileError);
      assert.ok(e.message.startsWith(`${key}:`));
      assert.ok(!e.message.includes(value));
      return true;
    });
  }
});

test('a repo path with spaces and quotes is quoted correctly for bash', (t) => {
  const r = tempRoot([]);
  t.after(r.cleanup);
  const root = join(r.dir, "it's a dir");
  for (const f of ['.env.example', '.env.ci']) {
    mkdirSync(root, { recursive: true });
    cpSync(join(ROOT, f), join(root, f));
  }
  const out = shellExports({ root, env: NO_CI });
  const p = spawnSync('bash', ['-c', `${out}\nprintf '%s' "$POSTGRES_PASSWORD_FILE"`], { encoding: 'utf8' });
  assert.equal(p.status, 0);
  assert.equal(p.stdout, `${root}/secrets/dev/postgres_password`);
});
