// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Reading KEY=VALUE env files (.env, .env.ci, .env.example) for the repo scripts.
//
// Rules (see CLAUDE.md §1):
// - This module returns values to its callers but never prints them; error messages carry the file name,
//   the line number and the key, never a value.
// - Which file overlays the `.env.example` defaults (the "layer"):
//     ZKV_CONFIG=e2e → `.env.e2e`, the end-to-end test's public settings (`make e2e`), locally and in CI;
//     ZKV_CONFIG=demo-sepolia, demo-turbo-dev, demo-sepolia-turbo-dev or demo-sepolia-arweave-mainnet → `.env` with
//       the networks the person chose on the page of `make demo` (DEMO_LAYERS): the file's own network lines do not
//       count. Never in CI;
//     otherwise in CI (CI=true or GITHUB_ACTIONS=true) → `.env.ci`;
//     otherwise → `.env` when it exists.
//   Any other ZKV_CONFIG value is an error. With `.env.ci` and `.env.e2e`, `.env` is never opened and only the
//   `anvil` and `arlocal` profiles are accepted. Same rules as crates/config (shared test cases).
// - Which keys are secret is read from the `[SIR]` markers in `.env.example`: a comment block that contains
//   `[SIR]` marks the KEY= lines that directly follow it.
// - Writing (`updateEnvFile`, for the setup UI and `make wallets-migrate`): only the KEY= lines that change are
//   touched, every other line (comments, blank lines, order) is kept byte for byte; a missing .env starts as a
//   copy of .env.example; the new text goes to a temporary file in the same directory, is flushed, and is then
//   renamed over .env, so a crash leaves either the old or the new file, never half of one; the result is mode
//   0600. The CI and end-to-end layers are never written.

import { randomBytes } from 'node:crypto';
import {
  closeSync, constants, existsSync, fsyncSync, lstatSync, openSync, readFileSync, renameSync, unlinkSync, writeSync,
} from 'node:fs';
import { join } from 'node:path';

const KEY_RE = /^[A-Z][A-Z0-9_]*$/;

/** Error whose message never contains a value. */
export class EnvFileError extends Error {
  name = 'EnvFileError';
}

/** True when running under CI (GitHub Actions sets both). */
export function isCI(env = process.env) {
  return env.CI === 'true' || env.GITHUB_ACTIONS === 'true';
}

/**
 * The layers of a mock election on live networks (`make demo`): `.env` (the owner's wallets) with these settings
 * instead of its own. The list is closed: no name leads to Ethereum's main network, and only the last one to Arweave's
 * (permanent; the owner's decision of 2026-12-24), whatever `.env` says. ARWEAVE_MAINNET_MAX_AR is the switch of
 * Arweave's main network, not an amount: the page's own question takes its place there, and every other layer keeps it
 * off. The database schema is the demo's own, so a run never resets the data of `make e2e-sepolia`; the empty gateway
 * means the profile's default. crates/config has the same list (shared test cases).
 */
export const DEMO_LAYERS = Object.freeze(Object.fromEntries([
  ['demo-sepolia', 'sepolia', 'arlocal'],
  ['demo-turbo-dev', 'anvil', 'turbo-dev'],
  ['demo-sepolia-turbo-dev', 'sepolia', 'turbo-dev'],
  ['demo-sepolia-arweave-mainnet', 'sepolia', 'arweave-mainnet'],
].map(([name, eth, arweave]) => [name, Object.freeze({
  ETH_PROFILE: eth, ARWEAVE_PROFILE: arweave, ARWEAVE_GATEWAY_URL: '', VOTING_DB_SCHEMA: 'demo', EDEVLET_DB_SCHEMA: 'demo',
  ARWEAVE_MAINNET_MAX_AR: arweave === 'arweave-mainnet' ? '0.01' : '0',
})])));

/**
 * The overlay layer the environment selects. `locked`: a committed, public layer, for which `.env` is never opened.
 * `fixed`: settings that replace the file's (DEMO_LAYERS), or null. Only the plain `.env` layer may be written.
 * @returns {{file:'.env'|'.env.ci'|'.env.e2e', locked:boolean, label:string, fixed:Record<string,string>|null, writable:boolean}}
 */
