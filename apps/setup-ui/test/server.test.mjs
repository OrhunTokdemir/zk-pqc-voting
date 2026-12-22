// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The setup UI's server (task.md Faz 13), on a temporary copy of the repository with keys generated here (none is
// real): it listens on 127.0.0.1 only; the terminal's link works once; another site's request (wrong Host,
// Origin, Sec-Fetch-Site or CSRF token) is refused; no answer ever carries a saved secret; .env stays mode 0600
// with its comments; wallet keys land in 0600 files; a mainnet private key is never taken; errors carry no value.

import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { readFileSync, statSync, writeFileSync } from 'node:fs';
import { request } from 'node:http';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { ed25519 } from '@noble/curves/ed25519.js';
import { base58, base64url } from '@scure/base';
import { ethAddress, solanaAddress } from '../../../scripts/doctor.mjs';
import { assertNoLeak, NO_CI, tempRoot } from '../../../scripts/test/helpers.mjs';
import { createSetupServer, IDLE_MS, LINK_MS } from '../src/server.mjs';

const mode = (p) => (statSync(p).mode & 0o777).toString(8);
const b64u = (n) => base64url.encode(randomBytes(n)).replace(/=+$/, '');

/** Generated secrets, as the person would paste them. */
function fakeSecrets() {
  const seed = randomBytes(32);
  const jwk = { kty: 'RSA', n: b64u(512), e: 'AQAB', d: b64u(512), p: b64u(256), q: b64u(256), dp: b64u(256), dq: b64u(256), qi: b64u(256) };
  return {
    SEPOLIA_PRIVATE_KEY_FILE: `0x${randomBytes(32).toString('hex')}`,
    SOLANA_PRIVATE_KEY_FILE: base58.encode(new Uint8Array([...seed, ...ed25519.getPublicKey(seed)])),
    ARWEAVE_JWK_FILE: JSON.stringify(jwk),
    SEPOLIA_RPC_URL: `https://sepolia.example.invalid/v2/${randomBytes(16).toString('hex')}`,
    SOLANA_RPC_URL: `https://devnet.example.invalid/?api-key=${randomBytes(16).toString('hex')}`,
    MAINNET_RPC_URL: `https://mainnet.example.invalid/v2/${randomBytes(16).toString('hex')}`,
    ETHERSCAN_API_KEY: randomBytes(17).toString('hex').toUpperCase(),
    jwk,
  };
}

/** The secret strings to look for in every answer (the JWK's private parts one by one). */
const without = (o, ...keys) => Object.fromEntries(Object.entries(o).filter(([k]) => !keys.includes(k)));
const leakSet = (s) => ({
  ...without(s, 'jwk', 'ARWEAVE_JWK_FILE'),
  ...Object.fromEntries(['n', 'd', 'p', 'q', 'dp', 'dq', 'qi'].map((f) => [`jwk.${f}`, s.jwk[f]])),
});

/** A fake of the networks the balances come from; records what it was asked. */
function fakeNetwork() {
  const asked = [];
  const fetchImpl = async (url, init = {}) => {
    asked.push({ url: String(url), body: init.body ?? '' });
    const json = (o, status = 200) => new Response(JSON.stringify(o), { status, headers: { 'content-type': 'application/json' } });
    if (String(url).includes('/v1/account/balance/solana')) return json({ winc: '1234500000000' });
    const body = JSON.parse(init.body);
    if (body.method === 'eth_getBalance') return json({ jsonrpc: '2.0', id: 1, result: '0x16345785d8a0000' }); // 0.1 ETH
    if (body.method === 'getBalance') return json({ jsonrpc: '2.0', id: 1, result: { value: 2_500_000_000 } });
    return json({ error: 'unknown' }, 400);
  };
  return { asked, fetchImpl };
}

