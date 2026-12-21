#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// make keys-dev: generates DEVELOPMENT keys and database passwords at the paths given in the configuration
// (.env.example defaults: secrets/dev/, directory 0700, files 0600). With these, nothing real has to go into
// .env before the real-network phase.
//
// - Never touches .env. Never prints a value.
// - Never overwrites silently: files are created with O_EXCL; for an existing file it asks on a terminal and,
//   without a terminal (CI, pipes), keeps it.
// - ML-DSA seeds (FIPS 204 ξ), the OHTTP gateway key and the development Solana (Ed25519) seed are 32 random
//   bytes; passwords are 32 random bytes,
//   base64url (43 characters, no newline). The admin public key (.pub) is derived in phase 1, when the ML-DSA
//   library is added.
// - A Postgres password only takes effect when the data volume is first created; after changing it,
//   `make db-reset` is needed (deletes the data, asks first).
//
// Usage: node scripts/keys-dev.mjs [--root <dir>]

import { randomBytes } from 'node:crypto';
import { chmodSync, closeSync, existsSync, mkdirSync, openSync, renameSync, statSync, writeSync } from 'node:fs';
import { dirname, isAbsolute, relative, resolve } from 'node:path';
import { createInterface } from 'node:readline/promises';
import { fileURLToPath } from 'node:url';
import { loadConfig } from './lib/envfile.mjs';

/** Config key → what to put in the file. */
export const TARGETS = [
  ['POSTGRES_PASSWORD_FILE', 'password'],
  ['VOTING_DB_PASSWORD_FILE', 'password'],
  ['EDEVLET_DB_PASSWORD_FILE', 'password'],
  // Grafana's admin password (make metrics-up); viewing the dashboards needs none.
  ['GRAFANA_ADMIN_PASSWORD_FILE', 'password'],
  ['EDEVLET_MLDSA_SEED_FILE', 'seed32'],
  ['SERVER_MLDSA_SEED_FILE', 'seed32'],
  ['DEV_ADMIN_MLDSA_SEED_FILE', 'seed32'],
  ['OHTTP_GATEWAY_KEY_FILE', 'seed32'],
  // Ed25519 seed of the development Arweave publisher (arweave-writer on ArLocal); not a real Solana account.
  ['DEV_SOLANA_SEED_FILE', 'seed32'],
];

function material(kind) {
  if (kind === 'seed32') return randomBytes(32);
  if (kind === 'password') return Buffer.from(randomBytes(32).toString('base64url'), 'utf8');
  throw new Error(`unknown kind ${kind}`);
}

/** Creates `path` with mode 0600 and writes `data`; fails if it exists (O_EXCL), so nothing is overwritten. */
function createExclusive(path, data) {
  const fd = openSync(path, 'wx', 0o600);
  try {
    writeSync(fd, data);
  } finally {
    closeSync(fd);
  }
  chmodSync(path, 0o600); // in case the umask narrowed it differently
}

async function confirmOverwrite(rel) {
  if (!process.stdin.isTTY || !process.stdout.isTTY) return false;
  const rl = createInterface({ input: process.stdin, output: process.stdout });
  try {
    const a = (await rl.question(`${rel} already exists. Overwrite it with a new random value? [y/N] `)).trim().toLowerCase();
    return a === 'y' || a === 'yes' || a === 'e' || a === 'evet';
  } finally {
    rl.close();
  }
}

/**
 * Creates the missing development keys. `only`: a list of config keys to limit it to (the setup UI makes one
 * group's keys at a time); without it, all of TARGETS.
 */
export async function run({ root, env = process.env, log = console.log, confirm = confirmOverwrite, only = null } = {}) {
  const { values } = loadConfig({ root, env });
  const results = [];
  for (const [key, kind] of TARGETS) {
    if (only && !only.includes(key)) continue;
    const p = values.get(key);
    if (!p) {
      results.push({ key, status: 'skipped (not configured)' });
      continue;
    }
    const abs = isAbsolute(p) ? p : resolve(root, p);
    const rel = relative(root, abs) || abs;
    const dir = dirname(abs);
    if (!existsSync(dir)) mkdirSync(dir, { recursive: true, mode: 0o700 });
    let status;
    if (existsSync(abs)) {
      if (await confirm(rel)) {
        const tmp = `${abs}.new-${process.pid}`;
        createExclusive(tmp, material(kind));
        renameSync(tmp, abs);
        status = 'replaced';
      } else {
        status = 'exists, kept';
      }
    } else {
      createExclusive(abs, material(kind));
      status = 'created';
    }
    const mode = (statSync(abs).mode & 0o777).toString(8).padStart(3, '0');
    results.push({ key, path: rel, status, mode });
  }
  for (const r of results) log(`${r.status.padEnd(26)} ${r.path ?? ''}${r.mode ? `  (mode ${r.mode})` : ''}  [${r.key}]`);
  const loose = results.filter((r) => r.mode && r.mode !== '600');
  if (loose.length) {
    log(`warning: ${loose.length} file(s) are not mode 600; run: chmod 600 ${loose.map((r) => r.path).join(' ')}`);
  }
  return results;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const i = process.argv.indexOf('--root');
  const root = i > 0 ? resolve(process.argv[i + 1]) : resolve(dirname(fileURLToPath(import.meta.url)), '..');
  run({ root }).catch((e) => {
    console.error(`keys-dev: ${e.message}`);
    process.exit(1);
  });
}

