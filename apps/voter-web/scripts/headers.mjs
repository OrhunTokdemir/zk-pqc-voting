#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The HTTP headers the built application must be served with. The strict one is the Content-Security-Policy:
// only our own files run, and the browser connects only to the four services of `voter-config.json`. A script
// that got into the page anyway could not send the secret anywhere else.
//
// Next.js puts its page data into inline scripts; each is allowed by its SHA-256, so the policy is computed
// from the built files. Whoever serves the application sets the same headers on every file (the worker takes
// its policy from its own response).
//
// Usage: node apps/voter-web/scripts/headers.mjs [--out DIR]     prints `Name: value` lines

import { createHash } from 'node:crypto';
import { readdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { parseConfig } from '../src/core/config.mjs';

export const OUT = fileURLToPath(new URL('../out', import.meta.url));

/** The bodies of the inline scripts in `html`, exactly as the browser hashes them. */
export function inlineScripts(html) {
  return [...html.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script>/gi)]
    .filter(([, attributes]) => !/\bsrc\s*=/i.test(attributes))
    .map(([, , body]) => body)
    .filter((body) => body !== '');
}

export function securityHeaders(out = OUT) {
  const pages = readdirSync(out, { recursive: true }).filter((f) => f.endsWith('.html'));
  const hashes = new Set(
    pages.flatMap((f) => inlineScripts(readFileSync(join(out, f), 'utf8')))
      .map((body) => `'sha256-${createHash('sha256').update(body).digest('base64')}'`),
  );
  const config = parseConfig(JSON.parse(readFileSync(join(out, 'voter/voter-config.json'), 'utf8')));
  const policy = {
    'default-src': ["'none'"],
    'script-src': ["'self'", "'wasm-unsafe-eval'", ...[...hashes].sort()],
    'worker-src': ["'self'"],
    'connect-src': ["'self'", ...new Set(Object.values(config.services))],
    'style-src': ["'self'"],
    // `blob:` is what the page made itself: a candidate's picture that matched the signed manifest. No other
    // site's picture can load.
    'img-src': ["'self'", 'blob:'],
    'base-uri': ["'none'"],
    'form-action': ["'none'"],
    'frame-ancestors': ["'none'"],
  };
  return {
    'Content-Security-Policy': Object.entries(policy).map(([k, v]) => `${k} ${v.join(' ')}`).join('; '),
    'Referrer-Policy': 'no-referrer',
    'X-Content-Type-Options': 'nosniff',
    'Cross-Origin-Opener-Policy': 'same-origin',
    'Cross-Origin-Resource-Policy': 'same-origin',
    'Permissions-Policy': 'camera=(), microphone=(), geolocation=(), payment=(), usb=()',
  };
}

if (import.meta.filename === resolve(process.argv[1] ?? '')) {
  const { values } = parseArgs({ options: { out: { type: 'string', default: OUT } } });
  for (const [name, value] of Object.entries(securityHeaders(resolve(values.out)))) console.log(`${name}: ${value}`);
}
