// SPDX-License-Identifier: MIT OR Apache-2.0
//
// What the browser tests and measurements run against: the static files on a loopback port, and the test
// services (apps/devtool/examples/voter_fixture.rs) as a child process.

import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { extname, join, normalize, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { buildCore } from '../scripts/build-core.mjs';
import { OUT } from '../scripts/headers.mjs';
import { serve } from '../scripts/serve.mjs';

export const ROOT = resolve(fileURLToPath(new URL('../../..', import.meta.url)));

const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.mjs': 'text/javascript',
  '.js': 'text/javascript',
  '.json': 'application/json',
  '.wasm': 'application/wasm',
};

/** Serves `mounts` ({ '/voter/': dir, '/': file }) on a free loopback port. */
export async function serveFiles(mounts) {
  const server = createServer((request, response) => {
    const path = normalize(new URL(request.url, 'http://localhost').pathname);
    const prefix = Object.keys(mounts)
      .filter((m) => (m.endsWith('/') && m !== '/' ? path.startsWith(m) : path === m))
      .sort((a, b) => b.length - a.length)[0];
    const file = prefix && (prefix === '/' ? mounts[prefix] : join(mounts[prefix], path.slice(prefix.length)));
    if (!file || !existsSync(file)) {
      response.writeHead(404).end();
      return;
    }
    response.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream' });
    response.end(readFileSync(file));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  return {
    origin: `http://127.0.0.1:${server.address().port}`,
    close: () => {
      server.closeAllConnections();
      server.close();
    },
  };
}

/**
 * Starts the test services, whose election is of proof profile `profile` (`babybear4` or `babybear8`;
 * docs/proof-profiles.md). They end when this process does, or with `close()`.
 */
export async function startServices({ profile = 'babybear4', binary = join(ROOT, 'target/debug/examples/voter_fixture') } = {}) {
  if (!existsSync(binary)) {
    throw new Error(`${binary} is missing: cargo build -p zk-pqc-voting-devtool --example voter_fixture`);
  }
  const child = spawn(binary, ['--profile', profile], { stdio: ['pipe', 'pipe', 'inherit'] });
  const [line] = await once(createInterface({ input: child.stdout }), 'line');
  const info = JSON.parse(line);
  const { control, ...services } = info.services;
  const ask = async (method, path, body) => {
    const response = await fetch(`${control}${path}`, { method, body: body && JSON.stringify(body) });
    if (response.status !== 200) throw new Error(`test services refused ${path} ${JSON.stringify(body)}`);
    return response.json();
  };
  return {
    ...info,
    services,
    reset: () => ask('POST', '/reset'),
    set: (change) => ask('POST', '/set', change),
    seen: () => ask('GET', '/seen'),
    /** The size of every request the relay forwarded, in OHTTP buckets. */
    buckets: () => ask('GET', '/buckets'),
    close: () => child.stdin.end(),
  };
}

/**
 * Serves the built application (`next build`) with other settings than it was built with: a copy of its
 * files whose `voter/` folder has `config`. The headers follow the settings, as in a real installation.
 */
export async function serveApp(config) {
  if (!existsSync(join(OUT, 'index.html'))) throw new Error(`${OUT} is missing: make voter-web`);
  const folder = mkdtempSync(join(tmpdir(), 'zkv-app-'));
  cpSync(OUT, folder, { recursive: true });
  buildCore({ config, out: join(folder, 'voter') });
  const site = await serve({ out: folder });
  return {
    origin: site.origin,
    close() {
      site.close();
      rmSync(folder, { recursive: true, force: true });
    },
  };
}
