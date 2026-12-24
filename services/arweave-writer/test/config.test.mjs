// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The writer's settings (offline): fixed endpoints per profile, refused URLs, the profile lock of the CI and
// end-to-end layers, secret files that others can read, the mainnet guard and the command line. Nothing here
// opens the real .env: the tests use temporary copies of the public env files, or ZKV_CONFIG=e2e.

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { ConfigError, PROFILES, ROOT, endpoints, readSecretFile, writerConfig } from '../src/config.mjs';
import { confirmMainnet, parseArgs } from '../src/main.mjs';

const MAIN = fileURLToPath(new URL('../src/main.mjs', import.meta.url));
const NO_CI = { ...process.env, CI: '', GITHUB_ACTIONS: '', ZKV_CONFIG: '' };

/** A temporary root with the public env files and `extra` written as `name`. */
function tempRoot(name, extra) {
  const dir = mkdtempSync(join(tmpdir(), 'zkv-writer-'));
  for (const f of ['.env.example', '.env.ci', '.env.e2e']) cpSync(join(ROOT, f), join(dir, f));
  if (name) writeFileSync(join(dir, name), extra);
  return { dir, cleanup: () => rmSync(dir, { recursive: true, force: true }) };
}

test('endpoints: each profile has fixed URLs; only the read gateway may change, within the profile', () => {
  assert.deepEqual(Object.keys(PROFILES), ['arlocal', 'turbo-dev', 'arweave-mainnet']);
  const dev = endpoints('turbo-dev');
  assert.equal(dev.upload, 'https://upload.services.ar-io.dev');
  assert.equal(dev.payment, 'https://payment.services.ar-io.dev');
  assert.equal(dev.gateway, 'https://ar-io.dev');
  assert.equal(dev.permanent, false);
  const main = endpoints('arweave-mainnet');
  assert.equal(main.upload, 'https://upload.ardrive.io');
  assert.equal(main.permanent, true);
  assert.equal(endpoints('arweave-mainnet', { gatewayOverride: 'https://turbo-gateway.com/' }).gateway, 'https://turbo-gateway.com');

  // A gateway of another profile, a look-alike host, plain http: refused.
  assert.throws(() => endpoints('turbo-dev', { gatewayOverride: 'https://arweave.net' }), ConfigError);
  assert.throws(() => endpoints('turbo-dev', { gatewayOverride: 'https://ar-io.dev.evil.example' }), ConfigError);
  assert.throws(() => endpoints('arweave-mainnet', { gatewayOverride: 'http://arweave.net' }), ConfigError);
  assert.throws(() => endpoints('mainnet'), ConfigError);

  const local = endpoints('arlocal', { arlocalPort: 1984 });
  assert.equal(local.upload, 'http://127.0.0.1:1984');
  assert.equal(local.local, true);
  assert.equal(endpoints('arlocal', { arlocalPort: 1984, gatewayOverride: 'http://localhost:1985' }).gateway, 'http://localhost:1985');
  // ArLocal is reached on loopback only.
  for (const bad of ['http://10.0.0.5:1984', 'https://127.0.0.1:1984', 'http://arlocal.example:1984']) {
    assert.throws(() => endpoints('arlocal', { arlocalPort: 1984, gatewayOverride: bad }), ConfigError, bad);
  }
});

test('config: the e2e and CI layers allow arlocal only; the e2e layer has its own schema', () => {
  const e2e = writerConfig({ env: { ...NO_CI, ZKV_CONFIG: 'e2e' } });
  assert.equal(e2e.source, '.env.e2e');
  assert.equal(e2e.profile, 'arlocal');
  assert.equal(e2e.db.schema, 'e2e');
  assert.equal(e2e.endpoints.upload, 'http://127.0.0.1:11984');

  const t = tempRoot('.env.e2e', 'ARWEAVE_PROFILE=turbo-dev\n');
  try {
    assert.throws(() => writerConfig({ root: t.dir, env: { ...NO_CI, ZKV_CONFIG: 'e2e' } }), /ARWEAVE_PROFILE may only be 'arlocal'/);
  } finally {
    t.cleanup();
  }
  const c = tempRoot('.env.ci', 'ARWEAVE_PROFILE=arweave-mainnet\n');
  try {
    assert.throws(() => writerConfig({ root: c.dir, env: { ...NO_CI, CI: 'true' } }), /ARWEAVE_PROFILE may only be 'arlocal'/);
  } finally {
    c.cleanup();
  }
  const s = tempRoot('.env', 'VOTING_DB_SCHEMA=Public; DROP\n');
  try {
    assert.throws(() => writerConfig({ root: s.dir, env: NO_CI }), /VOTING_DB_SCHEMA/);
  } finally {
    s.cleanup();
  }
});

