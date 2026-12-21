// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Wallet keys in files of their own (scripts/lib/wallets.mjs, scripts/wallets-migrate.mjs; docs/decisions.md
// "Faz 13"): a file is read only when it is a private regular file; an old .env line is refused, never used;
// `make wallets-migrate` moves the old lines into 0600 files, changes no other line of .env, replaces nothing
// and never prints a value. Every key here is generated at run time; none is real.

import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { chmodSync, existsSync, mkdirSync, readFileSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { ed25519 } from '@noble/curves/ed25519.js';
import { base58, base64url } from '@scure/base';
import { loadConfig } from '../lib/envfile.mjs';
import { arweaveShape, createSecretFile, readWalletText, sepoliaShape, solanaShape } from '../lib/wallets.mjs';
import { run as migrate } from '../wallets-migrate.mjs';
import { NO_CI, WITH_CI, assertNoLeak, tempRoot } from './helpers.mjs';

const mode = (p) => (statSync(p).mode & 0o777).toString(8);
const b64u = (n) => base64url.encode(randomBytes(n)).replace(/=+$/, '');
const sepoliaKey = () => `0x${randomBytes(32).toString('hex')}`;
function solanaKey() {
  const seed = randomBytes(32);
  return base58.encode(new Uint8Array([...seed, ...ed25519.getPublicKey(seed)]));
}

test('shapes: right forms pass, wrong ones fail with a reason that does not echo the input', () => {
  assert.ok(sepoliaShape(sepoliaKey()).ok);
  assert.ok(solanaShape(solanaKey()).ok);
  const jwk = { kty: 'RSA', n: b64u(512), e: 'AQAB', d: b64u(512), p: b64u(256), q: b64u(256), dp: b64u(256), dq: b64u(256), qi: b64u(256) };
  assert.ok(arweaveShape(JSON.stringify(jwk)).ok);
  const secret = randomBytes(20).toString('hex');
  for (const r of [
    sepoliaShape(secret), sepoliaShape(`0x${secret}`), solanaShape(`${secret}0OIl`), solanaShape(base58.encode(randomBytes(32))),
    arweaveShape(secret), arweaveShape(JSON.stringify({ ...jwk, kty: 'EC' })), arweaveShape(JSON.stringify({ ...jwk, d: `${secret}+/` })),
  ]) {
    assert.equal(r.ok, false);
    assert.ok(!r.reason.includes(secret));
  }
});

test('readWalletText: unset → null; a private file is read and trimmed; open, linked or old-line cases are refused', (t) => {
  const r = tempRoot([]);
  t.after(r.cleanup);
  const key = sepoliaKey();
  const file = join(r.dir, 'k');
  writeFileSync(file, `${key}\n`, { mode: 0o600 });
  const values = (o) => new Map(Object.entries(o));
  assert.equal(readWalletText(values({}), 'SEPOLIA_PRIVATE_KEY_FILE', r.dir), null);
  assert.equal(readWalletText(values({ SEPOLIA_PRIVATE_KEY_FILE: 'k' }), 'SEPOLIA_PRIVATE_KEY_FILE', r.dir), key);
  const refused = (v, re) => assert.throws(() => readWalletText(values(v), 'SEPOLIA_PRIVATE_KEY_FILE', r.dir), (e) => re.test(e.message) && !e.message.includes(key.slice(2, 14)));
  refused({ SEPOLIA_PRIVATE_KEY_FILE: 'k', SEPOLIA_PRIVATE_KEY: key }, /make wallets-migrate/);
  refused({ SEPOLIA_PRIVATE_KEY_FILE: 'missing' }, /cannot be read/);
  symlinkSync(file, join(r.dir, 'link'));
  refused({ SEPOLIA_PRIVATE_KEY_FILE: 'link' }, /symbolic link/);
  chmodSync(file, 0o640);
  refused({ SEPOLIA_PRIVATE_KEY_FILE: 'k' }, /chmod 600/);
});

test('createSecretFile: mode 0600 in a 0700 directory; an existing file is never replaced', (t) => {
  const r = tempRoot([]);
  t.after(r.cleanup);
  const path = join(r.dir, 'secrets/wallets/x');
  createSecretFile(path, 'one');
  assert.equal(mode(path), '600');
  assert.equal(mode(join(r.dir, 'secrets/wallets')), '700');
  assert.throws(() => createSecretFile(path, 'two'), /already exists/);
  assert.equal(readFileSync(path, 'utf8'), 'one');
});

/** A temporary repo with an old-style .env: the three wallets as lines, among comments and other settings. */
function legacyRepo(t) {
  const r = tempRoot();
  t.after(r.cleanup);
  const keys = {
    sepolia: sepoliaKey(),
    solana: solanaKey(),
    jwk: { n: b64u(512), e: 'AQAB', d: b64u(512), p: b64u(256), q: b64u(256), dp: b64u(256), dq: b64u(256), qi: b64u(256) },
  };
  const lines = [
    '# my own notes about the wallets',
    'ETH_PROFILE=anvil',
    `SEPOLIA_PRIVATE_KEY=${keys.sepolia}`,
    'SEPOLIA_BUDGET_ETH=0.05',
    '',
    '# Solana',
    `SOLANA_PRIVATE_KEY=${keys.solana}`,
    'ARWEAVE_JWK_KTY=RSA',
    ...Object.entries(keys.jwk).map(([f, v]) => `ARWEAVE_JWK_${f.toUpperCase()}=${v}`),
    'ARWEAVE_MAINNET_MAX_AR=0',
    '',
  ];
  writeFileSync(join(r.dir, '.env'), lines.join('\n'), { mode: 0o600 });
  const secrets = { sepolia: keys.sepolia, solana: keys.solana, ...Object.fromEntries(['n', 'd', 'p', 'q', 'dp', 'dq', 'qi'].map((f) => [f, keys.jwk[f]])) };
  return { dir: r.dir, keys, lines, secrets };
}

test('wallets-migrate: moves each old line into a 0600 file, keeps every other line, prints no value', async (t) => {
  const repo = legacyRepo(t);
  const out = [];
  const res = await migrate({ root: repo.dir, env: NO_CI, yes: true, log: (l) => out.push(l) });
  assert.deepEqual(res.moved, ['SEPOLIA_PRIVATE_KEY_FILE', 'SOLANA_PRIVATE_KEY_FILE', 'ARWEAVE_JWK_FILE']);
  assertNoLeak(out.join('\n'), repo.secrets);

  const env = readFileSync(join(repo.dir, '.env'), 'utf8');
  assertNoLeak(env, repo.secrets);
  assert.deepEqual(env.split('\n'), [
    '# my own notes about the wallets',
    'ETH_PROFILE=anvil',
    'SEPOLIA_PRIVATE_KEY_FILE=secrets/wallets/sepolia-private-key',
    'SEPOLIA_BUDGET_ETH=0.05',
    '',
    '# Solana',
    'SOLANA_PRIVATE_KEY_FILE=secrets/wallets/solana-devnet-private-key',
    'ARWEAVE_JWK_FILE=secrets/wallets/arweave.jwk.json',
    'ARWEAVE_MAINNET_MAX_AR=0',
    '',
  ]);
  assert.equal(mode(join(repo.dir, '.env')), '600');
  for (const f of ['sepolia-private-key', 'solana-devnet-private-key', 'arweave.jwk.json']) {
    assert.equal(mode(join(repo.dir, 'secrets/wallets', f)), '600', f);
  }
  // The programs now read the same keys from the files.
  const { values } = loadConfig({ root: repo.dir, env: NO_CI });
  assert.equal(readWalletText(values, 'SEPOLIA_PRIVATE_KEY_FILE', repo.dir), repo.keys.sepolia);
  assert.equal(readWalletText(values, 'SOLANA_PRIVATE_KEY_FILE', repo.dir), repo.keys.solana);
  assert.deepEqual(JSON.parse(readWalletText(values, 'ARWEAVE_JWK_FILE', repo.dir)), { kty: 'RSA', ...repo.keys.jwk });

  // A second run has nothing to do.
  const again = await migrate({ root: repo.dir, env: NO_CI, yes: true, log: () => {} });
  assert.deepEqual(again.moved, []);
});

test('wallets-migrate: replaces nothing, skips a malformed key, needs --yes without a terminal, never in CI', async (t) => {
  const repo = legacyRepo(t);
  // An existing wallet file stops that wallet; a malformed key is not moved; the other wallet still moves.
  mkdirSync(join(repo.dir, 'secrets/wallets'), { recursive: true, mode: 0o700 });
  writeFileSync(join(repo.dir, 'secrets/wallets/sepolia-private-key'), 'something else', { mode: 0o600 });
  const env = join(repo.dir, '.env');
  const badSolana = `${randomBytes(20).toString('hex')}0OIl`;
  writeFileSync(env, readFileSync(env, 'utf8').replace(repo.keys.solana, badSolana), { mode: 0o600 });
  const before = readFileSync(env, 'utf8');

  // No terminal and no --yes: nothing changes.
  const unconfirmed = await migrate({ root: repo.dir, env: NO_CI, log: () => {}, confirm: async () => false });
  assert.equal(unconfirmed.unconfirmed, true);
  assert.equal(readFileSync(env, 'utf8'), before);

  const out = [];
  const res = await migrate({ root: repo.dir, env: NO_CI, yes: true, log: (l) => out.push(l) });
  assert.deepEqual(res.moved, ['ARWEAVE_JWK_FILE']);
  assert.deepEqual(res.skipped.map((s) => s.key), ['SEPOLIA_PRIVATE_KEY_FILE', 'SOLANA_PRIVATE_KEY_FILE']);
  assertNoLeak(out.join('\n'), { ...repo.secrets, badSolana });
  assert.equal(readFileSync(join(repo.dir, 'secrets/wallets/sepolia-private-key'), 'utf8'), 'something else');
  const after = readFileSync(env, 'utf8');
  assert.ok(after.includes(`SEPOLIA_PRIVATE_KEY=${repo.keys.sepolia}`), 'a skipped line stays');
  assert.ok(after.includes(`SOLANA_PRIVATE_KEY=${badSolana}`), 'a skipped line stays');
  assert.ok(!existsSync(join(repo.dir, 'secrets/wallets/solana-devnet-private-key')));

  await assert.rejects(migrate({ root: repo.dir, env: WITH_CI, yes: true, log: () => {} }), /never written/);
});
