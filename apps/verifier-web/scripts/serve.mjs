#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Serves the built page on this machine with the headers of headers.mjs, for development, the mock elections
// and the browser tests. It writes no log: a server in front of voters must not either. A voter's link
// (`/verify#…`) reaches it as `/verify` only; the browser keeps the rest.
//
// Usage: node apps/verifier-web/scripts/serve.mjs [--port 3002] [--out DIR]     (127.0.0.1 only)

import { once } from 'node:events';
import { readdirSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join, resolve, sep } from 'node:path';
import { parseArgs } from 'node:util';
import { OUT, securityHeaders } from './headers.mjs';

const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json',
  '.wasm': 'application/wasm',
  '.svg': 'image/svg+xml',
  '.txt': 'text/plain; charset=utf-8',
};

/** Starts the server; port 0 takes a free one. Returns `{ origin, close }`. */
export async function serve({ out = OUT, port = 0 } = {}) {
  const headers = securityHeaders(out);
  // Read once: a request can only name a file that was here at the start, never a path of its own.
  const files = new Map(
    readdirSync(out, { recursive: true, withFileTypes: true })
      .filter((f) => f.isFile())
      .map((f) => join(f.parentPath, f.name))
      .map((f) => [f.slice(resolve(out).length).split(sep).join('/'), readFileSync(f)]),
  );
  const server = createServer((request, response) => {
    if (request.method !== 'GET' && request.method !== 'HEAD') {
      response.writeHead(405, headers).end();
      return;
    }
    const asked = new URL(request.url, 'http://localhost').pathname;
    // `/` is index.html; a page such as `/verify` is verify.html.
    const path = [asked === '/' ? '/index.html' : asked, `${asked}.html`].find((p) => files.has(p));
    const name = path ?? '/404.html';
    response.writeHead(path ? 200 : 404, {
      ...headers,
      'Content-Type': TYPES[extname(name)] ?? 'application/octet-stream',
      'Cache-Control': 'no-cache',
    });
    response.end(request.method === 'HEAD' ? undefined : files.get(name));
  });
  server.listen(port, '127.0.0.1');
  await once(server, 'listening');
  return {
    origin: `http://127.0.0.1:${server.address().port}`,
    close() {
      server.closeAllConnections();
      server.close();
    },
  };
}

if (import.meta.filename === resolve(process.argv[1] ?? '')) {
  const { values } = parseArgs({ options: { port: { type: 'string', default: '3002' }, out: { type: 'string', default: OUT } } });
  const { origin } = await serve({ out: resolve(values.out), port: Number(values.port) });
  console.log(`verifier: ${origin}`);
}
