// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The committed env templates: .env.example holds no real secret, .env.ci holds only public values and
// every real ([SIR]) secret is empty in it.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { parseEnv, parseSchema } from '../lib/envfile.mjs';
import { WALLETS } from '../lib/wallets.mjs';
import { ROOT } from './helpers.mjs';

const ANVIL_PUBLIC_KEY_0 = '0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80';
const schema = parseSchema(readFileSync(join(ROOT, '.env.example'), 'utf8'));
const ci = parseEnv(readFileSync(join(ROOT, '.env.ci'), 'utf8'), '.env.ci');
const e2e = parseEnv(readFileSync(join(ROOT, '.env.e2e'), 'utf8'), '.env.e2e');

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
  for (const k of ['SEPOLIA_PRIVATE_KEY_FILE', 'SOLANA_PRIVATE_KEY_FILE', 'ARWEAVE_JWK_FILE', 'ETHERSCAN_API_KEY', 'SEPOLIA_RPC_URL', 'SOLANA_RPC_URL']) {
    assert.ok(secrets.includes(k), `${k} should be marked [SIR] in .env.example`);
  }
  for (const k of secrets) assert.equal(ci.get(k) ?? '', '', `${k} must be empty in .env.ci`);
});

// Wallet keys live in files of their own (docs/decisions.md "Faz 13"); their old .env lines are gone.
test('.env.example and .env.ci: no wallet key line, only the wallet file paths', () => {
  for (const w of WALLETS) {
    assert.ok(schema.get(w.key)?.secretFile, `${w.key} should be a secret file path`);
    for (const l of w.legacy) {
      assert.ok(!schema.has(l), `${l} must not be in .env.example`);
      assert.ok(!ci.has(l), `${l} must not be in .env.ci`);
    }
  }
});

test('.env.ci: same keys as .env.example, CI profiles, public Anvil key only', () => {
  assert.deepEqual([...ci.keys()].sort(), [...schema.keys()].sort());
  assert.equal(ci.get('ETH_PROFILE'), 'anvil');
  assert.equal(ci.get('ARWEAVE_PROFILE'), 'arlocal');
  assert.equal(ci.get('ANVIL_PRIVATE_KEY'), ANVIL_PUBLIC_KEY_0);
  assert.equal(ci.get('MAINNET_BUDGET_ETH'), '0');
  assert.equal(ci.get('ARWEAVE_MAINNET_MAX_AR'), '0');
});

test('.env.e2e: known keys only, no secret, dev profile on anvil + arlocal, own schema and ports', () => {
  for (const k of e2e.keys()) assert.ok(schema.has(k), `${k} is not in .env.example`);
  // A real secret has no place in a committed file: none of them is set here, not even to an empty value.
  for (const s of schema.values()) if (s.secret) assert.ok(!e2e.has(s.key), `${s.key} must not appear in .env.e2e`);
  assert.equal(e2e.get('APP_ENV'), 'dev');
  assert.equal(e2e.get('ETH_PROFILE'), 'anvil');
  assert.equal(e2e.get('ARWEAVE_PROFILE'), 'arlocal');
  assert.equal(e2e.get('ANVIL_PRIVATE_KEY'), ANVIL_PUBLIC_KEY_0);
  // Never the development data: the end-to-end test resets its own schema.
  assert.equal(e2e.get('VOTING_DB_SCHEMA'), 'e2e');
  assert.equal(e2e.get('EDEVLET_DB_SCHEMA'), 'e2e');
  // Its listeners never collide with a running `make dev` (the .env.example defaults).
  for (const k of [...e2e.keys()].filter((key) => key.endsWith('_PORT'))) {
    assert.notEqual(e2e.get(k), schema.get(k).example, `${k} must differ from the .env.example default`);
  }
});

test('.env.ci: not the dev profile (the single-machine conveniences stay off)', () => {
  assert.equal(ci.get('APP_ENV'), 'ci');
  assert.equal(ci.get('RELAY_RATE_EXEMPT_ADDRS'), '');
  assert.equal(ci.get('EDEVLET_RATE_EXEMPT_ADDRS'), '');
});
