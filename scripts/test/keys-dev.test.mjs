// SPDX-License-Identifier: MIT OR Apache-2.0

import assert from 'node:assert/strict';
import { readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { TARGETS, run } from '../keys-dev.mjs';
import { NO_CI, WITH_CI, assertNoLeak, tempRoot } from './helpers.mjs';

const PATHS = {
  POSTGRES_PASSWORD_FILE: 'secrets/dev/postgres_password',
  VOTING_DB_PASSWORD_FILE: 'secrets/dev/voting_db_password',
  EDEVLET_DB_PASSWORD_FILE: 'secrets/dev/edevlet_db_password',
  GRAFANA_ADMIN_PASSWORD_FILE: 'secrets/dev/grafana_admin_password',
  EDEVLET_MLDSA_SEED_FILE: 'secrets/dev/edevlet-mldsa.seed',
  SERVER_MLDSA_SEED_FILE: 'secrets/dev/server-mldsa.seed',
  DEV_ADMIN_MLDSA_SEED_FILE: 'secrets/dev/admin-mldsa.seed',
  OHTTP_GATEWAY_KEY_FILE: 'secrets/dev/ohttp-gateway.key',
  DEV_SOLANA_SEED_FILE: 'secrets/dev/solana-publisher.seed',
};

async function generate(root, { env = NO_CI, confirm = async () => false } = {}) {
  const lines = [];
  const results = await run({ root, env, log: (l) => lines.push(l), confirm });
  return { results, output: lines.join('\n') };
}

const read = (root) => Object.fromEntries(Object.entries(PATHS).map(([k, p]) => [k, readFileSync(join(root, p))]));

test('keys-dev creates every file with mode 600 in a 700 directory and prints no value', async (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  const { results, output } = await generate(r.dir);
  assert.equal(results.length, TARGETS.length);
  assert.ok(results.every((x) => x.status === 'created'));
  assert.equal(statSync(join(r.dir, 'secrets/dev')).mode & 0o777, 0o700);
  const files = read(r.dir);
  for (const [key, buf] of Object.entries(files)) {
    assert.equal(statSync(join(r.dir, PATHS[key])).mode & 0o777, 0o600, key);
    if (key.endsWith('PASSWORD_FILE')) assert.match(buf.toString('utf8'), /^[A-Za-z0-9_-]{43}$/, key);
    else assert.equal(buf.length, 32, key);
  }
  // Seeds are random: all different.
  assert.equal(new Set(Object.values(files).map((b) => b.toString('hex'))).size, Object.keys(files).length);
  const forms = {};
  for (const [k, b] of Object.entries(files)) {
    forms[`${k} (raw)`] = b.toString('utf8');
    forms[`${k} (hex)`] = b.toString('hex');
    forms[`${k} (base64)`] = b.toString('base64');
  }
  assertNoLeak(output, forms);
});

test('keys-dev never overwrites without confirmation', async (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  await generate(r.dir);
  const before = read(r.dir);
  const { results } = await generate(r.dir, { confirm: async () => false });
  assert.ok(results.every((x) => x.status === 'exists, kept'));
  assert.deepEqual(read(r.dir), before);

  const { results: replaced } = await generate(r.dir, { confirm: async () => true });
  assert.ok(replaced.every((x) => x.status === 'replaced'));
  const after = read(r.dir);
  for (const k of Object.keys(PATHS)) {
    assert.notDeepEqual(after[k], before[k], k);
    assert.equal(statSync(join(r.dir, PATHS[k])).mode & 0o777, 0o600, k);
  }
});

test('keys-dev works in CI from .env.ci', async (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  const { results } = await generate(r.dir, { env: WITH_CI });
  assert.ok(results.every((x) => x.status === 'created'));
});
