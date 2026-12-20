#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Writes Prometheus's list of targets (file_sd JSON) from the configuration: one target per service whose
// `*_METRICS_PORT` is set. The services listen on METRICS_BIND (a loopback address; anything else is
// refused); Prometheus reaches them there, or, under Docker Desktop, through host.docker.internal, which
// Docker Desktop forwards to this machine's loopback. Used by `scripts/dev metrics-up`:
//   node scripts/metrics-targets.mjs <output file> [host.docker.internal]
// Only public settings are read (ports and the bind address); nothing secret.

import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { EnvFileError, loadConfig } from './lib/envfile.mjs';

/** Process name (the `component` label) → its port key in .env.example. */
export const COMPONENTS = [
  ['edevlet-mock', 'EDEVLET_METRICS_PORT'],
  ['voting-server', 'VOTING_SERVER_METRICS_PORT'],
  ['verifier-worker', 'VERIFIER_WORKER_METRICS_PORT'],
  ['ohttp-gateway', 'OHTTP_GATEWAY_METRICS_PORT'],
  ['relay-mock', 'RELAY_METRICS_PORT'],
  ['aggregator', 'AGGREGATOR_METRICS_PORT'],
  ['arweave-writer', 'ARWEAVE_WRITER_METRICS_PORT'],
  ['admin-api', 'ADMIN_API_METRICS_PORT'],
];

const LOOPBACK = /^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/;

/** The only other host Prometheus may be told to use: Docker Desktop's name for this machine. */
export const DESKTOP_HOST = 'host.docker.internal';

/**
 * The file_sd target groups for the configuration `values` (a Map of settings). `via` is how Prometheus
 * reaches this machine: omitted, it is METRICS_BIND itself; DESKTOP_HOST under Docker Desktop.
 */
export function targets(values, via) {
  const bind = values.get('METRICS_BIND') || '127.0.0.1';
  if (!LOOPBACK.test(bind)) throw new EnvFileError('METRICS_BIND: the metrics listeners are loopback only');
  if (via !== undefined && via !== DESKTOP_HOST && via !== bind) {
    throw new EnvFileError(`metrics host: only ${bind} or ${DESKTOP_HOST}`);
  }
  // Docker Desktop forwards host.docker.internal to 127.0.0.1 only.
  if (via === DESKTOP_HOST && bind !== '127.0.0.1') {
    throw new EnvFileError('METRICS_BIND: Docker Desktop reaches only 127.0.0.1');
  }
  const host = via ?? bind;
  const groups = [];
  for (const [component, key] of COMPONENTS) {
    const port = values.get(key) ?? '';
    if (port === '') continue; // off
    const n = Number(port);
    if (!Number.isInteger(n) || n < 1 || n > 65535) throw new EnvFileError(`${key}: not a port`);
    groups.push({ targets: [`${host}:${n}`], labels: { component } });
  }
  return groups;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
  const out = process.argv[2];
  if (!out) {
    console.error('usage: metrics-targets.mjs <output file>');
    process.exit(2);
  }
  try {
    const { values } = loadConfig({ root });
    mkdirSync(dirname(resolve(out)), { recursive: true });
    writeFileSync(out, `${JSON.stringify(targets(values, process.argv[3]), null, 2)}\n`);
  } catch (e) {
    console.error(`metrics: ${e instanceof EnvFileError ? e.message : 'unexpected error'}`);
    process.exit(1);
  }
}