/** One HTTP request with full control of the headers. Returns {status, headers, text, json}. */
function http(origin, method, path, { headers = {}, body } = {}) {
  const u = new URL(path, origin);
  return new Promise((resolve, reject) => {
    const req = request({ host: u.hostname, port: u.port, method, path: u.pathname + u.search, headers }, (res) => {
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => {
        const text = Buffer.concat(chunks).toString('utf8');
        let json = null;
        try { json = JSON.parse(text); } catch { /* not JSON */ }
        resolve({ status: res.statusCode, headers: res.headers, text, json });
      });
    });
    req.on('error', reject);
    if (body !== undefined) req.write(typeof body === 'string' ? body : JSON.stringify(body));
    req.end();
  });
}

let r, ui, origin, link, net, clock;
const all = []; // every answer of every test, checked for secrets at the end
const secrets = fakeSecrets();

before(async () => {
  r = tempRoot();
  // A .env of the person's own, with comments that must survive.
  writeFileSync(join(r.dir, '.env'), '# my own comment\nETH_PROFILE=anvil\n\n# another comment\nSEPOLIA_BUDGET_ETH=0.05\n', { mode: 0o644 });
  net = fakeNetwork();
  clock = { t: 1_000_000 };
  ui = createSetupServer({ root: r.dir, env: NO_CI, port: 0, fetchImpl: net.fetchImpl, now: () => clock.t });
  ({ origin, link } = await ui.listen());
});
after(async () => {
  await ui?.close();
  r?.cleanup();
});

const host = () => new URL(origin).host;
const token = (l) => /#login=([0-9a-f]{64})$/.exec(l)[1];
/** A same-origin browser request (what the page sends). */
function page(method, path, { cookie, csrf, body, extra = {} } = {}) {
  const headers = { host: host(), 'sec-fetch-site': 'same-origin' };
  if (method === 'POST') Object.assign(headers, { origin, 'content-type': 'application/json' });
  if (cookie) headers.cookie = cookie;
  if (csrf) headers['x-csrf-token'] = csrf;
  Object.assign(headers, extra); // last: a test's own headers win
  return http(origin, method, path, { headers, body }).then((a) => {
    all.push(a.text, JSON.stringify(a.headers));
    return a;
  });
}
let session; // {cookie, csrf}
async function login(l) {
  const a = await page('POST', '/api/login', { body: { token: token(l) } });
  assert.equal(a.status, 200, a.text);
  return { cookie: a.headers['set-cookie'][0].split(';')[0], csrf: a.json.csrf, setCookie: a.headers['set-cookie'][0] };
}