test('secret files: must be private (chmod 600); errors name the key, never the content', () => {
  const t = tempRoot();
  try {
    const path = join(t.dir, 'seed');
    writeFileSync(path, 'top-secret-seed-material');
    chmodSync(path, 0o644);
    const values = new Map([['DEV_SOLANA_SEED_FILE', path]]);
    assert.throws(() => readSecretFile(values, 'DEV_SOLANA_SEED_FILE', t.dir), (e) => /chmod 600/.test(e.message) && !e.message.includes('top-secret'));
    chmodSync(path, 0o600);
    assert.equal(readSecretFile(values, 'DEV_SOLANA_SEED_FILE', t.dir).toString(), 'top-secret-seed-material');
    assert.throws(() => readSecretFile(new Map(), 'DEV_SOLANA_SEED_FILE', t.dir), /not set/);
  } finally {
    t.cleanup();
  }
});

test('mainnet guard: off without the switch or a byte limit, and never without the typed confirmation', async () => {
  const notTty = { isTTY: false };
  const mainnet = { profile: 'arweave-mainnet', mainnetMaxAr: 0 };
  const io = { input: notTty, output: notTty };
  const confirmed = { maxBytes: 9_600_000, ownerConfirmed: true };
  // The switch in the settings holds even after scripts/e2e asked its question.
  await assert.rejects(confirmMainnet(mainnet, confirmed, io), /ARWEAVE_MAINNET_MAX_AR=0/);
  const on = { ...mainnet, mainnetMaxAr: 0.01 };
  await assert.rejects(confirmMainnet(on, {}, io), /needs --max-bytes/);
  await assert.rejects(confirmMainnet(on, { ownerConfirmed: true }, io), /needs --max-bytes/);
  await assert.rejects(confirmMainnet(on, { maxBytes: 9_600_000 }, io), /needs a terminal/);
  await confirmMainnet(on, confirmed, io);
  // Other profiles are not asked, and the mainnet options do not go with them.
  await confirmMainnet({ profile: 'turbo-dev', mainnetMaxAr: 0 }, {}, io);
  await assert.rejects(confirmMainnet({ profile: 'turbo-dev', mainnetMaxAr: 0 }, confirmed, io), /arweave-mainnet only/);
});