export function layer(env = process.env) {
  const name = env.ZKV_CONFIG ?? '';
  if (name === 'e2e') return { file: '.env.e2e', locked: true, label: 'e2e', fixed: null, writable: false };
  if (Object.hasOwn(DEMO_LAYERS, name)) {
    if (isCI(env)) throw new EnvFileError("ZKV_CONFIG: the demo's live networks are never used in CI");
    return { file: '.env', locked: false, label: 'demo', fixed: DEMO_LAYERS[name], writable: false };
  }
  // The value is not echoed: an error message never carries a value.
  if (name !== '') throw new EnvFileError("ZKV_CONFIG: unknown layer ('e2e' or one of the demo's)");
  if (isCI(env)) return { file: '.env.ci', locked: true, label: 'CI', fixed: null, writable: false };
  return { file: '.env', locked: false, label: '', fixed: null, writable: true };
}

/**
 * Splits env-file text into entries. Supports `KEY=value`, `export KEY=value`, and values wrapped in single or
 * double quotes (no escapes, no variable expansion). Comments and blank lines are kept as markers so that the
 * `[SIR]` blocks of `.env.example` can be read.
 * @returns {Array<{type:'blank'}|{type:'comment',text:string}|{type:'pair',key:string,value:string,line:number}>}
 */
export function tokenize(text, fileName = 'env file') {
  const out = [];
  const lines = text.split(/\r?\n/);
  lines.forEach((raw, i) => {
    const line = raw.trim();
    if (line === '') return out.push({ type: 'blank' });
    if (line.startsWith('#')) return out.push({ type: 'comment', text: line.slice(1).trim() });
    const body = line.startsWith('export ') ? line.slice(7).trimStart() : line;
    const eq = body.indexOf('=');
    const key = eq > 0 ? body.slice(0, eq).trim() : '';
    if (!KEY_RE.test(key)) throw new EnvFileError(`${fileName}:${i + 1}: not a KEY=value line`);
    let value = body.slice(eq + 1).trim();
    const q = value[0];
    if ((q === '"' || q === "'") && value.length >= 2 && value.endsWith(q)) value = value.slice(1, -1);
    else if (q === '"' || q === "'") throw new EnvFileError(`${fileName}:${i + 1}: ${key}: unterminated quote`);
    out.push({ type: 'pair', key, value, line: i + 1 });
  });
  return out;
}

/** KEY → value map. A key given twice is an error (which one wins would be ambiguous). */
export function parseEnv(text, fileName = 'env file') {
  const map = new Map();
  for (const t of tokenize(text, fileName)) {
    if (t.type !== 'pair') continue;
    if (map.has(t.key)) throw new EnvFileError(`${fileName}:${t.line}: ${t.key} is defined more than once`);
    map.set(t.key, t.value);
  }
  return map;
}

/**
 * Reads the schema from `.env.example`.
 * - `marked`: the key follows a `[SIR]` comment block.
 * - `secret`: marked and empty in the example → a real secret the user enters (wallet key, API key, RPC URL…).
 * - `file`: the value is a path (`*_FILE`, `*_PATH`); `secretFile`: the file's CONTENT is secret (not `.pub`).
 * @returns {Map<string,{key:string, example:string, marked:boolean, secret:boolean, file:boolean, secretFile:boolean}>}
 */
export function parseSchema(exampleText) {
  const schema = new Map();
  let blockHasSir = false; // inside or right after a comment block containing [SIR]
  let prev = 'blank';
  for (const t of tokenize(exampleText, '.env.example')) {
    if (t.type === 'blank') {
      blockHasSir = false;
    } else if (t.type === 'comment') {
      if (prev !== 'comment') blockHasSir = false; // a new comment block starts
      if (t.text.includes('[SIR]')) blockHasSir = true;
    } else {
      const file = /_(FILE|PATH)$/.test(t.key);
      const marked = blockHasSir;
      schema.set(t.key, {
        key: t.key,
        example: t.value,
        marked,
        secret: marked && t.value === '',
        file,
        secretFile: file && /_FILE$/.test(t.key) && !t.value.endsWith('.pub'),
      });
    }
    prev = t.type;
  }
  return schema;
}

