// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The Turbo transport against a FAKE Turbo service on loopback (offline; no real network, no credits): the
// SDK's signed-item upload reaches the endpoint we expect, the receipt id must be the item's own id, a
// charge is reported, an id Turbo already has is not sent again, and retries cover passing failures only.

import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { randomBytes } from 'node:crypto';
import { test } from 'node:test';
import { DataItem } from '@dha-team/arbundles';
import { signItem } from '../src/items.mjs';
import { classifyError, retry } from '../src/retry.mjs';
import { publisherFromSeed } from '../src/signer.mjs';
import { turboTransport } from '../src/transport.mjs';

/** A minimal Turbo: POST /v1/tx/solana, GET /tx/:id/status, GET /v1/account/balance/solana, GET /:id. */
async function fakeTurbo({ charge = '0', lieAboutId = false, failFirst = 0 } = {}) {
  const store = new Map();
  const calls = [];
  let failures = failFirst;
  const server = createServer(async (req, res) => {
    const body = [];
    for await (const c of req) body.push(c);
    const raw = Buffer.concat(body);
    calls.push(`${req.method} ${req.url.split('?')[0]}`);
    const json = (status, v) => {
      res.writeHead(status, { 'content-type': 'application/json' });
      res.end(JSON.stringify(v));
    };
    if (req.method === 'POST' && req.url === '/v1/tx/solana') {
      if (failures > 0) {
        failures -= 1;
        return json(503, { error: 'busy' });
      }
      const item = new DataItem(raw);
      if (!(await DataItem.verify(raw))) return json(400, { error: 'bad signature' });
      store.set(item.id, Buffer.from(item.rawData));
      return json(200, { id: lieAboutId ? 'X'.repeat(43) : item.id, owner: 'o', winc: charge, dataCaches: [], fastFinalityIndexes: [] });
    }
    const status = req.url.match(/^\/tx\/([A-Za-z0-9_-]{43})\/status$/);
    if (req.method === 'GET' && status) return store.has(status[1]) ? json(200, { status: 'CONFIRMED' }) : json(404, {});
    if (req.method === 'GET' && req.url.startsWith('/v1/account/balance/solana')) return json(200, { winc: '123456789' });
    const get = req.url.match(/^\/([A-Za-z0-9_-]{43})$/);
    if (req.method === 'GET' && get && store.has(get[1])) {
      res.writeHead(200);
      return res.end(store.get(get[1]));
    }
    json(404, {});
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  const url = `http://127.0.0.1:${server.address().port}`;
  return { endpoints: { upload: url, payment: url, gateway: url }, store, calls, close: () => new Promise((r) => server.close(r)) };
}

const item = { kind: 'manifest', electionId: '03'.repeat(28), proofId: null, bytes: randomBytes(150_000) };

test('turbo: signed items go to /v1/tx/solana; a known id is not sent again; data reads back', async () => {
  const turbo = await fakeTurbo();
  try {
    const t = turboTransport(turbo.endpoints);
    const signed = await signItem(item, publisherFromSeed(randomBytes(32)));
    for (const d of [...signed.chunks, signed.index]) {
      assert.equal(await t.has(d.id), false);
      assert.equal(await t.send(d), 0n);
      assert.equal(await t.has(d.id), true);
    }
    assert.equal(turbo.calls.filter((c) => c === 'POST /v1/tx/solana').length, 3);
    assert.ok((await t.fetch(signed.chunks[1].id)).equals(item.bytes.subarray(100_000)));
    assert.equal(await t.balance('anything'), 123456789n);
  } finally {
    await turbo.close();
  }
});

test('turbo: a charged upload is reported; a receipt for another id is an error', async () => {
  const paid = await fakeTurbo({ charge: '4200' });
  const liar = await fakeTurbo({ lieAboutId: true });
  try {
    const signed = await signItem(item, publisherFromSeed(randomBytes(32)));
    assert.equal(await turboTransport(paid.endpoints).send(signed.index), 4200n);
    await assert.rejects(turboTransport(liar.endpoints).send(signed.index), /id mismatch/);
  } finally {
    await paid.close();
    await liar.close();
  }
});

test('turbo: a busy service is retried with a fresh stream, and an item Turbo already got is not sent again', async () => {
  const busy = await fakeTurbo({ failFirst: 2 });
  try {
    const signed = await signItem(item, publisherFromSeed(randomBytes(32)));
    assert.equal(await turboTransport(busy.endpoints).send(signed.index), 0n);
    assert.equal(busy.calls.filter((c) => c === 'POST /v1/tx/solana').length, 3);
  } finally {
    await busy.close();
  }
});

test('retry: only throttling, server errors and network failures are retried; digits in URLs and ids are not codes', async () => {
  const T = (e) => classifyError(e).transient;
  assert.equal(T(Object.assign(new Error('x'), { status: 503 })), true);
  assert.deepEqual(classifyError(Object.assign(new Error('x'), { status: 429 })), { throttled: true, transient: true });
  assert.equal(T(Object.assign(new Error('x'), { status: 402 })), false);
  assert.equal(T(new Error('read ECONNRESET')), true);
  assert.equal(T(new TypeError('fetch failed')), true);
  assert.equal(T(new Error('http://127.0.0.1:45123/abc: HTTP 404')), false);
  assert.equal(T(new Error('https://arweave.net/aB500xYz_429-Qq: HTTP 404')), false);

  let n = 0;
  const stats = {};
  assert.equal(await retry(async () => { if (++n < 3) throw Object.assign(new Error('x'), { status: 503 }); return 'ok'; }, stats, { baseMs: 1 }), 'ok');
  assert.equal(stats.retries, 2);
  n = 0;
  await assert.rejects(retry(async () => { n += 1; throw Object.assign(new Error('x'), { status: 400 }); }, {}, { baseMs: 1 }));
  assert.equal(n, 1, 'a 400 is not retried');
});
