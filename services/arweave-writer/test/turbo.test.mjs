// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The Turbo transport against a FAKE Turbo service on loopback (offline; no real network, no credits): the
// SDK's signed-item upload reaches the endpoint we expect, the receipt id must be the item's own id, a
// charge is reported, an id Turbo already has is not sent again, and retries cover passing failures only. What
// turbo-dev did on 2026-12-24 (no answer; a receipt for an item it did not store) loses nothing: the content goes out
// again under a new id, and the index names what is really there. With a byte limit (Arweave mainnet) an item that does not
// fit is not started, and a payment Turbo asks for stops the item.

import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { randomBytes } from 'node:crypto';
import { test } from 'node:test';
import { DataItem } from '@dha-team/arbundles';
import { ByteLimit, ByteLimitError } from '../src/funding.mjs';
import { checkIndex, reassemble, sha256Hex } from '../src/format.mjs';
import { signItem } from '../src/items.mjs';
import { classifyError, retry } from '../src/retry.mjs';
import { publisherFromSeed } from '../src/signer.mjs';
import { UndeliveredError, turboTransport } from '../src/transport.mjs';
import { errorKindOf, uploadJob } from '../src/upload.mjs';

/** A minimal Turbo: POST /v1/tx/solana, GET /tx/:id/status, GET /v1/account/balance/solana, GET /:id. */
async function fakeTurbo({ charge = '0', lieAboutId = false, failFirst = 0, freeItems = Infinity, silentFirst = 0, keepsSilent = true, forgetFirst = 0 } = {}) {
  const store = new Map();
  const calls = [];
  let failures = failFirst;
  let silent = silentFirst;
  let forgets = forgetFirst;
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
        if (keepsSilent) store.set(new DataItem(raw).id, Buffer.from(new DataItem(raw).rawData));
        return;
      }
      if (store.size >= freeItems) return json(402, { error: 'Insufficient balance' });
      const item = new DataItem(raw);
      if (!(await DataItem.verify(raw))) return json(400, { error: 'bad signature' });
      // `forgetFirst`: so many receipts are signed for items that are not stored.
      if (forgets > 0) forgets -= 1;
      else store.set(item.id, Buffer.from(item.rawData));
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
      assert.deepEqual(await t.send(d), { id: d.id, bytes: d.raw.length, winc: 0n });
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
    assert.equal((await turboTransport(paid.endpoints).send(signed.index)).winc, 4200n);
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
    assert.equal((await turboTransport(busy.endpoints).send(signed.index)).id, signed.index.id);
    assert.equal(busy.calls.filter((c) => c === 'POST /v1/tx/solana').length, 3);
  } finally {
    await busy.close();
  }
});

const posts = (turbo) => turbo.calls.filter((c) => c === 'POST /v1/tx/solana').length;

test('turbo-dev: an upload without an answer is given up, and the same content goes out at once under a new id', async () => {
  // Whether Turbo keeps the silent ones or not makes no difference to what counts as uploaded.
  for (const keepsSilent of [false, true]) {
    const turbo = await fakeTurbo({ silentFirst: 2, keepsSilent });
    try {
      const signed = await signItem(item, publisherFromSeed(randomBytes(32)));
      const [chunk] = signed.chunks;
      const troubles = [];
      const sizes = [];
      const t = turboTransport(turbo.endpoints, {}, { waits: [300, 300, 5_000, 5_000] });
      const r = await t.send(chunk, { before: (size) => sizes.push(size), trouble: (what) => troubles.push(what) });
      const silence = { kind: 'no_answer', waitMs: 300, again: true };
      assert.deepEqual(troubles, [silence, silence]);
      assert.notEqual(r.id, chunk.id, 'the id that Turbo may still hold is left alone');
      assert.ok(turbo.store.get(r.id).equals(item.bytes.subarray(0, 100_000)), 'the same content');
      assert.equal(posts(turbo), 3);
      assert.equal(turbo.sockets.size, 3, 'every try has its own connection');
      // What may have been stored without an answer is counted too.
      assert.equal(r.bytes, sizes.reduce((sum, size) => sum + size, 0));
      assert.equal(sizes.length, 3);
    } finally {
      await turbo.close();
    }
  }
});

