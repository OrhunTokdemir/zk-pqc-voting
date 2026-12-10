// SPDX-License-Identifier: MIT OR Apache-2.0
//
// doctor never prints a value: neither in its normal output nor in its error messages. It runs on a temporary
// copy of the repo files with a fake .env whose values are generated here.

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { chmodSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { ed25519 } from '@noble/curves/ed25519.js';
import { base58, base64url } from '@scure/base';
import { arweaveAddress, checkUrl, ethAddress, run, solanaAddress } from '../doctor.mjs';
import { run as keysDev } from '../keys-dev.mjs';
import { NO_CI, ROOT, WITH_CI, assertNoLeak, tempRoot } from './helpers.mjs';

const b64u = (n) => base64url.encode(randomBytes(n)).replace(/=+$/, '');

function fakeSecrets() {
  const seed = randomBytes(32);
  return {
    SEPOLIA_PRIVATE_KEY: `0x${randomBytes(32).toString('hex')}`,
    SOLANA_PRIVATE_KEY: base58.encode(new Uint8Array([...seed, ...ed25519.getPublicKey(seed)])),
    ARWEAVE_JWK_KTY: 'RSA',
    ARWEAVE_JWK_N: b64u(512),
    ARWEAVE_JWK_E: 'AQAB',
    ARWEAVE_JWK_D: b64u(512),
    ARWEAVE_JWK_P: b64u(256),
    ARWEAVE_JWK_Q: b64u(256),
    ARWEAVE_JWK_DP: b64u(256),
    ARWEAVE_JWK_DQ: b64u(256),
    ARWEAVE_JWK_QI: b64u(256),
    ETHERSCAN_API_KEY: randomBytes(17).toString('hex').toUpperCase(),
    SEPOLIA_RPC_URL: `https://sepolia.example.invalid/v2/${randomBytes(16).toString('hex')}`,
    MAINNET_RPC_URL: `https://mainnet.example.invalid/v2/${randomBytes(16).toString('hex')}`,
    ETH_FORK_URL: `https://fork.example.invalid/?key=${randomBytes(16).toString('hex')}`,
    SOLANA_RPC_URL: `https://devnet.example.invalid/?api-key=${randomBytes(16).toString('hex')}`,
    GRAFANA_ADMIN_PASSWORD: b64u(24),
  };
}

// The short public values cannot leak anything; leave them out of the leak check.
const PUBLIC_PARTS = new Set(['ARWEAVE_JWK_KTY', 'ARWEAVE_JWK_E']);
const leakSet = (s) => Object.fromEntries(Object.entries(s).filter(([k]) => !PUBLIC_PARTS.has(k)));

function writeEnv(dir, values) {
  writeFileSync(join(dir, '.env'), `${Object.entries(values).map(([k, v]) => `${k}=${v}`).join('\n')}\n`, { mode: 0o600 });
}

async function doctor(dir, env = NO_CI) {
  const lines = [];
  const r = await run({ root: dir, env, out: (l) => lines.push(l) });
  return { ...r, output: lines.join('\n') };
}

test('derivations: Anvil #0 key gives its well-known address', () => {
  const a = ethAddress('0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80');
  assert.deepEqual(a, { ok: true, value: '0xf39fd6e51aad88f6f4ce6ab8827279cfffb92266' });
});

test('derivation errors never echo the input', () => {
  const secret = randomBytes(24).toString('hex');
  for (const r of [ethAddress(`0x${secret}`), ethAddress(secret), solanaAddress(`${secret}0OIl`), solanaAddress(base58.encode(randomBytes(40))), arweaveAddress(`${secret}+/`), checkUrl(`ftp://${secret}`), checkUrl(secret)]) {
    assert.equal(r.ok, false);
    assert.ok(!r.reason.includes(secret));
  }
});

test('doctor prints status and public addresses but no secret value', async (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  const secrets = fakeSecrets();
  writeEnv(r.dir, secrets);
  await keysDev({ root: r.dir, env: NO_CI, log: () => {}, confirm: async () => false });
  const { output, failures } = await doctor(r.dir);

  assertNoLeak(output, leakSet(secrets));
  assert.equal(failures, 0, output);
  assert.match(output, /SEPOLIA_PRIVATE_KEY\s+AYARLI/);
  assert.match(output, /GRAFANA_ADMIN_PASSWORD\s+AYARLI/);
  assert.match(output, /MAINNET_KEYSTORE_PATH|Secret files/);
  assert.ok(output.includes(ethAddress(secrets.SEPOLIA_PRIVATE_KEY).value), 'Sepolia address shown');
  assert.ok(output.includes(solanaAddress(secrets.SOLANA_PRIVATE_KEY).value), 'Solana address shown');
  assert.ok(output.includes(arweaveAddress(secrets.ARWEAVE_JWK_N).value), 'Arweave address shown');
  assert.match(output, /secrets\/dev\/edevlet-mldsa\.seed: present, mode 600/);
});

test('doctor reports bad formats and loose permissions without values', async (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  const bad = {
    SEPOLIA_PRIVATE_KEY: `0x${randomBytes(31).toString('hex')}zz`,
    SOLANA_PRIVATE_KEY: `${randomBytes(20).toString('hex')}0OIl`,
    ARWEAVE_JWK_N: `${b64u(300)}+/=`,
    SEPOLIA_RPC_URL: `ftp://${randomBytes(16).toString('hex')}.example.invalid`,
  };
  writeEnv(r.dir, bad);
  await keysDev({ root: r.dir, env: NO_CI, log: () => {}, confirm: async () => false });
  chmodSync(join(r.dir, '.env'), 0o644);
  chmodSync(join(r.dir, 'secrets/dev/server-mldsa.seed'), 0o644);
  const { output, failures } = await doctor(r.dir);
  assertNoLeak(output, bad);
  assert.ok(failures >= 6, output);
  assert.match(output, /\.env permissions\s+mode 644/);
  assert.match(output, /server-mldsa\.seed: mode 644/);
  assert.match(output, /SEPOLIA_PRIVATE_KEY\s+AYARLI, invalid format/);
});

test('doctor in CI reads .env.ci and never opens .env', async (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  writeFileSync(join(r.dir, '.env'), 'not an env file at all\n', { mode: 0o600 });
  const { output } = await doctor(r.dir, WITH_CI);
  assert.match(output, /Configuration: \.env\.ci \(CI: \.env is never opened\)/);
});

test('doctor CLI: a parse error in .env names the line, not the value', (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  const secret = randomBytes(20).toString('hex');
  writeFileSync(join(r.dir, '.env'), `SEPOLIA_PRIVATE_KEY=0x${secret}\n${secret}\n`, { mode: 0o600 });
  const p = spawnSync(process.execPath, [join(ROOT, 'scripts/doctor.mjs'), '--root', r.dir], { encoding: 'utf8', env: NO_CI });
  assert.equal(p.status, 2);
  assert.match(p.stderr, /\.env:2: not a KEY=value line/);
  assertNoLeak(`${p.stdout}${p.stderr}`, { secret });
});
