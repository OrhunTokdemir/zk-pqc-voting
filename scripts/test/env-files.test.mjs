// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The committed env templates: .env.example holds no real secret, .env.ci holds only public values and
// every real ([SIR]) secret is empty in it.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { parseEnv, parseSchema } from '../lib/envfile.mjs';
import { ROOT } from './helpers.mjs';

const ANVIL_PUBLIC_KEY_0 = '0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80';
const schema = parseSchema(readFileSync(join(ROOT, '.env.example'), 'utf8'));
const ci = parseEnv(readFileSync(join(ROOT, '.env.ci'), 'utf8'), '.env.ci');

test('.env.example: every [SIR] value is empty or a file path', () => {
  for (const s of schema.values()) {
    if (s.marked) assert.ok(s.example === '' || s.file, `${s.key} must be empty in .env.example`);
  }
});

test('.env.example: the only private key is the public Anvil test key #0', () => {
  for (const s of schema.values()) {
    if (/PRIVATE_KEY/.test(s.key)) assert.ok(s.example === '' || s.example === ANVIL_PUBLIC_KEY_0, s.key);
  }
});

test('.env.ci: every real secret is empty', () => {
  const secrets = [...schema.values()].filter((s) => s.secret).map((s) => s.key);
  // The groups the plan names explicitly must be among them.
  for (const k of ['SEPOLIA_PRIVATE_KEY', 'SOLANA_PRIVATE_KEY', 'ARWEAVE_JWK_D', 'ETHERSCAN_API_KEY', 'SEPOLIA_RPC_URL', 'SOLANA_RPC_URL', 'GRAFANA_ADMIN_PASSWORD']) {
    assert.ok(secrets.includes(k), `${k} should be marked [SIR] in .env.example`);
  }
  for (const k of secrets) assert.equal(ci.get(k) ?? '', '', `${k} must be empty in .env.ci`);
});

test('.env.ci: same keys as .env.example, CI profiles, public Anvil key only', () => {
  assert.deepEqual([...ci.keys()].sort(), [...schema.keys()].sort());
  assert.equal(ci.get('ETH_PROFILE'), 'anvil');
  assert.equal(ci.get('ARWEAVE_PROFILE'), 'arlocal');
  assert.equal(ci.get('ANVIL_PRIVATE_KEY'), ANVIL_PUBLIC_KEY_0);
  assert.equal(ci.get('MAINNET_BUDGET_ETH'), '0');
  assert.equal(ci.get('ARWEAVE_MAINNET_MAX_AR'), '0');
});
