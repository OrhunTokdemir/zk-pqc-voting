// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The real-network wallet keys and where they live (docs/decisions.md, "Faz 13", "Cüzdan anahtarlarının yeri").
//
// Each wallet key is a file of its own, mode 0600, under secrets/wallets/ by default; the configuration holds only
// its path (`*_FILE`). The keys used to be lines of .env (`SEPOLIA_PRIVATE_KEY=…`); those "legacy" lines are no
// longer read: a program that needs a key refuses to run while its legacy line is still set, and names the
// command that moves it (`make wallets-migrate`).
//
// This module has no dependencies (the arweave-writer imports it too). It checks the SHAPE of a key only; the
// deeper checks (is it a valid secp256k1 / Ed25519 key, the derived address) are in scripts/doctor.mjs.
// Like every repo script, it never prints a value and its error messages never contain one.

import { randomBytes } from 'node:crypto';
import {
  closeSync, constants, existsSync, fstatSync, fsyncSync, lstatSync, mkdirSync, openSync, readFileSync, renameSync,
  unlinkSync, writeSync,
} from 'node:fs';
import { basename, dirname, isAbsolute, join } from 'node:path';

/** Error whose message never contains a value. */
export class WalletError extends Error {
  name = 'WalletError';
}

/** The fields of an Arweave (RSA) JWK; all base64url. */
export const JWK_FIELDS = Object.freeze(['n', 'e', 'd', 'p', 'q', 'dp', 'dq', 'qi']);

/**
 * The wallet files. `legacy`: the .env lines that held the key before; `file`: where the setup UI and
 * `make wallets-migrate` put a new file (relative to the repository root).
 */
export const WALLETS = Object.freeze([
  Object.freeze({
    key: 'SEPOLIA_PRIVATE_KEY_FILE',
    name: 'sepolia',
    legacy: Object.freeze(['SEPOLIA_PRIVATE_KEY']),
    file: 'secrets/wallets/sepolia-private-key',
  }),
  Object.freeze({
    key: 'SOLANA_PRIVATE_KEY_FILE',
    name: 'solana',
    legacy: Object.freeze(['SOLANA_PRIVATE_KEY']),
    file: 'secrets/wallets/solana-devnet-private-key',
  }),
  Object.freeze({
    key: 'ARWEAVE_JWK_FILE',
    name: 'arweave',
    legacy: Object.freeze(['KTY', ...JWK_FIELDS].map((f) => `ARWEAVE_JWK_${f.toUpperCase()}`)),
    file: 'secrets/wallets/arweave.jwk.json',
  }),
]);

/** The wallet entry of a config key (`SEPOLIA_PRIVATE_KEY_FILE`), or undefined. */
export function wallet(key) {
  return WALLETS.find((w) => w.key === key);
}

/**
 * The legacy lines still set (non-empty) in the loaded configuration.
 * @param {Map<string,string>} values
 * @returns {Array<{legacy:string, key:string}>}
 */
export function legacyKeysSet(values) {
  const out = [];
  for (const w of WALLETS) for (const l of w.legacy) if (values.get(l)) out.push({ legacy: l, key: w.key });
  return out;
}

/** The message for a legacy line that is still set. */
export function legacyMessage(legacy, key) {
  return `${legacy} is set in .env, but .env no longer holds wallet keys: run make wallets-migrate (moves it to a 0600 file and sets ${key})`;
}

/** Throws when one of `w`'s legacy lines is still set. */
export function refuseLegacy(values, w) {
  for (const l of w.legacy) if (values.get(l)) throw new WalletError(legacyMessage(l, w.key));
}

/** The absolute path in `key`, relative paths from `root`; null when unset. */
export function walletPath(values, key, root) {
  const p = values.get(key) ?? '';
  if (!p) return null;
  return isAbsolute(p) ? p : join(root, p);
}

/**
 * Reads a secret file the way the Rust services do (crates/config `read_secret_file`): a regular file (not a
 * link), not readable by group or others. Returns the bytes; the caller wipes them.
 * @param {string} path
 * @param {string} label the config key, for messages
 */
export function readSecretBytes(path, label) {
  let fd;
  try {
    // O_NOFOLLOW: a link is refused, so the check below is about the file that is read.
    fd = openSync(path, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0));
  } catch (e) {
    throw new WalletError(`${label}: cannot be read (${e.code === 'ELOOP' ? 'a symbolic link' : (e.code ?? 'error')})`);
  }
  try {
    const st = fstatSync(fd);
    if (!st.isFile()) throw new WalletError(`${label}: not a regular file`);
    if (process.platform !== 'win32' && (st.mode & 0o077) !== 0) {
      throw new WalletError(`${label}: readable by group or others; run chmod 600 on it`);
    }
    return readFileSync(fd);
  } finally {
    closeSync(fd);
  }
}

