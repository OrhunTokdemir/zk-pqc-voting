// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The setup UI's local web server (task.md Faz 13; docs/decisions.md "Faz 13").
//
// Who can reach it and how (the same pattern as `admin-cli panel`, apps/admin-cli/src/panel/mod.rs):
// - **This computer only.** It listens on 127.0.0.1; there is no setting for another address.
// - **A one-use link.** At start the terminal gets `http://127.0.0.1:<port>/#login=<token>` (like Jupyter). The
//   token is in the fragment, so the browser never sends it in a URL (no history of it in requests, no
//   Referer); the page posts it once to /api/login. Only its SHA-256 is kept; it works once and for LINK_MS.
// - **A session cookie** `zkv_setup`: HttpOnly, SameSite=Strict, Path=/api; it ends after IDLE_MS unused.
// - **Other web pages are refused:** every request must name this server in `Host` (a name pointed at
//   127.0.0.1, "DNS rebinding", is refused); a browser's `Sec-Fetch-Site` must be same-origin; every POST needs
//   this server's `Origin`, a JSON body and the session's CSRF token in `X-CSRF-Token`.
// - **No secret ever leaves:** answers carry statuses, public addresses and balances (state.mjs); request
//   bodies are never logged (nothing is logged at all); error answers carry codes and value-free reasons.
// - Every answer: `Cache-Control: no-store`, a strict Content-Security-Policy, no framing, no referrer.

import { createHash, randomBytes, timingSafeEqual } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { fileURLToPath } from 'node:url';
import { balances } from './balances.mjs';
import { addresses, generate, migrateWallets, save, saveNetworks, SetupError, status } from './state.mjs';

/** How long the terminal's link works. */
export const LINK_MS = 5 * 60_000;
/** A session ends after this long without a request. */
export const IDLE_MS = 30 * 60_000;
/** Largest request body (an Arweave JWK is ~3.3 kB). */
const BODY_LIMIT = 64 * 1024;
const COOKIE = 'zkv_setup';

const PUBLIC = fileURLToPath(new URL('../public/', import.meta.url));
/** The page's files: a fixed list, nothing else is served. */
const FILES = {
  '/': ['index.html', 'text/html; charset=utf-8'],
  '/app.js': ['app.js', 'text/javascript; charset=utf-8'],
  '/key-check.js': ['key-check.js', 'text/javascript; charset=utf-8'],
  '/theme.js': ['theme.js', 'text/javascript; charset=utf-8'],
  '/messages.js': ['messages.js', 'text/javascript; charset=utf-8'],
  '/app.css': ['app.css', 'text/css; charset=utf-8'],
};

const SECURITY_HEADERS = {
  'Cache-Control': 'no-store',
  'Content-Security-Policy':
    "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; form-action 'none'; frame-ancestors 'none'; base-uri 'none'",
  'X-Content-Type-Options': 'nosniff',
  'X-Frame-Options': 'DENY',
  'Referrer-Policy': 'no-referrer',
  'Cross-Origin-Opener-Policy': 'same-origin',
  'Cross-Origin-Resource-Policy': 'same-origin',
};

const sha256 = (s) => createHash('sha256').update(s).digest();
const sameDigest = (a, b) => a.length === b.length && timingSafeEqual(a, b);

/** Reads the cookie `name` from a Cookie header, or null. */
function cookie(header, name) {
  for (const part of (header ?? '').split(';')) {
    const [k, ...v] = part.trim().split('=');
    if (k === name) return v.join('=');
  }
  return null;
}

/**
 * Creates the server. `root`: the repository whose .env is written; `port` 0 picks a free one (tests).
 * `fetchImpl` answers the balance questions (tests give a fake); `now` is the clock.
 */
