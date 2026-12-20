#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Prints `export KEY='value'` lines for the PUBLIC settings the shell scripts need (ports, profiles, database
// names, secret-file PATHS made absolute). Only keys in SHELL_KEYS are ever printed, each value is validated
// against a strict pattern, and secrets themselves are never part of it. Used as:
//   eval "$(node scripts/config-shell.mjs)"

import { dirname, isAbsolute, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { EnvFileError, loadConfig } from './lib/envfile.mjs';

const PORT = /^[0-9]{1,5}$/;
const NAME = /^[a-z_][a-z0-9_]{0,62}$/;
const PROFILE = /^[a-z][a-z0-9-]{0,31}$/;
// Relative paths in the config: a conservative character set. Resolved absolute paths may contain any
// printable character (the repo may live under a directory with spaces); they are single-quoted for the shell.
const PATH = /^[A-Za-z0-9._/-]+$/;
// eslint-disable-next-line no-control-regex -- rejecting control characters is the point
const ABS_PATH = /^\/[^\0-\x1f\x7f]*$/;

const shellQuote = (v) => `'${v.replaceAll("'", "'\\''")}'`;

/** key → validator. *_FILE values are exported as absolute paths. */
export const SHELL_KEYS = {
  APP_ENV: PROFILE,
  ETH_PROFILE: PROFILE,
  ARWEAVE_PROFILE: PROFILE,
  POSTGRES_PORT: PORT,
  ANVIL_PORT: PORT,
  ANVIL_HARDFORK: PROFILE,
  ARLOCAL_PORT: PORT,
  // Service ports: scripts/e2e waits for each listener before the next step.
  VOTING_SERVER_PORT: PORT,
  EDEVLET_MOCK_PORT: PORT,
  EDEVLET_ANON_PORT: PORT,
  RELAY_PORT: PORT,
  OHTTP_GATEWAY_PORT: PORT,
  VOTER_WEB_PORT: PORT,
  VERIFIER_WEB_PORT: PORT,
  ADMIN_API_PORT: PORT,
  POSTGRES_USER: NAME,
  VOTING_DB_NAME: NAME,
  EDEVLET_DB_NAME: NAME,
  POSTGRES_PASSWORD_FILE: PATH,
  VOTING_DB_PASSWORD_FILE: PATH,
  EDEVLET_DB_PASSWORD_FILE: PATH,
  // Prometheus and Grafana (scripts/dev metrics-up).
  PROMETHEUS_PORT: PORT,
  GRAFANA_PORT: PORT,
  METRICS_RETENTION_DAYS: /^[1-9][0-9]{0,3}$/,
  GRAFANA_ADMIN_PASSWORD_FILE: PATH,
};

export function shellExports({ root, env = process.env } = {}) {
  const { values } = loadConfig({ root, env });
  const out = [];
  for (const [key, re] of Object.entries(SHELL_KEYS)) {
    let v = values.get(key) ?? '';
    if (!re.test(v)) throw new EnvFileError(`${key}: invalid value (expected ${re})`);
    if (key.endsWith('_FILE')) {
      if (!isAbsolute(v)) v = resolve(root, v);
      if (!ABS_PATH.test(v)) throw new EnvFileError(`${key}: path contains control characters`);
    }
    out.push(`export ${key}=${shellQuote(v)}`);
  }
  return out.join('\n');
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
  try {
    console.log(shellExports({ root }));
  } catch (e) {
    console.error(`config: ${e instanceof EnvFileError ? e.message : 'unexpected error'}`);
    process.exit(1);
  }
}