test('turbo-dev: a receipt for an item that is not there does not count', async () => {
  const turbo = await fakeTurbo({ forgetFirst: 1 });
  try {
    const signed = await signItem(item, publisherFromSeed(randomBytes(32)));
    const troubles = [];
    const r = await turboTransport(turbo.endpoints, {}, { looks: [0, 10] }).send(signed.index, { trouble: (what) => troubles.push(what.kind) });
    assert.deepEqual(troubles, ['not_stored']);
    assert.ok(turbo.store.has(r.id) && !turbo.store.has(signed.index.id));
  } finally {
    await turbo.close();
  }
});

test('turbo-dev: when no try is answered the job fails with its own word, for the panel', async () => {
  const turbo = await fakeTurbo({ silentFirst: Infinity });
  try {
    const signed = await signItem(item, publisherFromSeed(randomBytes(32)));
    const troubles = [];
    const e = await turboTransport(turbo.endpoints, {}, { waits: [100, 100] }).send(signed.index, { trouble: (what) => troubles.push(what.again) }).catch((x) => x);
    assert.ok(e instanceof UndeliveredError);
    assert.equal(errorKindOf(e), 'no_answer');
    assert.deepEqual(troubles, [true, false]);
  } finally {
    await turbo.close();
  }
});

test('an item with lost uploads is complete in the end: its index names the ids that are there', async () => {
  // The first chunk gets no answer and then a receipt for nothing; its third try is stored.
  const turbo = await fakeTurbo({ silentFirst: 1, keepsSilent: false, forgetFirst: 1 });
  try {
    const publisher = publisherFromSeed(randomBytes(32));
    const signed = await signItem(item, publisher);
    const updates = [];
    const troubles = [];
    const transport = turboTransport(turbo.endpoints, {}, { waits: [300, 5_000, 5_000], looks: [0, 10] });
    const done = await uploadJob(jobOf(publisher, updates), { profile: 'arweave-mainnet', publisher, transport, onTrouble: (what) => troubles.push(what.kind) });
    assert.deepEqual(troubles, ['no_answer', 'not_stored']);
    assert.deepEqual([done.items, done.sent], [3, 3]);

    const index = checkIndex(JSON.parse(turbo.store.get(done.indexId).toString('utf8')));
    const ids = index.chunks.map((c) => c.id);
    assert.notEqual(ids[0], signed.chunks[0].id);
    assert.equal(ids[1], signed.chunks[1].id, 'a chunk without trouble keeps its id');
    assert.ok(reassemble(index, ids.map((id) => turbo.store.get(id))).equals(item.bytes), 'byte-identical');
    const [, indexId, chunkIds, bytes] = updates[0].values;
    assert.deepEqual([indexId, chunkIds, bytes], [done.indexId, ids, done.bytes], 'and the database records them');
  } finally {
    await turbo.close();
  }
});

test('arweave-mainnet: a slow upload is not cut off and nothing goes out twice, so that no allowance is used up twice', async () => {
  const turbo = await fakeTurbo({ silentFirst: 1 });
  const trusted = await fakeTurbo({ forgetFirst: 1 });
  try {
    const signed = await signItem(item, publisherFromSeed(randomBytes(32)));
    const permanent = (endpoints) => turboTransport({ ...endpoints, permanent: true }, {}, { waits: [100, 100], looks: [0] });
    const on = { trouble: () => assert.fail('only turbo-dev has these') };
    const sending = permanent(turbo.endpoints).send(signed.index, on).then(() => 'answered', () => 'failed');
    assert.equal(await Promise.race([sending, new Promise((r) => setTimeout(r, 1_000, 'still waiting'))]), 'still waiting');
    // There the signed receipt counts, as before.
    assert.equal((await permanent(trusted.endpoints).send(signed.index, on)).id, signed.index.id);
    assert.deepEqual([posts(turbo), posts(trusted)], [1, 1]);
  } finally {
    await turbo.close();
    await trusted.close();
  }
});

/** An upload job whose database holds only this item's row; `updates` collects what the job writes, `{ sql, values }`. */
function jobOf(publisher, updates) {
  const row = {
    kind: item.kind, election_id: item.electionId, proof_id: null, layer: null, payload: item.bytes, sha256: sha256Hex(item.bytes),
    index_id: null, arweave_profile: 'arweave-mainnet', arweave_publisher: publisher.address,
  };
  return { payload: { item: 1 }, client: { query: async (sql, values) => (sql.includes('SELECT') ? { rows: [row] } : (updates.push({ sql, values }), { rows: [] })) } };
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