export function createSetupServer({ root, env = process.env, port = 0, fetchImpl = fetch, now = Date.now } = {}) {
  let link = null; // {digest, until}
  let session = null; // {digest, csrf, usedAt}
  let origin = null; // set once listening
  const hosts = new Set();

  function send(res, code, body, type = 'application/json; charset=utf-8', extra = {}) {
    const data = typeof body === 'string' || Buffer.isBuffer(body) ? body : JSON.stringify(body);
    res.writeHead(code, { ...SECURITY_HEADERS, 'Content-Type': type, ...extra });
    res.end(data);
  }
  const fail = (res, code, error, problems) => send(res, code, problems ? { error, problems } : { error });

  function newLink() {
    const token = randomBytes(32).toString('hex');
    link = { digest: sha256(token), until: now() + LINK_MS };
    return `${origin}/#login=${token}`;
  }

  /** The session of this request, or null. Refreshes the idle time. */
  function sessionOf(req) {
    const c = cookie(req.headers.cookie, COOKIE);
    if (!c || !session || !/^[0-9a-f]{64}$/.test(c)) return null;
    if (!sameDigest(sha256(c), session.digest)) return null;
    if (now() - session.usedAt > IDLE_MS) {
      session = null;
      return null;
    }
    session.usedAt = now();
    return session;
  }

  function readBody(req) {
    return new Promise((resolve, reject) => {
      const chunks = [];
      let size = 0;
      req.on('data', (c) => {
        size += c.length;
        if (size > BODY_LIMIT) {
          reject(new SetupError('too_large'));
          req.destroy();
        } else chunks.push(c);
      });
      req.on('end', () => {
        const buf = Buffer.concat(chunks);
        try {
          resolve(JSON.parse(buf.toString('utf8')));
        } catch {
          reject(new SetupError('bad_request'));
        } finally {
          buf.fill(0);
          for (const c of chunks) c.fill(0);
        }
      });
      req.on('error', () => reject(new SetupError('bad_request')));
    });
  }

  async function api(req, res, path) {
    const post = req.method === 'POST';
    if (post) {
      // Another site's page cannot send this server's Origin.
      if (req.headers.origin !== origin && req.headers.origin !== origin.replace('127.0.0.1', 'localhost')) return fail(res, 403, 'origin');
      if (!(req.headers['content-type'] ?? '').startsWith('application/json')) return fail(res, 415, 'content_type');
    } else if (req.method !== 'GET') {
      return fail(res, 405, 'method');
    }

    if (path === '/api/login') {
      if (!post) return fail(res, 405, 'method');
      const body = await readBody(req);
      const token = typeof body?.token === 'string' ? body.token : '';
      const valid = link && now() <= link.until && /^[0-9a-f]{64}$/.test(token) && sameDigest(sha256(token), link.digest);
      if (!valid) return fail(res, 401, 'link');
      link = null; // used once
      const c = randomBytes(32).toString('hex');
      session = { digest: sha256(c), csrf: randomBytes(32).toString('hex'), usedAt: now() };
      return send(res, 200, { csrf: session.csrf }, undefined, {
        'Set-Cookie': `${COOKIE}=${c}; Path=/api; HttpOnly; SameSite=Strict`,
      });
    }

    const s = sessionOf(req);
    if (!s) return fail(res, 401, 'session');
    if (post) {
      const t = req.headers['x-csrf-token'];
      if (typeof t !== 'string' || !sameDigest(Buffer.from(t), Buffer.from(s.csrf))) return fail(res, 403, 'csrf');
    }

    if (!post && path === '/api/session') return send(res, 200, { csrf: s.csrf });
    if (!post && path === '/api/status') return send(res, 200, status(root, env));
    if (!post && path === '/api/balances') {
      const { out, values } = addresses(root, env);
      return send(res, 200, await balances(out, values, { env, fetchImpl }));
    }
    if (post && path === '/api/save') {
      const body = await readBody(req);
      const replace = Array.isArray(body?.replace) ? body.replace.filter((k) => typeof k === 'string') : [];
      const r = save(root, env, body?.values, replace);
      return send(res, 200, { changed: r.changed, status: status(root, env) });
    }
    if (post && path === '/api/networks') {
      const body = await readBody(req);
      const r = saveNetworks(root, env, body?.networks);
      return send(res, 200, { changed: r.changed, status: status(root, env) });
    }
    if (post && path === '/api/generate') {
      const body = await readBody(req);
      const results = await generate(root, env, body?.group);
      return send(res, 200, { results, status: status(root, env) });
    }
    if (post && path === '/api/migrate') {
      await readBody(req);
      const r = await migrateWallets(root, env);
      return send(res, 200, { ...r, status: status(root, env) });
    }
    if (post && path === '/api/quit') {
      await readBody(req);
      session = null;
      // Once the answer is out, stop listening and drop the browser's kept-alive connections.
      res.on('finish', () => {
        server.close();
        server.closeAllConnections();
      });
      send(res, 200, { closed: true });
      return undefined;
    }
    return fail(res, 404, 'not_found');
  }

  async function handle(req, res) {
    // DNS rebinding: a request must name this server itself.
    if (!hosts.has(req.headers.host ?? '')) return fail(res, 421, 'host');
    // A browser tells where a request comes from; only this server's own pages (or a typed address) may ask.
    const site = req.headers['sec-fetch-site'];
    const url = new URL(req.url, origin);
    const isApi = url.pathname.startsWith('/api/');
    if (site && !(site === 'same-origin' || (!isApi && site === 'none'))) return fail(res, 403, 'site');
    if (url.search && !isApi) return fail(res, 400, 'query');
    try {
      if (isApi) return await api(req, res, url.pathname);
      const f = FILES[url.pathname];
      if (!f || req.method !== 'GET') return fail(res, 404, 'not_found');
      return send(res, 200, readFileSync(`${PUBLIC}${f[0]}`), f[1]);
    } catch (e) {
      if (res.headersSent) return undefined;
      if (e instanceof SetupError) {
        const code = { too_large: 413, bad_request: 400, invalid: 422, confirm: 409 }[e.code] ?? 400;
        return fail(res, code, e.code, e.problems.length ? e.problems : undefined);
      }
      // Library errors are not passed on: their text could hold a value. Only value-free kinds are named.
      const known = ['EnvFileError', 'WalletError'].includes(e?.name);
      return fail(res, 500, known ? 'refused' : 'internal', known ? [{ key: 'file', reason: e.message }] : undefined);
    }
  }

  const server = createServer((req, res) => {
    handle(req, res).catch(() => {
      if (!res.headersSent) fail(res, 500, 'internal');
    });
  });

  return {
    server,
    /** Starts listening on 127.0.0.1; returns the origin and the first one-use link. */
    listen() {
      return new Promise((resolve, reject) => {
        server.once('error', reject);
        server.listen(port, '127.0.0.1', () => {
          const p = server.address().port;
          origin = `http://127.0.0.1:${p}`;
          hosts.add(`127.0.0.1:${p}`).add(`localhost:${p}`);
          resolve({ origin, link: newLink() });
        });
      });
    },
    /** A fresh one-use link (the previous one stops working). */
    newLink,
    close: () => new Promise((resolve) => {
      server.close(() => resolve());
      server.closeAllConnections();
    }),
  };
}
