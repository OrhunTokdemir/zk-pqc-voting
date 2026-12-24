// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The Turbo transport against a FAKE Turbo service on loopback (offline; no real network, no credits): the
// SDK's signed-item upload reaches the endpoint we expect, the receipt id must be the item's own id, a
// charge is reported, an id Turbo already has is not sent again, and retries cover passing failures only. With a
// byte limit (Arweave mainnet) an item that does not fit is not started, and a payment Turbo asks for stops the item.

import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { randomBytes } from 'node:crypto';
import { test } from 'node:test';
import { DataItem } from '@dha-team/arbundles';
import { ByteLimit, ByteLimitError } from '../src/funding.mjs';
import { sha256Hex } from '../src/format.mjs';
import { signItem } from '../src/items.mjs';
import { classifyError, retry } from '../src/retry.mjs';
import { publisherFromSeed } from '../src/signer.mjs';
import { turboTransport } from '../src/transport.mjs';
import { errorKindOf, uploadJob } from '../src/upload.mjs';

/** A minimal Turbo: POST /v1/tx/solana, GET /tx/:id/status, GET /v1/account/balance/solana, GET /:id. */
async function fakeTurbo({ charge = '0', lieAboutId = false, failFirst = 0, freeItems = Infinity, silentFirst = 0, keepsSilent = true } = {}) {
  const store = new Map();
  const calls = [];
  let failures = failFirst;
  let silent = silentFirst;
  const sockets = new Set();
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
      sockets.add(req.socket);
      if (silent > 0) {
        // Takes the whole item and never answers; `keepsSilent`: it has stored it nevertheless.
        silent -= 1;
        if (keepsSilent) store.set(new DataItem(raw).id, raw);
        return;
      }
      if (store.size >= freeItems) return json(402, { error: 'Insufficient balance' });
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
  return { endpoints: { upload: url, payment: url, gateway: url }, store, calls, sockets, close: () => new Promise((r) => { server.close(r); server.closeAllConnections(); }) };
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

test('turbo-dev: a request without an answer is cut off and tried again on a new connection', async () => {
  for (const keepsSilent of [false, true]) {
    const turbo = await fakeTurbo({ silentFirst: 1, keepsSilent });
    try {
      const signed = await signItem(item, publisherFromSeed(randomBytes(32)));
      const silences = [];
      const stats = {};
      const t = turboTransport(turbo.endpoints, stats, { waitMs: 300, onSilence: (ms) => silences.push(ms) });
      assert.equal(await t.send(signed.index), 0n);
      assert.deepEqual([silences, stats.retries], [[300], 1]);
      const sent = turbo.calls.filter((c) => c === 'POST /v1/tx/solana').length;
      // An item that arrived although no answer came is not sent twice.
      assert.equal(sent, keepsSilent ? 1 : 2);
      assert.equal(turbo.sockets.size, sent, 'every attempt has its own connection');
      assert.equal(await t.has(signed.index.id), true);
    } finally {
      await turbo.close();
    }
  }
});

test('arweave-mainnet: a slow request is not cut off, so that nothing paid is sent twice', async () => {
  const turbo = await fakeTurbo({ silentFirst: 1 });
  try {
    const signed = await signItem(item, publisherFromSeed(randomBytes(32)));
    const t = turboTransport({ ...turbo.endpoints, permanent: true }, {}, { waitMs: 100, onSilence: () => assert.fail('cut off') });
    const sending = t.send(signed.index).then(() => 'answered', () => 'failed');
    assert.equal(await Promise.race([sending, new Promise((r) => setTimeout(r, 1_000, 'still waiting'))]), 'still waiting');
  } finally {
    await turbo.close();
  }
});

/** An upload job whose database holds only this item's row; `updates` collects what the job writes. */
function jobOf(publisher, updates) {
  const row = {
    kind: item.kind, election_id: item.electionId, proof_id: null, layer: null, payload: item.bytes, sha256: sha256Hex(item.bytes),
    index_id: null, arweave_profile: 'arweave-mainnet', arweave_publisher: publisher.address,
  };
  return { payload: { item: 1 }, client: { query: async (sql) => (sql.includes('SELECT') ? { rows: [row] } : (updates.push(sql), { rows: [] })) } };
}

test('byte limit: an item that does not fit is not started; what Turbo already has does not count', async () => {
  const turbo = await fakeTurbo();
  try {
    const publisher = publisherFromSeed(randomBytes(32));
    const signed = await signItem(item, publisher);
    const sizes = [...signed.chunks, signed.index].map((d) => d.raw.length);
    assert.ok(Math.max(...sizes) < 107_520, 'a full chunk with its header is inside the free size of one item');
    const total = sizes.reduce((a, s) => a + s, 0);
    const updates = [];
    const ctx = (max) => ({ profile: 'arweave-mainnet', publisher, transport: turboTransport(turbo.endpoints), byteLimit: new ByteLimit(max, 107_520) });

    await assert.rejects(uploadJob(jobOf(publisher, updates), ctx(total - 1)), ByteLimitError);
    assert.deepEqual([turbo.store.size, updates.length], [0, 0], 'nothing sent, nothing recorded');

    const exact = ctx(total);
    const done = await uploadJob(jobOf(publisher, updates), exact);
    assert.deepEqual([done.sent, done.bytes, exact.byteLimit.sent, updates.length], [3, total, total, 1]);
    // The same job again (a crash before its commit): everything is there, so even no allowance is enough.
    assert.equal((await uploadJob(jobOf(publisher, updates), ctx(0))).sent, 0);
  } finally {
    await turbo.close();
  }
});

test('a payment Turbo asks for (HTTP 402) is not retried and has its own error kind', async () => {
  const turbo = await fakeTurbo({ freeItems: 1 });
  try {
    const publisher = publisherFromSeed(randomBytes(32));
    const updates = [];
    const e = await uploadJob(jobOf(publisher, updates), { profile: 'arweave-mainnet', publisher, transport: turboTransport(turbo.endpoints) }).catch((x) => x);
    assert.equal(errorKindOf(e), 'payment_required');
    assert.equal(turbo.calls.filter((c) => c === 'POST /v1/tx/solana').length, 2, 'the free one, then one refusal');
    assert.equal(updates.length, 0);
  } finally {
    await turbo.close();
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
