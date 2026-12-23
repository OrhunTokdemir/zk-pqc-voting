// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The writer's settings: the repository's env layers (scripts/lib/envfile.mjs, the same rules as the Rust
// services), the Arweave network profile and its FIXED endpoints, and the database connection.
//
// Safety rules enforced here:
// - Each profile has a fixed set of URLs. Only the read gateway may be changed (ARWEAVE_GATEWAY_URL), and only
//   to another URL on the same profile's list; anything else is refused. arlocal only talks to loopback.
// - In CI and in the end-to-end layer (.env.ci, .env.e2e) the loader accepts the arlocal profile only.
// - arweave-mainnet (permanent) needs ARWEAVE_MAINNET_MAX_AR > 0, a byte limit inside Turbo's free tier AND the
//   owner typing the profile name on a terminal (main.mjs, scripts/e2e). Only the project owner runs it; AI tools never do (CLAUDE.md §2).
// - Secrets (the Solana key, the database password) are read from the config only when needed, are never
//   printed, and error messages name the key, never the value.

import { readFileSync, statSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { isAbsolute, join } from 'node:path';
import { loadConfig } from '../../../scripts/lib/envfile.mjs';

/** The repository root (services/arweave-writer/src → ../../..). */
export const ROOT = fileURLToPath(new URL('../../../', import.meta.url));

/** Error whose message never carries a configured value. */
export class ConfigError extends Error {
  name = 'ConfigError';
}

/**
 * The network profiles and their endpoints. `upload` receives signed data items, `payment` answers balance
 * questions (Turbo only), `gateways` are the read gateways allowed for GraphQL and downloads (the first is
 * the default).
 */
export const PROFILES = Object.freeze({
  // Local ArLocal (tools/arlocal); the port comes from ARLOCAL_PORT. Bundles are posted as layer-1
  // transactions paid with minted test AR.
  arlocal: { permanent: false, local: true },
  // Turbo's development service: the same API as production, nothing reaches Arweave, data is dropped after
  // about three days. Paid with Solana DEVNET credits; free up to 5 MiB per item, 100 MiB per wallet.
  'turbo-dev': {
    permanent: false,
    local: false,
    upload: 'https://upload.services.ar-io.dev',
    payment: 'https://payment.services.ar-io.dev',
    gateways: ['https://ar-io.dev'],
  },
  // Arweave mainnet through Turbo: permanent and paid. Owner only.
  'arweave-mainnet': {
    permanent: true,
    local: false,
    upload: 'https://upload.ardrive.io',
    payment: 'https://payment.ardrive.io',
    gateways: ['https://arweave.net', 'https://turbo-gateway.com', 'https://ardrive.net'],
  },
});

const PLAIN_IDENTIFIER = /^[a-z0-9_]{1,63}$/;

/** True for a URL whose host is a loopback address (127.0.0.0/8, ::1, localhost). */
export function isLoopback(url) {
  const h = url.hostname.replace(/^\[|\]$/g, '');
  return h === 'localhost' || h === '::1' || /^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(h);
}

/**
 * The endpoints of `profile`, with the read gateway optionally replaced by `gatewayOverride` (empty = the
 * default). Throws for an unknown profile or a gateway the profile does not allow.
 */
export function endpoints(profile, { arlocalPort, gatewayOverride = '' } = {}) {
  const p = PROFILES[profile];
  if (!p) throw new ConfigError('ARWEAVE_PROFILE: unknown profile');
  if (p.local) {
    if (!Number.isInteger(arlocalPort) || arlocalPort < 1 || arlocalPort > 65535) throw new ConfigError('ARLOCAL_PORT: not a port');
    const base = `http://127.0.0.1:${arlocalPort}`;
    let gateway = base;
    if (gatewayOverride) {
      let u;
      try { u = new URL(gatewayOverride); } catch { throw new ConfigError('ARWEAVE_GATEWAY_URL: not a URL'); }
      if (u.protocol !== 'http:' || !isLoopback(u)) throw new ConfigError('ARWEAVE_GATEWAY_URL: arlocal reads from a loopback http:// URL only');
      gateway = u.origin;
    }
    return { profile, upload: base, payment: null, gateway, permanent: false, local: true };
  }
  let gateway = p.gateways[0];
  if (gatewayOverride) {
    const origin = (() => { try { return new URL(gatewayOverride).origin; } catch { return null; } })();
    if (!p.gateways.includes(origin)) throw new ConfigError(`ARWEAVE_GATEWAY_URL: not an allowed gateway for ${profile}`);
    gateway = origin;
  }
  return { profile, upload: p.upload, payment: p.payment, gateway, permanent: p.permanent, local: false };
}

/**
 * Reads a secret file named by config key `key` (a *_FILE path, relative to the repository root): it must be
 * a regular file that group and others cannot access (chmod 600), like crates/config `read_secret_file`.
 * Returns its bytes; errors name the key only.
 */
export function readSecretFile(values, key, root = ROOT) {
  const rel = values.get(key);
  if (!rel) throw new ConfigError(`${key}: not set (run make keys-dev for development keys)`);
  const path = isAbsolute(rel) ? rel : join(root, rel);
  let st;
  try { st = statSync(path); } catch (e) { throw new ConfigError(`${key}: cannot be read (${e.code ?? 'error'})`); }
  if (!st.isFile()) throw new ConfigError(`${key}: not a regular file`);
  if (process.platform !== 'win32' && (st.mode & 0o077) !== 0) throw new ConfigError(`${key}: readable by group or others; run chmod 600 on it`);
  try { return readFileSync(path); } catch (e) { throw new ConfigError(`${key}: cannot be read (${e.code ?? 'error'})`); }
}

/**
 * The writer's configuration. Nothing secret is read here: `secret(key)` and `secretFile(key)` read on
 * demand.
 * @param {{root?:string, env?:NodeJS.ProcessEnv}} [o]
 */
export function writerConfig({ root = ROOT, env = process.env } = {}) {
  let loaded;
  try {
    loaded = loadConfig({ root, env });
  } catch (e) {
    throw new ConfigError(e.message); // envfile messages never carry values
  }
  const { values, source } = loaded;
  const get = (k) => values.get(k) ?? '';
  const port = (k) => {
    const n = Number(get(k));
    if (!Number.isInteger(n) || n < 1 || n > 65535) throw new ConfigError(`${k}: not a port`);
    return n;
  };
  const profile = get('ARWEAVE_PROFILE');
  const ep = endpoints(profile, {
    arlocalPort: profile === 'arlocal' ? port('ARLOCAL_PORT') : undefined,
    gatewayOverride: get('ARWEAVE_GATEWAY_URL'),
  });
  const schema = get('VOTING_DB_SCHEMA') || 'public';
  if (!PLAIN_IDENTIFIER.test(schema)) throw new ConfigError('VOTING_DB_SCHEMA: not a plain identifier (a-z, 0-9, _)');
  const maxAr = Number(get('ARWEAVE_MAINNET_MAX_AR') || '0');
  return {
    source,
    appEnv: get('APP_ENV'),
    profile,
    endpoints: ep,
    mainnetMaxAr: Number.isFinite(maxAr) && maxAr > 0 ? maxAr : 0,
    db: {
      host: '127.0.0.1',
      port: port('POSTGRES_PORT'),
      user: 'voting',
      database: get('VOTING_DB_NAME'),
      schema,
    },
    /** The loopback-only metrics listener; `port` null when ARWEAVE_WRITER_METRICS_PORT is empty (off). */
    metrics: {
      bind: get('METRICS_BIND') || '127.0.0.1',
      port: get('ARWEAVE_WRITER_METRICS_PORT') ? port('ARWEAVE_WRITER_METRICS_PORT') : null,
    },
    /** A secret value from the config (e.g. an RPC URL with an API key); never logged. */
    secret: (k) => values.get(k) ?? '',
    /** The bytes of a secret file (e.g. DEV_SOLANA_SEED_FILE); never logged. */
    secretFile: (k) => readSecretFile(values, k, root),
  };
}