test('command line: known commands and options only; --allow-paid is refused outside turbo-dev', () => {
  const none = { once: false, allowPaid: false, maxWinc: null, maxBytes: null, ownerConfirmed: false, freeOnly: false };
  assert.deepEqual(parseArgs(['run', '--once']), { ...none, command: 'run', once: true });
  assert.deepEqual(parseArgs(['run', '--owner-confirmed', '--max-bytes', '9600000']), { ...none, command: 'run', maxBytes: 9_600_000, ownerConfirmed: true });
  assert.deepEqual(parseArgs(['run', '--free-only']), { ...none, command: 'run', freeOnly: true });
  assert.throws(() => parseArgs(['run', '--free-only', '--allow-paid']), /exclude each other/);
  assert.throws(() => parseArgs(['run', '--free-only', '--max-bytes', '1']), /arweave-mainnet/);
  assert.throws(() => parseArgs(['run', '--owner-confirmed']), /goes with --max-bytes/);
  assert.throws(() => parseArgs(['run', '--max-bytes', '0']), /above zero/);
  assert.throws(() => parseArgs(['run', '--max-bytes', '1', '--allow-paid']), /arweave-mainnet/);
  assert.equal(parseArgs(['run', '--allow-paid', '--max-winc', '1500']).maxWinc, 1500n);
  assert.throws(() => parseArgs(['run', '--max-winc', '1500']), /goes with --allow-paid/);
  assert.throws(() => parseArgs(['run', '--allow-paid', '--max-winc', '0']));
  assert.throws(() => parseArgs(['run', '--allow-paid', '--max-winc']), /needs a value/);
  assert.deepEqual(
    { ...parseArgs(['estimate', '--voters', '1024', '--profile', 'babybear8']) },
    { ...none, command: 'estimate', voters: 1024, profile: 'babybear8' },
  );
  assert.throws(() => parseArgs(['estimate', '--voters', '10', '--profile', 'goldilocks']));
  assert.equal(parseArgs(['topup', '--sol', '0.15']).sol, '0.15');
  assert.throws(() => parseArgs(['topup']), /--sol X/);
  assert.throws(() => parseArgs(['topup', '--sol', '1', '--allow-paid']));
  assert.throws(() => parseArgs(['upload']));
  assert.throws(() => parseArgs(['run', '--profile=arweave-mainnet']));
  assert.throws(() => parseArgs(['address', '--once']));

  // A real process in the e2e layer (arlocal): the option is refused before any key or database is touched.
  const r = spawnSync(process.execPath, [MAIN, 'run', '--allow-paid'], { cwd: ROOT, env: { ...NO_CI, ZKV_CONFIG: 'e2e' }, encoding: 'utf8' });
  assert.equal(r.status, 2, r.stderr);
  assert.match(r.stderr, /--allow-paid is for turbo-dev only/);
  const f = spawnSync(process.execPath, [MAIN, 'run', '--free-only'], { cwd: ROOT, env: { ...NO_CI, ZKV_CONFIG: 'e2e' }, encoding: 'utf8' });
  assert.deepEqual([f.status, /--free-only is for turbo-dev only/.test(f.stderr)], [2, true], f.stderr);
  const u = spawnSync(process.execPath, [MAIN, 'nonsense'], { cwd: ROOT, env: { ...NO_CI, ZKV_CONFIG: 'e2e' }, encoding: 'utf8' });
  assert.equal(u.status, 2);
});

test('estimate and topup are refused outside turbo-dev, before any key or network', () => {
  const env = { ...NO_CI, ZKV_CONFIG: 'e2e' }; // the e2e layer: arlocal
  const e = spawnSync(process.execPath, [MAIN, 'estimate', '--voters', '8', '--profile', 'babybear4'], { cwd: ROOT, env, encoding: 'utf8' });
  assert.equal(e.status, 2, e.stderr);
  assert.match(e.stderr, /estimate is for turbo-dev/);
  const m = spawnSync(process.execPath, [MAIN, 'run', '--once', '--max-bytes', '1', '--owner-confirmed'], { cwd: ROOT, env, encoding: 'utf8' });
  assert.equal(m.status, 2, m.stderr);
  assert.match(m.stderr, /for arweave-mainnet only/);
  const r = spawnSync(process.execPath, [MAIN, 'reachable'], { cwd: ROOT, env, encoding: 'utf8' });
  assert.equal(r.status, 2, r.stderr);
  assert.match(r.stderr, /reachable is for turbo-dev only/);
  const t = spawnSync(process.execPath, [MAIN, 'topup', '--sol', '0.1'], { cwd: ROOT, env, encoding: 'utf8' });
  assert.equal(t.status, 2, t.stderr);
  assert.match(t.stderr, /topup is for turbo-dev only/);
});

test("scripts/e2e's verifier reads turbo-dev and Arweave from the writer's own gateways", () => {
  const script = readFileSync(join(ROOT, 'scripts/e2e'), 'utf8');
  for (const [name, profile] of [['TURBO_DEV_GATEWAY', 'turbo-dev'], ['ARWEAVE_GATEWAY', 'arweave-mainnet']]) {
    assert.match(script, new RegExp(`^${name}="${PROFILES[profile].gateways[0].replace(/\./g, '\\.')}"$`, 'm'));
  }
});
