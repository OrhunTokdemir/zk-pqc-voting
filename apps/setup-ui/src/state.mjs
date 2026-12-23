// SPDX-License-Identifier: MIT OR Apache-2.0
//
// What the setup UI reads and writes: the status of every field (never a secret value), saving, the
// development keys and the move of old .env wallet lines. The HTTP layer is server.mjs.
//
// What a status answer may contain, per field kind (fields.mjs):
//   wallet       set / not set, the PUBLIC address derived from the key, or a problem (a reason without the value)
//   env, secret  set / not set, a problem with its shape
//   env, public  the value itself (budgets, the signer, the keystore path: none of them is a secret)
//   devkey       the file's path from the configuration and whether it is there with mode 600

import { existsSync, statSync } from 'node:fs';
import { isAbsolute, join } from 'node:path';
import { loadConfig, updateEnvFile } from '../../../scripts/lib/envfile.mjs';
import { run as keysDev } from '../../../scripts/keys-dev.mjs';
import { createSecretFile, legacyKeysSet, readWalletText, replaceSecretFile, wallet } from '../../../scripts/lib/wallets.mjs';
import { run as migrate } from '../../../scripts/wallets-migrate.mjs';
import { checkField, checkWallet, FIELDS, GROUPS, NETWORKS, networksOf } from './fields.mjs';

/** A refusal whose `problems` name keys and reasons, never values. */
export class SetupError extends Error {
  name = 'SetupError';
  /** @param {string} code @param {Array<{key:string, reason:string}>} [problems] */
  constructor(code, problems = []) {
    super(code);
    this.code = code;
    this.problems = problems;
  }
}

const abs = (root, p) => (isAbsolute(p) ? p : join(root, p));
const modeOf = (p) => (statSync(p).mode & 0o777).toString(8).padStart(3, '0');

/** How the page shows a field: its kind and options, never a value. */
const shape = (f) => ({ kind: f.kind, wallet: f.wallet ?? null, secret: f.secret, optional: Boolean(f.optional), file: Boolean(f.file), choices: f.choices ?? null });

function fieldStatus(f, values, root) {
  return { ...fieldState(f, values, root), def: shape(f) };
}

function fieldState(f, values, root) {
  const v = values.get(f.key) ?? '';
  if (f.kind === 'wallet') {
    if (legacyKeysSet(values).some((l) => l.key === f.key)) return { key: f.key, set: true, problem: 'legacy' };
    if (!v) return { key: f.key, set: false };
    let text;
    try {
      text = readWalletText(values, f.key, root);
    } catch (e) {
      return { key: f.key, set: true, problem: e.name === 'WalletError' ? e.message.replace(`${f.key}: `, '') : 'cannot be read' };
    }
    const r = checkWallet(f.wallet, text ?? '');
    return r.ok ? { key: f.key, set: true, address: r.address } : { key: f.key, set: true, problem: r.reason };
  }
  if (f.secret) {
    if (!v) return { key: f.key, set: false };
    const r = checkField(f.key, v);
    return r.ok ? { key: f.key, set: true } : { key: f.key, set: true, problem: r.reason };
  }
  return { key: f.key, set: v !== '', value: v };
}

function devkeyStatus(key, values, root) {
  const p = values.get(key) ?? '';
  if (!p) return { key, state: 'unset' };
  const path = abs(root, p);
  if (!existsSync(path)) return { key, path: p, state: 'missing' };
  return { key, path: p, state: modeOf(path) === '600' ? 'present' : 'loose' };
}

/** The status of every group, for the page. Contains no secret value. */
export function status(root, env) {
  const { source, values } = loadConfig({ root, env });
  return {
    source,
    envMode: source === '.env' ? modeOf(join(root, '.env')) : null,
    networks: networksOf(values),
    profiles: { eth: values.get('ETH_PROFILE') ?? '', arweave: values.get('ARWEAVE_PROFILE') ?? '' },
    legacy: legacyKeysSet(values).map((l) => l.legacy),
    groups: GROUPS.map((g) => ({
      id: g.id,
      fields: g.fields.map((f) => fieldStatus(f, values, root)),
      devkeys: g.devkeys.map((k) => devkeyStatus(k, values, root)),
    })),
  };
}

