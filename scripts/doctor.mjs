#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// make doctor: shows whether each secret is set (AYARLI / BOŞ), whether secret files exist with mode 600,
// the PUBLIC information derived from secrets (Ethereum, Solana and Arweave addresses; balances with
// --balance) and whether the tool versions match the pinned ones.
//
// It NEVER prints a value: not in normal output, not in error messages. Library and network errors are
// replaced by generic messages because they could echo their input (a key, an RPC URL with an API key).
// In CI it reads .env.ci and never opens .env.
//
// Usage: node scripts/doctor.mjs [--root <dir>] [--balance]

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, statSync } from 'node:fs';
import { dirname, isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { ed25519 } from '@noble/curves/ed25519.js';
import { secp256k1 } from '@noble/curves/secp256k1.js';
import { keccak_256 } from '@noble/hashes/sha3.js';
import { bytesToHex, hexToBytes } from '@noble/hashes/utils.js';
import { base58, base64url } from '@scure/base';
import { EnvFileError, isCI, loadConfig, parseEnv } from './lib/envfile.mjs';

/** Public RPC endpoints used when the user has not configured one (rate limited). */
export const PUBLIC_RPC = {
  sepolia: 'https://ethereum-sepolia-rpc.publicnode.com',
  solanaDevnet: 'https://api.devnet.solana.com',
};


/** Secret files that may be left unset. */
const OPTIONAL_SECRET_FILES = new Set([
  'EDEVLET_TLS_KEY_FILE',
  'VOTING_SERVER_TLS_KEY_FILE',
  'RELAY_TLS_KEY_FILE',
  'OHTTP_GATEWAY_TLS_KEY_FILE',
  'ADMIN_API_TLS_KEY_FILE',
]);
const HEX32 = /^0x[0-9a-fA-F]{64}$/;
const B64URL = /^[A-Za-z0-9_-]+$/;

// ---------------------------------------------------------------------------------------------------------
// Derivations (public information only). Each returns {ok:true, value} or {ok:false, reason}; a reason never
// contains the input.

export function ethAddress(privHex) {
  if (!HEX32.test(privHex)) return { ok: false, reason: 'invalid format (expected 0x + 64 hex characters)' };
  try {
    const pub = secp256k1.getPublicKey(hexToBytes(privHex.slice(2)), false);
    return { ok: true, value: `0x${bytesToHex(keccak_256(pub.slice(1)).slice(-20))}` };
  } catch {
    return { ok: false, reason: 'not a valid secp256k1 private key' };
  }
}

/** Phantom-style base58 secret key (64 bytes = seed ‖ public key) or a 32-byte seed. */
export function solanaAddress(secret) {
  let bytes;
  try {
    bytes = base58.decode(secret);
  } catch {
    return { ok: false, reason: 'invalid format (expected base58)' };
  }
  if (bytes.length !== 64 && bytes.length !== 32) return { ok: false, reason: 'invalid length (expected 64 or 32 bytes)' };
  try {
    const pub = ed25519.getPublicKey(bytes.slice(0, 32));
    if (bytes.length === 64 && bytesToHex(pub) !== bytesToHex(bytes.slice(32))) {
      return { ok: false, reason: 'the public half does not match the seed' };
    }
    return { ok: true, value: base58.encode(pub) };
  } catch {
    return { ok: false, reason: 'not a valid ed25519 key' };
  }
}

/** Arweave address = base64url(SHA-256(n)). */
export function arweaveAddress(n) {
  if (!B64URL.test(n)) return { ok: false, reason: 'invalid format (expected base64url)' };
  try {
    const nBytes = base64url.decode(n.padEnd(n.length + ((4 - (n.length % 4)) % 4), '='));
    if (nBytes.length < 256) return { ok: false, reason: 'modulus too short for an Arweave RSA key' };
    return { ok: true, value: base64url.encode(createHash('sha256').update(nBytes).digest()).replace(/=+$/, '') };
  } catch {
    return { ok: false, reason: 'invalid base64url' };
  }
}

/** URLs: https (or http only for localhost). The reason never echoes the URL. */
export function checkUrl(u) {
  try {
    const url = new URL(u);
    const local = ['localhost', '127.0.0.1', '[::1]'].includes(url.hostname);
    if (url.protocol === 'https:' || (url.protocol === 'http:' && local)) return { ok: true };
    return { ok: false, reason: 'must be an https URL' };
  } catch {
    return { ok: false, reason: 'not a valid URL' };
  }
}

// ---------------------------------------------------------------------------------------------------------

async function rpc(url, body) {
  const ctrl = AbortSignal.timeout(10_000);
  let res;
  try {
    res = await fetch(url, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body), signal: ctrl });
  } catch {
    throw new Error('request failed (network or timeout)');
  }
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  const j = await res.json().catch(() => null);
  if (!j || j.error || j.result === undefined) throw new Error('unexpected RPC response');
  return j.result;
}