/**
 * Loads the configuration for the repo scripts: the `.env.example` defaults overlaid with the file of the
 * selected layer (see `layer`). With a locked layer (CI, e2e) `.env` is never opened and only anvil/arlocal
 * are accepted.
 * @returns {{source:'.env'|'.env.ci'|'.env.e2e'|'.env.example', values:Map<string,string>, schema:ReturnType<typeof parseSchema>}}
 */
export function loadConfig({ root, env = process.env } = {}) {
  const examplePath = join(root, '.env.example');
  const schema = parseSchema(readFileSync(examplePath, 'utf8'));
  const values = new Map([...schema.values()].map((s) => [s.key, s.example]));
  let source = '.env.example';
  const { file: overlayName, locked, label, fixed } = layer(env);
  const overlayPath = join(root, overlayName);
  if (existsSync(overlayPath)) {
    for (const [k, v] of parseEnv(readFileSync(overlayPath, 'utf8'), overlayName)) values.set(k, v);
    source = overlayName;
  } else if (locked) {
    throw new EnvFileError(`${label}: ${overlayName} is missing`);
  }
  if (locked) {
    for (const [key, allowed] of [['ETH_PROFILE', 'anvil'], ['ARWEAVE_PROFILE', 'arlocal']]) {
      if (values.get(key) !== allowed) throw new EnvFileError(`${label}: ${key} may only be '${allowed}'`);
    }
  }
  // After the file: what the person chose on the page wins.
  for (const [k, v] of Object.entries(fixed ?? {})) values.set(k, v);
  return { source, values, schema };
}

/**
 * The text of `value` on a KEY= line, so that `tokenize` reads back exactly `value`. Plain when that is safe;
 * otherwise in single quotes, or double quotes when the value holds a single quote (the format has no escapes,
 * so a value with both kinds, or with a line break, cannot be written).
 */