/**
 * The text of the wallet file named by `key` (surrounding white space removed), or null when the key is unset.
 * Throws when a legacy line is still set, or the file cannot be read.
 */
export function readWalletText(values, key, root) {
  const w = wallet(key);
  if (!w) throw new WalletError(`${key}: not a wallet key`);
  refuseLegacy(values, w);
  const path = walletPath(values, key, root);
  if (!path) return null;
  const bytes = readSecretBytes(path, key);
  try {
    return bytes.toString('utf8').trim();
  } finally {
    bytes.fill(0);
  }
}

// ---------------------------------------------------------------------------------------------------------
// Shapes. Each returns {ok:true} or {ok:false, reason}; a reason never contains the input.

const HEX32 = /^0x[0-9a-fA-F]{64}$/;
// A 64-byte Solana secret key in base58 is 86–88 characters; the alphabet has no 0, O, I, l.
const BASE58_SECRET = /^[1-9A-HJ-NP-Za-km-z]{86,88}$/;
const B64URL = /^[A-Za-z0-9_-]+$/;

/** A Sepolia (Ethereum) private key: `0x` and 64 hex characters. */
export function sepoliaShape(text) {
  return HEX32.test(text) ? { ok: true } : { ok: false, reason: 'invalid format (expected 0x + 64 hex characters)' };
}

/** A Solana secret key as Phantom exports it: base58 of 64 bytes (seed ‖ public key). */
export function solanaShape(text) {
  return BASE58_SECRET.test(text) ? { ok: true } : { ok: false, reason: 'invalid format (expected a base58 64-byte secret key)' };
}

/**
 * An Arweave wallet file: a JSON RSA JWK with every private field. Returns the parsed key on success.
 * @returns {{ok:true, jwk:Record<string,string>}|{ok:false, reason:string}}
 */
export function arweaveShape(text) {
  let jwk;
  try {
    jwk = JSON.parse(text);
  } catch {
    return { ok: false, reason: 'not JSON (expected an Arweave JWK file)' };
  }
  if (!jwk || typeof jwk !== 'object' || Array.isArray(jwk)) return { ok: false, reason: 'not a JWK object' };
  if (jwk.kty !== 'RSA') return { ok: false, reason: 'kty is not RSA' };
  for (const f of JWK_FIELDS) {
    if (typeof jwk[f] !== 'string' || !B64URL.test(jwk[f])) return { ok: false, reason: `field ${f} is missing or not base64url` };
  }
  return { ok: true, jwk };
}

/** The shape check of a wallet by name. */
export const SHAPES = Object.freeze({ sepolia: sepoliaShape, solana: solanaShape, arweave: arweaveShape });

/**
 * Creates `path` with mode 0600 and writes `data`; refuses an existing file (O_EXCL), so nothing is replaced.
 * The directory is created with mode 0700 when missing.
 */
export function createSecretFile(path, data) {
  const dir = dirname(path);
  if (!existsSync(dir)) mkdirSync(dir, { recursive: true, mode: 0o700 });
  else if (lstatSync(dir).isSymbolicLink()) throw new WalletError('the wallet directory is a symbolic link');
  let fd;
  try {
    fd = openSync(path, constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL | (constants.O_NOFOLLOW ?? 0), 0o600);
  } catch (e) {
    throw new WalletError(`cannot create the wallet file (${e.code === 'EEXIST' ? 'it already exists' : (e.code ?? 'error')})`);
  }
  try {
    const buf = Buffer.isBuffer(data) ? data : Buffer.from(data, 'utf8');
    // writeSync may write less than asked; loop until everything is on disk, then flush it.
    for (let off = 0; off < buf.length;) off += writeSync(fd, buf, off, buf.length - off);
    fsyncSync(fd);
  } finally {
    closeSync(fd);
  }
}

/**
 * Writes `data` to `path` with mode 0600, replacing the file that is there (the setup UI's "replace key"): the
 * new content goes to a temporary file in the same directory first and is then renamed over `path`, so the old
 * key stays whole until the new one is on disk. A link at `path` is refused.
 */
export function replaceSecretFile(path, data) {
  if (existsSync(path) && !lstatSync(path).isFile()) throw new WalletError('the wallet file is not a regular file');
  const tmp = join(dirname(path), `.${basename(path)}.tmp-${process.pid}-${randomBytes(4).toString('hex')}`);
  createSecretFile(tmp, data);
  try {
    renameSync(tmp, path);
  } catch (e) {
    try { unlinkSync(tmp); } catch { /* already gone */ }
    throw new WalletError(`cannot replace the wallet file (${e.code ?? 'error'})`);
  }
}

