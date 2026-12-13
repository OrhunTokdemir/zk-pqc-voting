// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Reading KEY=VALUE env files (.env, .env.ci, .env.example) for the repo scripts.
//
// Rules (see CLAUDE.md §1):
// - This module returns values to its callers but never prints them; error messages carry the file name,
//   the line number and the key, never a value.
// - Which file overlays the `.env.example` defaults (the "layer"):
//     ZKV_CONFIG=e2e → `.env.e2e`, the end-to-end test's public settings (`make e2e`), locally and in CI;
//     otherwise in CI (CI=true or GITHUB_ACTIONS=true) → `.env.ci`;
//     otherwise → `.env` when it exists.
//   Any other ZKV_CONFIG value is an error. With `.env.ci` and `.env.e2e`, `.env` is never opened and only the
//   `anvil` and `arlocal` profiles are accepted. Same rules as crates/config (shared test cases).
// - Which keys are secret is read from the `[SIR]` markers in `.env.example`: a comment block that contains
//   `[SIR]` marks the KEY= lines that directly follow it.

import { existsSync, readFileSync } from 'node:fs';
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
 * The overlay layer the environment selects.
 * @returns {{file:'.env'|'.env.ci'|'.env.e2e', locked:boolean, label:string}}
 */
export function layer(env = process.env) {
  const name = env.ZKV_CONFIG ?? '';
  if (name === 'e2e') return { file: '.env.e2e', locked: true, label: 'e2e' };
  // The value is not echoed: an error message never carries a value.
  if (name !== '') throw new EnvFileError("ZKV_CONFIG: unknown layer (only 'e2e' is defined)");
  if (isCI(env)) return { file: '.env.ci', locked: true, label: 'CI' };
  return { file: '.env', locked: false, label: '' };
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
  const { file: overlayName, locked, label } = layer(env);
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
  return { source, values, schema };
}
