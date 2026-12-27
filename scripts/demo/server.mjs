#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// `make demo`: one page on this computer that runs mock elections (made-up voters, development keys, local
// chains, or the live test networks when the person chooses them) and opens the panel, the voter application and the
// verifier page of the running one.
//
// Usage: node scripts/demo/server.mjs [--port 3004] [--no-open]     (127.0.0.1 only)
//
// The page can start and stop programs, so only the page itself may ask: the `Host` must be this address
// (a name pointed at 127.0.0.1 is refused), changes need this `Origin`, and links need a click on the page. The same
// holds for the wallets' balances, which open .env, and for the answers that let a run spend test money.

import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { readdirSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { walletsOf } from './networks.mjs';
import { Demo } from './run.mjs';

const ROOT = resolve(import.meta.dirname, '../..');
const PAGE = join(import.meta.dirname, 'page');
const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.mjs': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8' };
const HEADERS = {
  'Content-Security-Policy': "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
  'Referrer-Policy': 'no-referrer',
  'X-Content-Type-Options': 'nosniff',
  'Cross-Origin-Opener-Policy': 'same-origin',
  'Cache-Control': 'no-store',
};
const MAX_BODY = 1_000;
/** What only the page itself may ask for, with a POST. */
const CHANGES = ['/start', '/stop', '/answer', '/wallets'];

/** The request's JSON body, at most [`MAX_BODY`] bytes. */
async function body(request) {
  let text = '';
  for await (const part of request) {
    text += part;
    if (text.length > MAX_BODY) throw new Error('body');
  }
  return JSON.parse(text);
}

/** Starts the page for `demo`; port 0 takes a free one. `wallets` (a choice of networks → balances) is for the tests. */
export async function serve({ demo, port = 0, wallets = (choice) => walletsOf(ROOT, choice) }) {
  const files = new Map(readdirSync(PAGE).map((name) => [`/${name}`, readFileSync(join(PAGE, name))]));
  files.set('/', files.get('/index.html'));
  let origin;
  const server = createServer(async (request, response) => {
    const { method, headers } = request;
    const send = (status, value) => response.writeHead(status, { ...HEADERS, 'Content-Type': 'application/json' }).end(JSON.stringify(value));
    try {
      if (`http://${headers.host}` !== origin) return send(403, { error: 'host' });
      const path = request.url;
      if (method === 'GET' && files.has(path)) {
        return response.writeHead(200, { ...HEADERS, 'Content-Type': TYPES[extname(path)] ?? TYPES['.html'] }).end(files.get(path));
      }
      if (method === 'GET' && path === '/state') return send(200, await demo.view());
      if (method === 'GET' && path.startsWith('/open/')) {
        if (headers['sec-fetch-site'] !== 'same-origin') return send(403, { error: 'site' });
        const to = path === '/open/admin' ? await demo.link() : demo.busy ? await door(path) : null;
        return to ? response.writeHead(302, { ...HEADERS, Location: to }).end() : send(404, { error: 'not_running' });
      }
      if (method === 'POST' && CHANGES.includes(path)) {
        if (headers.origin !== origin || headers['content-type'] !== 'application/json') return send(403, { error: 'origin' });
        const asked = await body(request);
        if (path === '/wallets') return send(200, await wallets(asked));
        if (path === '/start') demo.begin(asked);
        else if (path === '/answer') demo.answer(asked);
        else await demo.stop();
        return send(200, await demo.view());
      }
      return send(404, { error: 'not_found' });
    } catch (e) {
      return send(400, { error: e instanceof SyntaxError ? 'body' : e.message });
    }
  });
  /** Where the voter's and the verifier's buttons lead; the verifier opens on the announced result. */
  async function door(path) {
    if (path === '/open/voter') return `${demo.at.voter}/new`;
    if (path !== '/open/verifier') return null;
    const id = await demo.finished();
    return id ? `${demo.at.verifier}/verify#e=${encodeURIComponent(id)}` : `${demo.at.verifier}/`;
  }
  server.listen(port, '127.0.0.1');
  await once(server, 'listening');
  origin = `http://127.0.0.1:${server.address().port}`;
  return {
    origin,
    close() {
      server.closeAllConnections();
      server.close();
    },
  };
}

/** Opens `url` in the person's browser, if this computer has a command for it. The address is no secret. */
function show(url) {
  const command = process.platform === 'darwin' ? 'open' : 'xdg-open';
  spawn(command, [url], { stdio: 'ignore', detached: true }).on('error', () => {}).unref();
}

if (import.meta.filename === resolve(process.argv[1] ?? '')) {
  // 3002 is the verifier page's (VERIFIER_WEB_PORT).
  const { values } = parseArgs({ options: { port: { type: 'string', default: '3004' }, 'no-open': { type: 'boolean', default: false } } });
  const demo = new Demo({ root: ROOT });
  const page = await serve({ demo, port: Number(values.port) }).catch((e) => {
    console.error(e.code === 'EADDRINUSE' ? `demo: port ${values.port} is in use; is the demo running already?` : `demo: ${e.message}`);
    process.exit(1);
  });
  console.log(`\nSahte oylama / mock election: ${page.origin}\nCtrl-C: her şeyi kapatır / stops everything\n`);
  if (!values['no-open']) show(page.origin);
  let leaving = false;
  for (const signal of ['SIGINT', 'SIGTERM']) {
    process.on(signal, async () => {
      if (leaving) return;
      leaving = true;
      console.log('\ndemo: kapatılıyor / stopping');
      await demo.stop();
      page.close();
      process.exit(0);
    });
  }
}
