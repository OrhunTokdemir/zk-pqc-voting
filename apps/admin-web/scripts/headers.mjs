#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Writes `headers.json` into the build: the HTTP headers that `admin-cli panel` sends with every answer
// (apps/admin-cli/src/panel/files.rs refuses a build without it). The Content-Security-Policy allows this
// build's own scripts, the panel's own address, and nothing else: no worker, no wasm, no other service.
//
// Usage: node apps/admin-web/scripts/headers.mjs     (after `next build`; `make admin-web` does both)

import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { strictHeaders } from '../../voter-web/scripts/headers.mjs';

/** The build's folder. */
export const OUT = resolve(import.meta.dirname, '../out');

/** Computes the headers of the build in `out` and stores them next to its files. Returns them. */
export function writeHeaders(out = OUT) {
  const headers = strictHeaders(out);
  writeFileSync(join(out, 'headers.json'), `${JSON.stringify(headers, null, 2)}\n`);
  return headers;
}

if (import.meta.filename === resolve(process.argv[1] ?? '')) writeHeaders();