function formatUnits(intStr, decimals) {
  const s = intStr.padStart(decimals + 1, '0');
  const whole = s.slice(0, -decimals);
  const frac = s.slice(-decimals).replace(/0+$/, '');
  return frac ? `${whole}.${frac}` : whole;
}

function toolVersion(cmd, args, cwd) {
  try {
    return execFileSync(cmd, args, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'], timeout: 15_000 }).trim().split('\n')[0];
  } catch {
    return null;
  }
}

// ---------------------------------------------------------------------------------------------------------

export async function run({ root, balance = false, env = process.env, out = console.log } = {}) {
  const lines = [];
  let failures = 0;
  const item = (status, label, detail = '') => {
    if (status === 'fail') failures += 1;
    lines.push(`  [${status.padEnd(4)}] ${label.padEnd(30)} ${detail}`.trimEnd());
  };

  const { source, values, schema } = loadConfig({ root, env });
  const get = (k) => values.get(k) ?? '';

  lines.push(`Configuration: ${source}${isCI(env) ? ' (CI: .env is never opened)' : ''}`);
  if (source === '.env') {
    const mode = statSync(join(root, '.env')).mode & 0o777;
    item(mode === 0o600 ? 'ok' : 'fail', '.env permissions', mode === 0o600 ? 'mode 600' : `mode ${mode.toString(8)} (should be 600: chmod 600 .env)`);
  } else if (!isCI(env)) {
    lines.push('  (no .env: using the .env.example defaults; real-network secrets are not needed before phase 14)');
  }
  const unknown = source === '.env' ? [...parseEnv(readFileSync(join(root, '.env'), 'utf8'), '.env').keys()].filter((k) => !schema.has(k)) : [];
  if (unknown.length) item('warn', 'unknown keys in .env', `${unknown.join(', ')} (not in .env.example)`);

  lines.push('', 'Secrets (value never shown):');
  const formatChecks = {
    SEPOLIA_PRIVATE_KEY: ethAddress,
    SOLANA_PRIVATE_KEY: solanaAddress,
    ARWEAVE_JWK_N: arweaveAddress,
    SEPOLIA_RPC_URL: checkUrl,
    MAINNET_RPC_URL: checkUrl,
    ETH_FORK_URL: checkUrl,
    SOLANA_RPC_URL: checkUrl,
  };
  for (const s of schema.values()) {
    if (!s.secret) continue;
    const v = get(s.key);
    if (!v) {
      item('ok', s.key, 'BOŞ');
      continue;
    }
    const check = formatChecks[s.key] ?? (s.key.startsWith('ARWEAVE_JWK_') ? (x) => (B64URL.test(x) ? { ok: true } : { ok: false, reason: 'invalid format (expected base64url)' }) : null);
    const r = check ? check(v) : { ok: true };
    item(r.ok ? 'ok' : 'fail', s.key, r.ok ? 'AYARLI' : `AYARLI, ${r.reason}`);
  }
  if (isCI(env)) {
    const leaked = [...schema.values()].filter((s) => s.secret && get(s.key));
    if (leaked.length) item('fail', 'CI secrets', `${leaked.map((s) => s.key).join(', ')} must be empty in CI`);
  }

  lines.push('', 'Secret files (content never shown):');
  for (const s of schema.values()) {
    if (!s.secretFile) continue;
    const p = get(s.key);
    if (!p) {
      // TLS keys are optional: without one the service serves plain HTTP, on 127.0.0.1 only.
      if (OPTIONAL_SECRET_FILES.has(s.key)) item('ok', s.key, 'not set (plain HTTP on 127.0.0.1)');
      else item('warn', s.key, 'path not set');
      continue;
    }
    const abs = isAbsolute(p) ? p : resolve(root, p);
    if (!existsSync(abs)) {
      item('warn', s.key, `${p}: missing (make keys-dev)`);
      continue;
    }
    const st = statSync(abs);
    const mode = st.mode & 0o777;
    // Seeds and raw keys are 32 bytes; TLS private keys are PEM text of varying size.
    const sizeOk = !/SEED|KEY_FILE/.test(s.key) || /_TLS_/.test(s.key) || st.size === 32;
    if (mode !== 0o600) item('fail', s.key, `${p}: mode ${mode.toString(8)} (should be 600)`);
    else if (!sizeOk) item('fail', s.key, `${p}: unexpected size (expected 32 bytes)`);
    else item('ok', s.key, `${p}: present, mode 600`);
  }
  for (const k of ['MAINNET_KEYSTORE_PATH']) {
    const p = get(k);
    if (!p) continue;
    const abs = isAbsolute(p) ? p : resolve(root, p.replace(/^~(?=\/)/, process.env.HOME ?? '~'));
    item(existsSync(abs) ? 'ok' : 'warn', k, existsSync(abs) ? 'file present' : 'file missing');
  }

  lines.push('', 'Public information derived from the secrets:');
  const anvil = ethAddress(get('ANVIL_PRIVATE_KEY'));
  if (anvil.ok) item('ok', 'Anvil test account #0', anvil.value);
  const sep = get('SEPOLIA_PRIVATE_KEY') ? ethAddress(get('SEPOLIA_PRIVATE_KEY')) : null;
  if (sep?.ok) item('ok', 'Sepolia transaction wallet', sep.value);
  const sol = get('SOLANA_PRIVATE_KEY') ? solanaAddress(get('SOLANA_PRIVATE_KEY')) : null;
  if (sol?.ok) item('ok', 'Solana (devnet) wallet', sol.value);
  const ar = get('ARWEAVE_JWK_N') ? arweaveAddress(get('ARWEAVE_JWK_N')) : null;
  if (ar?.ok) item('ok', 'Arweave wallet', ar.value);
  if (!sep?.ok && !sol?.ok && !ar?.ok) lines.push('  (no real-network wallet configured)');

  if (balance) {
    lines.push('', 'Balances (public RPC queries):');
    if (isCI(env)) {
      lines.push('  (skipped in CI)');
    } else {
      if (sep?.ok) {
        try {
          const wei = BigInt(await rpc(get('SEPOLIA_RPC_URL') || PUBLIC_RPC.sepolia, { jsonrpc: '2.0', id: 1, method: 'eth_getBalance', params: [sep.value, 'latest'] }));
          item('ok', 'Sepolia balance', `${formatUnits(wei.toString(), 18)} SepoliaETH`);
        } catch (e) {
          item('warn', 'Sepolia balance', `query failed: ${e.message}`);
        }
      }
      if (sol?.ok) {
        try {
          const r = await rpc(get('SOLANA_RPC_URL') || PUBLIC_RPC.solanaDevnet, { jsonrpc: '2.0', id: 1, method: 'getBalance', params: [sol.value] });
          item('ok', 'Solana devnet balance', `${formatUnits(String(r.value), 9)} SOL`);
        } catch (e) {
          item('warn', 'Solana devnet balance', `query failed: ${e.message}`);
        }
      }
      if (!sep?.ok && !sol?.ok) lines.push('  (no wallet to query)');
    }
  }

  lines.push('', 'Tools (pinned versions):');
  const pins = parseEnv(readFileSync(join(root, 'scripts', 'tool-versions'), 'utf8'), 'scripts/tool-versions');
  const toolchain = readFileSync(join(root, 'rust-toolchain.toml'), 'utf8').match(/channel\s*=\s*"([^"]+)"/)?.[1];
  const checks = [
    ['rustc', ['--version'], toolchain && `rustc ${toolchain}.`],
    ['node', ['--version'], `v${pins.get('NODE_MAJOR')}.`],
    ['anvil', ['--version'], pins.get('FOUNDRY_VERSION')],
    ['forge', ['--version'], pins.get('FOUNDRY_VERSION')],
    ['docker', ['--version'], null],
    ['gitleaks', ['version'], pins.get('GITLEAKS_VERSION')],
    ['actionlint', ['-version'], pins.get('ACTIONLINT_VERSION')],
    ['zizmor', ['--version'], pins.get('ZIZMOR_VERSION')],
    ['cargo-deny', ['--version'], pins.get('CARGO_DENY_VERSION')],
  ];
  for (const [cmd, args, want] of checks) {
    const v = toolVersion(cmd, args, root);
    if (!v) item('warn', cmd, 'not found');
    else if (want && !v.includes(want)) item('warn', cmd, `${v} (pinned: ${want.replace(/\.$/, '')})`);
    else item('ok', cmd, v);
  }

  lines.push('', failures ? `${failures} problem(s) found.` : 'No problems found.');
  out(lines.join('\n'));
  return { failures };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const i = args.indexOf('--root');
  const root = i >= 0 ? resolve(args[i + 1]) : resolve(dirname(fileURLToPath(import.meta.url)), '..');
  run({ root, balance: args.includes('--balance') })
    .then(({ failures }) => process.exit(failures ? 1 : 0))
    .catch((e) => {
      // EnvFileError messages are value-free by construction; anything else gets a generic message.
      console.error(`doctor: ${e instanceof EnvFileError ? e.message : 'unexpected error (details withheld: they could contain a value)'}`);
      process.exit(2);
    });
}