test('listens on 127.0.0.1 only; the link is a fragment; the page has a strict policy', async () => {
  assert.equal(ui.server.address().address, '127.0.0.1');
  assert.match(link, /^http:\/\/127\.0\.0\.1:\d+\/#login=[0-9a-f]{64}$/);
  const a = await page('GET', '/');
  assert.equal(a.status, 200);
  assert.match(a.headers['content-security-policy'], /default-src 'none'; script-src 'self'/);
  assert.equal(a.headers['cache-control'], 'no-store');
  assert.equal(a.headers['x-frame-options'], 'DENY');
  assert.equal((await page('GET', '/../package.json')).status, 404);
  assert.equal((await page('GET', '/server.mjs')).status, 404);
});

test('the link works once; the cookie is HttpOnly, SameSite=Strict, for /api', async () => {
  session = await login(link);
  assert.match(session.setCookie, /HttpOnly/);
  assert.match(session.setCookie, /SameSite=Strict/);
  assert.match(session.setCookie, /Path=\/api/);
  assert.equal((await page('POST', '/api/login', { body: { token: token(link) } })).status, 401, 'used twice');
  assert.equal((await page('GET', '/api/status')).status, 401, 'no cookie');
  assert.equal((await page('GET', '/api/status', { cookie: 'zkv_setup=' + 'a'.repeat(64) })).status, 401, 'wrong cookie');
  // A link that is too old does not work either.
  const old = ui.newLink();
  clock.t += LINK_MS + 1;
  assert.equal((await page('POST', '/api/login', { body: { token: token(old) } })).status, 401);
});

test('another site is refused: wrong Host (DNS rebinding), Origin, Sec-Fetch-Site, missing CSRF token', async () => {
  const body = { values: { SEPOLIA_BUDGET_ETH: '1' } };
  const ok = { cookie: session.cookie, csrf: session.csrf, body };
  assert.equal((await page('POST', '/api/save', { ...ok, extra: { host: `evil.example:${new URL(origin).port}` } })).status, 421);
  assert.equal((await page('POST', '/api/save', { ...ok, extra: { origin: 'http://evil.example' } })).status, 403);
  assert.equal((await page('POST', '/api/save', { ...ok, extra: { 'sec-fetch-site': 'cross-site' } })).status, 403);
  assert.equal((await page('POST', '/api/save', { ...ok, csrf: undefined })).status, 403);
  assert.equal((await page('POST', '/api/save', { ...ok, csrf: 'b'.repeat(64) })).status, 403);
  assert.equal((await page('POST', '/api/save', { ...ok, extra: { 'content-type': 'text/plain' } })).status, 415);
  // Nothing of that reached .env.
  assert.match(readFileSync(join(r.dir, '.env'), 'utf8'), /SEPOLIA_BUDGET_ETH=0\.05/);
});

test('saving: values are checked first, errors carry no value, a mainnet private key is never taken', async () => {
  const s = { cookie: session.cookie, csrf: session.csrf };
  const bad = `0x${randomBytes(31).toString('hex')}zz`;
  let a = await page('POST', '/api/save', { ...s, body: { values: { SEPOLIA_PRIVATE_KEY_FILE: bad, SEPOLIA_BUDGET_ETH: '2' } } });
  assert.equal(a.status, 422);
  assert.ok(!a.text.includes(bad.slice(2, 14)));
  assert.match(readFileSync(join(r.dir, '.env'), 'utf8'), /SEPOLIA_BUDGET_ETH=0\.05/, 'nothing written when one value fails');
  const mainnetKey = `0x${randomBytes(32).toString('hex')}`;
  for (const values of [{ MAINNET_PRIVATE_KEY: mainnetKey }, { MAINNET_KEYSTORE_PATH: mainnetKey }, { ANVIL_PRIVATE_KEY: mainnetKey }]) {
    a = await page('POST', '/api/save', { ...s, body: { values } });
    assert.equal(a.status, 422, JSON.stringify(Object.keys(values)));
    assert.ok(!a.text.includes(mainnetKey.slice(2, 14)));
  }
  a = await page('POST', '/api/save', { ...s, body: { values: { SEPOLIA_BUDGET_ETH: '' } } });
  assert.equal(a.status, 422, 'a required setting cannot be emptied');
  assert.ok(!readFileSync(join(r.dir, '.env'), 'utf8').includes(mainnetKey.slice(2)));
});

test('saved secrets: wallet files 0600, .env 0600 with its comments, status shows only "set" and addresses', async () => {
  const s = { cookie: session.cookie, csrf: session.csrf };
  const values = without(secrets, 'jwk');
  const a = await page('POST', '/api/save', { ...s, body: { values } });
  assert.equal(a.status, 200, a.text);
  const env = readFileSync(join(r.dir, '.env'), 'utf8');
  assert.ok(env.startsWith('# my own comment\nETH_PROFILE=anvil\n\n# another comment\nSEPOLIA_BUDGET_ETH=0.05\n'), 'comments and lines kept');
  assert.match(env, /^SEPOLIA_PRIVATE_KEY_FILE=secrets\/wallets\/sepolia-private-key$/m);
  assert.equal(mode(join(r.dir, '.env')), '600');
  for (const f of ['sepolia-private-key', 'solana-devnet-private-key', 'arweave.jwk.json']) assert.equal(mode(join(r.dir, 'secrets/wallets', f)), '600');
  assert.equal(mode(join(r.dir, 'secrets/wallets')), '700');
  // .env holds no wallet key; the RPC URLs and the Etherscan key are .env lines (only the wallet keys moved out).
  assertNoLeak(env, { sepolia: secrets.SEPOLIA_PRIVATE_KEY_FILE, solana: secrets.SOLANA_PRIVATE_KEY_FILE, d: secrets.jwk.d });

  const st = (await page('GET', '/api/status', s)).json;
  const field = (k) => st.groups.flatMap((g) => g.fields).find((f) => f.key === k);
  assert.equal(field('SEPOLIA_PRIVATE_KEY_FILE').address, ethAddress(secrets.SEPOLIA_PRIVATE_KEY_FILE).value);
  assert.equal(field('SOLANA_PRIVATE_KEY_FILE').address, solanaAddress(secrets.SOLANA_PRIVATE_KEY_FILE).value);
  assert.ok(field('ARWEAVE_JWK_FILE').address);
  assert.deepEqual(Object.keys(field('SEPOLIA_RPC_URL')).sort(), ['def', 'key', 'set']);
  assert.equal(field('SEPOLIA_BUDGET_ETH').value, '0.05'); // public settings are shown
});

test('a set wallet is replaced only when confirmed; the old file is replaced whole', async () => {
  const s = { cookie: session.cookie, csrf: session.csrf };
  const next = `0x${randomBytes(32).toString('hex')}`;
  let a = await page('POST', '/api/save', { ...s, body: { values: { SEPOLIA_PRIVATE_KEY_FILE: next } } });
  assert.equal(a.status, 409);
  a = await page('POST', '/api/save', { ...s, body: { values: { SEPOLIA_PRIVATE_KEY_FILE: next }, replace: ['SEPOLIA_PRIVATE_KEY_FILE'] } });
  assert.equal(a.status, 200);
  const st = (await page('GET', '/api/status', s)).json;
  assert.equal(st.groups[0].fields[0].address, ethAddress(next).value);
  assert.equal(mode(join(r.dir, 'secrets/wallets/sepolia-private-key')), '600');
  secrets.next = next;
});

test('a key without 0x is stored with it; a recovery phrase is refused by name and written nowhere', async () => {
  const s = { cookie: session.cookie, csrf: session.csrf };
  const bare = randomBytes(32).toString('hex');
  let a = await page('POST', '/api/save', { ...s, body: { values: { SEPOLIA_PRIVATE_KEY_FILE: bare }, replace: ['SEPOLIA_PRIVATE_KEY_FILE'] } });
  assert.equal(a.status, 200, a.text);
  // The path in .env is the same as before, the wallet is not: the answer says so.
  assert.deepEqual(a.json.changed, ['SEPOLIA_PRIVATE_KEY_FILE']);
  const file = join(r.dir, 'secrets/wallets/sepolia-private-key');
  assert.equal(readFileSync(file, 'utf8'), `0x${bare}\n`);
  const phrase = Array.from({ length: 12 }, (_, i) => `plumword${i % 5 ? 'a' : 'b'}`).join(' ');
  for (const key of ['SEPOLIA_PRIVATE_KEY_FILE', 'SOLANA_PRIVATE_KEY_FILE']) {
    a = await page('POST', '/api/save', { ...s, body: { values: { [key]: phrase }, replace: [key] } });
    assert.equal(a.status, 422);
    assert.deepEqual(a.json.problems.map((p) => [p.key, p.code]), [[key, 'phrase']]);
    assert.ok(!a.text.includes('plumword'));
  }
  assert.equal(readFileSync(file, 'utf8'), `0x${bare}\n`, 'the saved key is untouched');
  assert.ok(!readFileSync(join(r.dir, '.env'), 'utf8').includes('plumword'));
  secrets.next = bare;
});

test('the network choice sets its four lines and nothing else; mainnet is not a choice', async () => {
  const s = { cookie: session.cookie, csrf: session.csrf };
  const env = () => readFileSync(join(r.dir, '.env'), 'utf8');
  assert.equal((await page('GET', '/api/status', s)).json.networks, 'local');
  let a = await page('POST', '/api/networks', { ...s, body: { networks: 'test' } });
  assert.equal(a.status, 200, a.text);
  assert.deepEqual(a.json.changed.sort(), ['ARWEAVE_PROFILE', 'EDEVLET_DB_SCHEMA', 'ETH_PROFILE', 'VOTING_DB_SCHEMA']);
  assert.equal(a.json.status.networks, 'test');
  for (const line of ['ETH_PROFILE=sepolia', 'ARWEAVE_PROFILE=turbo-dev', 'VOTING_DB_SCHEMA=sepolia', 'EDEVLET_DB_SCHEMA=sepolia']) {
    assert.match(env(), new RegExp(`^${line}$`, 'm'));
  }
  const kept = env();
  for (const networks of ['mainnet', 'custom', 'toString', '', null, { ETH_PROFILE: 'mainnet' }]) {
    assert.equal((await page('POST', '/api/networks', { ...s, body: { networks } })).status, 400, JSON.stringify(networks));
  }
  assert.equal((await page('POST', '/api/networks', { ...s, csrf: undefined, body: { networks: 'local' } })).status, 403);
  assert.equal(env(), kept, 'a refused request writes nothing');
  a = await page('POST', '/api/networks', { ...s, body: { networks: 'local' } });
  assert.equal(a.json.status.networks, 'local');
  assert.match(env(), /^ETH_PROFILE=anvil$/m);
});

test('balances: public addresses only go out; the RPC URL is used but never answered', async () => {
  const s = { cookie: session.cookie, csrf: session.csrf };
  const a = await page('GET', '/api/balances', s);
  assert.equal(a.json.sepolia.eth, '0.1');
  assert.equal(a.json.solana.sol, '2.5');
  assert.equal(a.json.solana.turboWinc, '1234500000000');
  assert.ok(net.asked.some((q) => q.url === secrets.SEPOLIA_RPC_URL), 'the configured RPC is used');
  // What left this computer: addresses, never a key.
  assertNoLeak(JSON.stringify(net.asked.map((q) => q.body)), { sepolia: secrets.next, solana: secrets.SOLANA_PRIVATE_KEY_FILE, d: secrets.jwk.d });
});

test('development keys: the group button makes only the missing ones, never replaces', async () => {
  const s = { cookie: session.cookie, csrf: session.csrf };
  let a = await page('POST', '/api/generate', { ...s, body: { group: 'ohttp' } });
  assert.equal(a.status, 200, a.text);
  assert.deepEqual(a.json.results, [{ key: 'OHTTP_GATEWAY_KEY_FILE', status: 'created' }]);
  const path = join(r.dir, 'secrets/dev/ohttp-gateway.key');
  const before = readFileSync(path);
  assert.equal(mode(path), '600');
  a = await page('POST', '/api/generate', { ...s, body: { group: 'ohttp' } });
  assert.deepEqual(a.json.results, [{ key: 'OHTTP_GATEWAY_KEY_FILE', status: 'kept' }]);
  assert.ok(readFileSync(path).equals(before));
  assert.equal((await page('POST', '/api/generate', { ...s, body: { group: 'ethereum' } })).status, 400);
  all.push(before.toString('hex'));
});

test('no answer of any test carried a saved secret', () => {
  const ohttp = all.pop();
  assertNoLeak(all.join('\n'), { ...leakSet(secrets), next: secrets.next });
  assert.ok(!all.join('\n').includes(ohttp));
});

test('an idle session ends; Close stops the server', async () => {
  clock.t += IDLE_MS + 1;
  assert.equal((await page('GET', '/api/status', { cookie: session.cookie })).status, 401);
  const fresh = await login(ui.newLink());
  const closed = new Promise((resolve) => ui.server.once('close', resolve));
  const a = await page('POST', '/api/quit', { cookie: fresh.cookie, csrf: fresh.csrf, body: {} });
  assert.equal(a.status, 200);
  await closed;
  assert.equal(ui.server.listening, false);
});
