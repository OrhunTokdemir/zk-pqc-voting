#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// make wallets-migrate: moves the wallet keys that are still lines of .env (SEPOLIA_PRIVATE_KEY=,
// SOLANA_PRIVATE_KEY=, ARWEAVE_JWK_*=) into files of their own under secrets/wallets/ (mode 0600, directory
// 0700), and replaces each old line with the path (`SEPOLIA_PRIVATE_KEY_FILE=secrets/wallets/…`); see
// docs/decisions.md, "Faz 13". Every other line of .env stays as it is (scripts/lib/envfile.mjs).
//
// - Never prints a value: only key names and file paths.
// - Never replaces anything: an existing wallet file, or a *_FILE line that is already set, stops that wallet.
// - A key whose shape is wrong is not moved (enter it again with make setup-ui).
// - Shows what it will do and asks on a terminal; without a terminal it needs --yes.
// - The CI and end-to-end layers are never written.
//
// Usage: node scripts/wallets-migrate.mjs [--root <dir>] [--yes]

import { existsSync, unlinkSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { createInterface } from 'node:readline/promises';
import { fileURLToPath } from 'node:url';
import { EnvFileError, layer, loadConfig, updateEnvFile } from './lib/envfile.mjs';
import { createSecretFile, JWK_FIELDS, SHAPES, WalletError, WALLETS } from './lib/wallets.mjs';

/** The file content of a wallet from its legacy lines, or {reason} when it cannot be moved. */
function contentOf(w, values) {
  if (w.name === 'arweave') {
    const jwk = { kty: values.get('ARWEAVE_JWK_KTY') || 'RSA' };
    for (const f of JWK_FIELDS) jwk[f] = values.get(`ARWEAVE_JWK_${f.toUpperCase()}`) ?? '';
    const text = `${JSON.stringify(jwk)}\n`;
    const shape = SHAPES.arweave(text);
    return shape.ok ? { text } : { reason: shape.reason };
  }
  const value = values.get(w.legacy[0]);
  const shape = SHAPES[w.name](value);
  return shape.ok ? { text: `${value}\n` } : { reason: shape.reason };
}

/**
 * Decides what to move, without writing anything.
 * @returns {{moves: Array<{wallet:object, path:string, rel:string, text:string}>, skipped: Array<{key:string, reason:string}>}}
 */
export function planMigration(root, values) {
  const moves = [];
  const skipped = [];
  for (const w of WALLETS) {
    const set = w.legacy.filter((l) => values.get(l));
    if (!set.length) continue;
    if (values.get(w.key)) {
      skipped.push({ key: w.key, reason: `${w.key} is already set; check it with make doctor, then delete the old ${set.join(', ')} line(s) by hand` });
      continue;
    }
    const path = join(root, w.file);
    if (existsSync(path)) {
      skipped.push({ key: w.key, reason: `${w.file} already exists; nothing is replaced` });
      continue;
    }
    const c = contentOf(w, values);
    if (c.reason) {
      skipped.push({ key: w.key, reason: `${set[0]}: ${c.reason}; enter the key again with make setup-ui` });
      continue;
    }
    moves.push({ wallet: w, path, rel: w.file, text: c.text, set });
  }
  return { moves, skipped };
}

async function askYes(question) {
  if (!process.stdin.isTTY || !process.stdout.isTTY) return false;
  const rl = createInterface({ input: process.stdin, output: process.stdout });
  try {
    const a = (await rl.question(question)).trim().toLowerCase();
    return a === 'y' || a === 'yes' || a === 'e' || a === 'evet';
  } finally {
    rl.close();
  }
}

export async function run({ root, env = process.env, yes = false, log = console.log, confirm = askYes } = {}) {
  if (!layer(env).writable) throw new EnvFileError('the CI, end-to-end and demo layers are never written');
  if (!existsSync(join(root, '.env'))) {
    log('No .env: nothing to move.');
    return { moved: [], skipped: [] };
  }
  const { values } = loadConfig({ root, env });
  const { moves, skipped } = planMigration(root, values);
  for (const s of skipped) log(`skip  ${s.key}: ${s.reason}`);
  if (!moves.length) {
    log(skipped.length ? 'Nothing moved.' : 'No wallet key in .env: nothing to move.');
    return { moved: [], skipped };
  }
  for (const m of moves) log(`move  ${m.set.join(', ')} → ${m.rel} (mode 600); .env gets ${m.wallet.key}=${m.rel}`);
  if (!yes && !(await confirm('Move these keys? [y/N] '))) {
    log(process.stdin.isTTY ? 'Not confirmed; nothing changed.' : 'No terminal: run again with --yes to move them.');
    return { moved: [], skipped, unconfirmed: true };
  }
  // Files first: if .env cannot be updated afterwards, the new files are removed and .env is unchanged.
  const created = [];
  try {
    for (const m of moves) {
      createSecretFile(m.path, m.text);
      created.push(m.path);
    }
    const replace = {};
    const remove = [];
    for (const m of moves) {
      // The first set line becomes the path line; the wallet's other old lines go, empty ones too.
      const first = m.set[0];
      replace[first] = [m.wallet.key, m.rel];
      remove.push(...m.wallet.legacy.filter((l) => l !== first));
    }
    updateEnvFile(root, { replace, remove }, env);
  } catch (e) {
    for (const p of created) {
      try { unlinkSync(p); } catch { /* already gone */ }
    }
    throw e;
  }
  for (const m of moves) log(`moved ${m.wallet.key} → ${m.rel}`);
  log('Check with make doctor (prints no value).');
  return { moved: moves.map((m) => m.wallet.key), skipped };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const i = args.indexOf('--root');
  const root = i >= 0 ? resolve(args[i + 1]) : resolve(dirname(fileURLToPath(import.meta.url)), '..');
  run({ root, yes: args.includes('--yes') })
    .then((r) => process.exit(r.unconfirmed ? 1 : 0))
    .catch((e) => {
      const known = e instanceof EnvFileError || e instanceof WalletError;
      console.error(`wallets-migrate: ${known ? e.message : 'unexpected error (details withheld: they could contain a value)'}`);
      process.exit(1);
    });
}
