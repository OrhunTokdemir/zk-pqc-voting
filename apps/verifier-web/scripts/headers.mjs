#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The HTTP headers the built page must be served with. The Content-Security-Policy is the voter
// application's (apps/voter-web/scripts/headers.mjs) with this page's own sources: its worker and wasm, and
// the Arweave gateway and the Ethereum node of `verifier-config.json`. A script that got into the page anyway
// could not send a voter's N_e or receipt to any other address.
//
// Usage: node apps/verifier-web/scripts/headers.mjs [--out DIR]     prints `Name: value` lines

import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { strictHeaders } from '../../voter-web/scripts/headers.mjs';
import { allowedOrigins, parseConfig } from '../src/core/config.mjs';

export const OUT = fileURLToPath(new URL('../out', import.meta.url));

/** The page's headers: its worker, its wasm, and the two public sources of its settings. */
export function securityHeaders(out = OUT) {
  const config = parseConfig(JSON.parse(readFileSync(join(out, 'verifier/verifier-config.json'), 'utf8')));
  return strictHeaders(out, {
    script: ["'wasm-unsafe-eval'"],
    worker: ["'self'"],
    connect: allowedOrigins(config),
  });
}

if (import.meta.filename === resolve(process.argv[1] ?? '')) {
  const { values } = parseArgs({ options: { out: { type: 'string', default: OUT } } });
  for (const [name, value] of Object.entries(securityHeaders(resolve(values.out)))) console.log(`${name}: ${value}`);
}