/**
 * The PUBLIC addresses of the configured wallets (for the balances), by wallet name. `only`: the names to look up;
 * the key files of the others are not opened.
 */
export function addresses(root, env, only = null) {
  const { values } = loadConfig({ root, env });
  const out = {};
  for (const f of FIELDS.values()) {
    if (f.kind !== 'wallet' || (only && !only.includes(f.wallet))) continue;
    const s = fieldStatus(f, values, root);
    if (s.address) out[f.wallet] = s.address;
  }
  return { out, values };
}

/**
 * Saves submitted values. Every value is checked first; if one fails nothing is written. A wallet that is
 * already set is replaced only when its key is in `replace` (the page asks first).
 * @param {Record<string,string>} submitted KEY → value
 * @param {string[]} replace wallet keys the person agreed to replace
 * @returns {{changed:string[]}} key names only
 */
export function save(root, env, submitted, replace = []) {
  if (!submitted || typeof submitted !== 'object' || Array.isArray(submitted)) throw new SetupError('bad_request');
  const entries = Object.entries(submitted);
  if (entries.length === 0) throw new SetupError('bad_request');
  const problems = [];
  const checked = new Map(); // KEY → the text to store
  for (const [key, value] of entries) {
    const r = checkField(key, value);
    if (!r.ok) problems.push({ key: FIELDS.has(key) ? key : 'unknown', reason: r.reason, ...(r.code ? { code: r.code } : {}) });
    checked.set(key, r.value ?? value);
  }
  if (problems.length) throw new SetupError('invalid', problems);

  const { values } = loadConfig({ root, env });
  const set = {};
  const remove = [];
  const wallets = [];
  for (const [key, value] of entries) {
    const f = FIELDS.get(key);
    if (f.kind !== 'wallet') {
      set[key] = value;
      continue;
    }
    const w = wallet(key);
    const legacy = w.legacy.filter((l) => values.has(l));
    const isSet = Boolean(values.get(key)) || legacy.some((l) => values.get(l));
    if (isSet && !replace.includes(key)) problems.push({ key, reason: 'already set; confirm to replace it' });
    wallets.push({ w, text: `${checked.get(key).trim()}\n` });
    set[key] = w.file;
    remove.push(...legacy); // a key entered again replaces its old .env lines too
  }
  if (problems.length) throw new SetupError('confirm', problems);
  // The key files first, then .env: .env never names a file that is not there.
  for (const { w, text } of wallets) {
    const path = join(root, w.file);
    if (existsSync(path)) replaceSecretFile(path, text);
    else createSecretFile(path, text);
  }
  const { changed } = updateEnvFile(root, { set, remove }, env);
  // A replaced key keeps its path, so its .env line is the same; the wallet did change.
  return { changed: [...new Set([...wallets.map(({ w }) => w.key), ...changed])] };
}

/** Sets the four .env lines of a network choice (`NETWORKS`). @returns {{changed:string[]}} key names only */
export function saveNetworks(root, env, name) {
  if (typeof name !== 'string' || !Object.hasOwn(NETWORKS, name)) throw new SetupError('bad_request');
  return updateEnvFile(root, { set: { ...NETWORKS[name] } }, env);
}

/** Makes the group's missing development keys (`make keys-dev`; an existing file is kept). */
export async function generate(root, env, groupId) {
  const g = GROUPS.find((x) => x.id === groupId);
  if (!g || g.devkeys.length === 0) throw new SetupError('bad_request');
  const results = await keysDev({ root, env, log: () => {}, confirm: async () => false, only: g.devkeys });
  return results.map((r) => ({ key: r.key, status: r.status.startsWith('created') ? 'created' : r.status.startsWith('exists') ? 'kept' : 'skipped' }));
}

/** `make wallets-migrate`, confirmed on the page. Answers key names and reasons only. */
export async function migrateWallets(root, env) {
  const r = await migrate({ root, env, yes: true, log: () => {} });
  return { moved: r.moved, skipped: r.skipped.map((s) => ({ key: s.key, reason: s.reason })) };
}
