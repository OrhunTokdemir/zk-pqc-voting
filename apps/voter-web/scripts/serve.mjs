#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Serves the built application on this machine with the headers of headers.mjs, for development and the
// browser tests. It writes no log: a static file server in front of real voters must not either.
//
// Usage: node apps/voter-web/scripts/serve.mjs [--port 3000] [--out DIR] [--fresh]     (127.0.0.1 only)
//
// `--fresh` is for mock elections (scripts/demo), where every run has new services: the first visit of `/new`
// deletes what the browser kept of an earlier run's voter. Later visits only lead to the application, so
// that they do not delete the voter of this run.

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

const ENTRY = '<!doctype html><meta charset="utf-8"><meta http-equiv="refresh" content="0;url=/"><title>…</title>';

/** Starts the server; port 0 takes a free one. Returns `{ origin, close }`. */
export async function serve({ out = OUT, port = 0, fresh = false } = {}) {
  let forget = fresh;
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
    if (fresh && asked === '/new' && request.method === 'GET') {
      const clear = forget ? { 'Clear-Site-Data': '"storage"' } : {};
      forget = false;
      response.writeHead(200, { ...headers, ...clear, 'Content-Type': TYPES['.html'], 'Cache-Control': 'no-store' }).end(ENTRY);
      return;
    }
    const path = asked === '/' ? '/index.html' : asked;
    const found = files.has(path);
    const name = found ? path : '/404.html';
    response.writeHead(found ? 200 : 404, {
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
  const { values } = parseArgs({ options: { port: { type: 'string', default: '3000' }, out: { type: 'string', default: OUT }, fresh: { type: 'boolean', default: false } } });
  const { origin } = await serve({ out: resolve(values.out), port: Number(values.port), fresh: values.fresh });
  console.log(`voter application: ${origin}`);
}
