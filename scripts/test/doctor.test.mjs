// SPDX-License-Identifier: MIT OR Apache-2.0
//
// doctor never prints a value: neither in its normal output nor in its error messages. It runs on a temporary
// copy of the repo files with a fake .env whose values are generated here.

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { chmodSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { ed25519 } from '@noble/curves/ed25519.js';
import { base58, base64url } from '@scure/base';
import { arweaveAddress, checkUrl, ethAddress, run, solanaAddress } from '../doctor.mjs';
import { run as keysDev } from '../keys-dev.mjs';
import { NO_CI, ROOT, WITH_CI, assertNoLeak, tempRoot } from './helpers.mjs';

const b64u = (n) => base64url.encode(randomBytes(n)).replace(/=+$/, '');

/** Generated wallet keys (none is real): the contents of the three wallet files. */
function fakeWallets() {
  const seed = randomBytes(32);
  const jwk = { kty: 'RSA', n: b64u(512), e: 'AQAB', d: b64u(512), p: b64u(256), q: b64u(256), dp: b64u(256), dq: b64u(256), qi: b64u(256) };
  return {
    sepolia: `0x${randomBytes(32).toString('hex')}`,
    solana: base58.encode(new Uint8Array([...seed, ...ed25519.getPublicKey(seed)])),
    arweave: jwk,
  };
}

/** Writes the wallet files under `dir`/secrets/wallets (mode 0600); returns their *_FILE settings. */
function writeWallets(dir, w) {
  mkdirSync(join(dir, 'secrets/wallets'), { recursive: true, mode: 0o700 });
  const files = {
    SEPOLIA_PRIVATE_KEY_FILE: ['secrets/wallets/sepolia-private-key', `${w.sepolia}\n`],
    SOLANA_PRIVATE_KEY_FILE: ['secrets/wallets/solana-devnet-private-key', `${w.solana}\n`],
    ARWEAVE_JWK_FILE: ['secrets/wallets/arweave.jwk.json', typeof w.arweave === 'string' ? w.arweave : JSON.stringify(w.arweave)],
  };
  for (const [rel, text] of Object.values(files)) writeFileSync(join(dir, rel), text, { mode: 0o600 });
  return Object.fromEntries(Object.entries(files).map(([k, [rel]]) => [k, rel]));
}

/** The secret parts of the wallets, for the leak check (the short public JWK parts cannot leak anything). */
const walletLeakSet = (w) => ({
  sepolia: w.sepolia,
  solana: w.solana,
  ...(typeof w.arweave === 'object' ? Object.fromEntries(['n', 'd', 'p', 'q', 'dp', 'dq', 'qi'].map((f) => [`jwk.${f}`, w.arweave[f]])) : {}),
});

function fakeSecrets() {
  return {
    ETHERSCAN_API_KEY: randomBytes(17).toString('hex').toUpperCase(),
    SEPOLIA_RPC_URL: `https://sepolia.example.invalid/v2/${randomBytes(16).toString('hex')}`,
    MAINNET_RPC_URL: `https://mainnet.example.invalid/v2/${randomBytes(16).toString('hex')}`,
    ETH_FORK_URL: `https://fork.example.invalid/?key=${randomBytes(16).toString('hex')}`,
    SOLANA_RPC_URL: `https://devnet.example.invalid/?api-key=${randomBytes(16).toString('hex')}`,
  };
}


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
  const wallets = fakeWallets();
  writeEnv(r.dir, { ...secrets, ...writeWallets(r.dir, wallets) });
  await keysDev({ root: r.dir, env: NO_CI, log: () => {}, confirm: async () => false });
  const { output, failures } = await doctor(r.dir);

  assertNoLeak(output, { ...secrets, ...walletLeakSet(wallets) });
  assert.equal(failures, 0, output);
  assert.match(output, /SEPOLIA_PRIVATE_KEY_FILE\s+AYARLI, secrets\/wallets\/sepolia-private-key: present, mode 600/);
  assert.match(output, /MAINNET_KEYSTORE_PATH|Secret files/);
  assert.ok(output.includes(ethAddress(wallets.sepolia).value), 'Sepolia address shown');
  assert.ok(output.includes(solanaAddress(wallets.solana).value), 'Solana address shown');
  assert.ok(output.includes(arweaveAddress(wallets.arweave.n).value), 'Arweave address shown');
  assert.match(output, /secrets\/dev\/edevlet-mldsa\.seed: present, mode 600/);
});

test('doctor reports bad formats and loose permissions without values', async (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  const bad = { SEPOLIA_RPC_URL: `ftp://${randomBytes(16).toString('hex')}.example.invalid` };
  const wallets = {
    sepolia: `0x${randomBytes(31).toString('hex')}zz`,
    solana: `${randomBytes(20).toString('hex')}0OIl`,
    arweave: `{"kty":"RSA","n":"${b64u(300)}+/="}`,
  };
  writeEnv(r.dir, { ...bad, ...writeWallets(r.dir, wallets) });
  await keysDev({ root: r.dir, env: NO_CI, log: () => {}, confirm: async () => false });
  chmodSync(join(r.dir, '.env'), 0o644);
  chmodSync(join(r.dir, 'secrets/dev/server-mldsa.seed'), 0o644);
  const { output, failures } = await doctor(r.dir);
  assertNoLeak(output, { ...bad, ...wallets });
  assert.ok(failures >= 6, output);
  assert.match(output, /\.env permissions\s+mode 644/);
  assert.match(output, /server-mldsa\.seed: mode 644/);
  assert.match(output, /SEPOLIA_PRIVATE_KEY_FILE\s+AYARLI, invalid format/);
  assert.match(output, /SOLANA_PRIVATE_KEY_FILE\s+AYARLI, invalid format/);
  assert.match(output, /ARWEAVE_JWK_FILE\s+AYARLI, field n is missing or not base64url/);
});

test('doctor: a loose wallet file and an old .env wallet line are problems, shown without values', async (t) => {
  const r = tempRoot();
  t.after(r.cleanup);
  const wallets = fakeWallets();
  const files = writeWallets(r.dir, wallets);
  chmodSync(join(r.dir, files.SOLANA_PRIVATE_KEY_FILE), 0o644);
  const old = `0x${randomBytes(32).toString('hex')}`;
  writeEnv(r.dir, { ...files, SEPOLIA_PRIVATE_KEY: old, ARWEAVE_JWK_N: b64u(512) });
  const { output, failures } = await doctor(r.dir);
  assertNoLeak(output, { old, ...walletLeakSet(wallets) });
  assert.ok(failures >= 3, output);
  assert.match(output, /SEPOLIA_PRIVATE_KEY\s+SEPOLIA_PRIVATE_KEY is set in \.env.*make wallets-migrate/);
  assert.match(output, /ARWEAVE_JWK_N\s+ARWEAVE_JWK_N is set in \.env/);
  assert.match(output, /SOLANA_PRIVATE_KEY_FILE\s+secrets\/wallets\/solana-devnet-private-key: readable by group or others/);
  assert.doesNotMatch(output, /unknown keys/); // the old lines get their own message instead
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
  writeFileSync(join(r.dir, '.env'), `ETHERSCAN_API_KEY=${secret}\n${secret}\n`, { mode: 0o600 });
  const p = spawnSync(process.execPath, [join(ROOT, 'scripts/doctor.mjs'), '--root', r.dir], { encoding: 'utf8', env: NO_CI });
  assert.equal(p.status, 2);
  assert.match(p.stderr, /\.env:2: not a KEY=value line/);
  assertNoLeak(`${p.stdout}${p.stderr}`, { secret });
});