export function formatValue(key, value) {
  if (typeof value !== 'string') throw new EnvFileError(`${key}: the value must be text`);
  if (/[\r\n\0]/.test(value)) throw new EnvFileError(`${key}: a value cannot contain a line break`);
  // tokenize trims the value and strips one pair of matching quotes, so a plain value must not start or end
  // with white space and must not start with a quote.
  const plain = value === '' || (!/^\s|\s$/.test(value) && !/^['"]/.test(value));
  if (plain) return value;
  if (!value.includes("'")) return `'${value}'`;
  if (!value.includes('"')) return `"${value}"`;
  throw new EnvFileError(`${key}: a value cannot contain both kinds of quote`);
}

/** The key of one line of an env file, or null for a comment or blank line (same rules as `tokenize`). */
function lineKey(raw) {
  const line = raw.trim();
  if (line === '' || line.startsWith('#')) return null;
  const body = line.startsWith('export ') ? line.slice(7).trimStart() : line;
  return body.slice(0, body.indexOf('=')).trim();
}

/**
 * Applies `changes` to the text of an env file and returns the new text. Pure; `updateEnvFile` does the I/O.
 * - `set`: KEY → value. An existing line is replaced in place (an `export ` prefix is kept); a missing key is
 *   appended at the end.
 * - `replace`: OLD → [NEW, value]. The OLD line becomes `NEW=value` in its place (used to move a legacy key);
 *   when OLD is absent, NEW is set as with `set`.
 * - `remove`: the lines of these keys are deleted.
 * @param {string} text
 * @param {{set?:Record<string,string>, replace?:Record<string,[string,string]>, remove?:string[]}} changes
 * @returns {{text:string, changed:string[]}} `changed`: the keys whose line changed (names only)
 */
export function applyChanges(text, changes, fileName = '.env') {
  const values = parseEnv(text, fileName); // refuses malformed lines and duplicate keys before anything changes
  const set = new Map(Object.entries(changes.set ?? {}));
  const replace = new Map(Object.entries(changes.replace ?? {}));
  const remove = new Set(changes.remove ?? []);
  const all = [...set.keys(), ...remove, ...replace.keys(), ...[...replace.values()].map(([k]) => k)];
  for (const k of all) if (!KEY_RE.test(k)) throw new EnvFileError('not a configuration key (A-Z, 0-9, _)'); // not echoed: it could be a value
  const targets = [...replace.values()].map(([k]) => k);
  for (const k of [...set.keys(), ...targets]) {
    if (remove.has(k) || replace.has(k) || (set.has(k) && targets.includes(k))) {
      throw new EnvFileError(`${k}: changed twice in one update`);
    }
  }
  // A replacement's new key must not already be on another line, or it would end up twice in the file.
  for (const [oldKey, [newKey, v]] of replace) {
    if (!values.has(oldKey)) {
      set.set(newKey, v);
      replace.delete(oldKey);
    } else if (values.has(newKey)) {
      throw new EnvFileError(`${newKey}: already in ${fileName}; remove ${oldKey} by hand`);
    }
  }
  const changed = new Set();
  const out = [];
  const lines = text.split('\n');
  for (const raw of lines) {
    const key = lineKey(raw);
    if (key === null) {
      out.push(raw);
      continue;
    }
    const cr = raw.endsWith('\r') ? '\r' : '';
    const prefix = raw.trimStart().startsWith('export ') ? 'export ' : '';
    if (remove.has(key)) {
      changed.add(key);
      continue;
    }
    if (replace.has(key)) {
      const [newKey, v] = replace.get(key);
      out.push(`${prefix}${newKey}=${formatValue(newKey, v)}${cr}`);
      changed.add(key).add(newKey);
      continue;
    }
    if (set.has(key)) {
      const v = set.get(key);
      if (values.get(key) !== v) {
        out.push(`${prefix}${key}=${formatValue(key, v)}${cr}`);
        changed.add(key);
      } else {
        out.push(raw); // same value: the line stays byte for byte
      }
      set.delete(key);
      continue;
    }
    out.push(raw);
  }
  // Keys not in the file yet go at the end, after a final newline.
  if (set.size) {
    if (out.length && out[out.length - 1] === '') out.pop(); // the split's empty piece after a final newline
    for (const [k, v] of set) {
      out.push(`${k}=${formatValue(k, v)}`);
      changed.add(k);
    }
    out.push('');
  }
  const result = out.join('\n');
  parseEnv(result, fileName); // the result must read back (and have each key once)
  return { text: result, changed: [...changed] };
}

/**
 * Applies `changes` (see `applyChanges`) to `<root>/.env`, starting from `.env.example` when .env does not exist.
 * Never writes .env.ci or .env.e2e, nor .env while a demo's layer replaces some of its lines: refuses there.
 * @returns {{created:boolean, changed:string[]}} key names only
 */
export function updateEnvFile(root, changes, env = process.env) {
  if (!layer(env).writable) throw new EnvFileError('only the plain .env layer is written: the CI, end-to-end and demo layers are never written');
  const path = join(root, '.env');
  let text;
  let created = false;
  if (existsSync(path)) {
    // Renaming over a link would replace the link, not the file it points at; refuse rather than surprise.
    if (!lstatSync(path).isFile()) throw new EnvFileError('.env is not a regular file');
    text = readFileSync(path, 'utf8');
  } else {
    text = readFileSync(join(root, '.env.example'), 'utf8');
    created = true;
  }
  const { text: next, changed } = applyChanges(text, changes, created ? '.env.example' : '.env');
  if (!created && changed.length === 0) return { created, changed };
  const tmp = join(root, `.env.tmp-${process.pid}-${randomBytes(4).toString('hex')}`);
  const fd = openSync(tmp, constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL | (constants.O_NOFOLLOW ?? 0), 0o600);
  try {
    try {
      const buf = Buffer.from(next, 'utf8');
      for (let off = 0; off < buf.length;) off += writeSync(fd, buf, off, buf.length - off);
      fsyncSync(fd);
    } finally {
      closeSync(fd);
    }
    renameSync(tmp, path);
  } catch (e) {
    try { unlinkSync(tmp); } catch { /* already gone */ }
    throw e instanceof EnvFileError ? e : new EnvFileError(`.env: cannot be written (${e.code ?? 'error'})`);
  }
  // The directory entry: flush it too, so the rename survives a crash (not possible on every platform).
  try {
    const dfd = openSync(root, constants.O_RDONLY);
    try { fsyncSync(dfd); } finally { closeSync(dfd); }
  } catch { /* best effort */ }
  return { created, changed };
}
