// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Paying for turbo-dev uploads (src/funding.mjs), offline: a FAKE Turbo price service and a FAKE Solana RPC on
// loopback, a key made up for the test (never a real wallet), and a stand-in for the SDK's payment client, so
// nothing is sent to any network and no SOL or credit is spent.
//
// - estimate: bytes from the voters and profile, Turbo's prices for them, the SOL and the 1.5 × limit;
// - SpendLimit and the writer's stop rule: exit 3 for a paid upload without --allow-paid, 4 at the limit;
// - planMainnet and ByteLimit: an Arweave mainnet run starts only when the measured size fits what the wallet may
//   still upload for free and the wallet has no credits; an unreadable answer stops it too;
// - parseSol / solText: decimal SOL only, more than zero, at most 1 SOL;
// - the transaction signer: plain Ed25519 over the message (what a Solana transaction needs);
// - topup: refused outside turbo-dev, without a terminal, on a network that is not devnet, above the wallet's
//   SOL and without the typed word; with it, the payment client gets exactly the amount asked for.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { generateKeyPairSync, verify } from 'node:crypto';
import { PassThrough } from 'node:stream';
import { test } from 'node:test';
import bs58 from 'bs58';
import { SolanaToken } from '@ardrive/turbo-sdk';
import {
  BYTES_PER_VOTER, ByteLimit, ByteLimitError, FIXED_BYTES, MAINNET_MAX_VOTERS, SOLANA_DEVNET_GENESIS, SpendLimit, TOPUP_MAX_SOL,
  creditOf, estimate, estimateBytes, freeTier, mainnetBytes, outOfOrder, parseSol, planMainnet, solText, topup,
} from '../src/funding.mjs';
import { afterCharge, afterFailure } from '../src/main.mjs';
import { publicKeyOfSeed, transactionSignerFromSeed } from '../src/signer.mjs';

/** A made-up Solana key for the test: 64 bytes, seed ‖ public key, base58 (the format wallets export). */
function testKey() {
  const { privateKey } = generateKeyPairSync('ed25519');
  const seed = Buffer.from(privateKey.export({ format: 'jwk' }).d, 'base64url');
  return { seed, base58: bs58.encode(Buffer.concat([seed, publicKeyOfSeed(seed)])), address: bs58.encode(publicKeyOfSeed(seed)) };
}

/** The fake services: Turbo's price and balance answers and two Solana RPC methods. */
async function fakeServices({ genesis = SOLANA_DEVNET_GENESIS, lamports = 2_000_000_000 } = {}) {
  const calls = [];
  const server = createServer(async (req, res) => {
    const body = [];
    for await (const c of req) body.push(c);
    calls.push(`${req.method} ${req.url}`);
    const json = (v) => {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify(v));
    };
    // 1 byte = 10 winc; 1 SOL = 18,000 × 10⁹ winc: round numbers to check the arithmetic.
    let m = req.url.match(/^\/v1\/price\/bytes\/(\d+)$/);
    if (m) return json({ winc: String(BigInt(m[1]) * 10n), adjustments: [] });
    m = req.url.match(/^\/v1\/price\/solana\/(\d+)$/);
    if (m) return json({ winc: String(BigInt(m[1]) * 18_000n), fees: [] });
    if (req.url.startsWith('/v1/account/balance/solana')) return json({ winc: '5000000000000' });
    if (req.method === 'POST' && req.url === '/rpc') {
      const { method } = JSON.parse(Buffer.concat(body));
      if (method === 'getGenesisHash') return json({ jsonrpc: '2.0', id: 1, result: genesis });
      if (method === 'getBalance') return json({ jsonrpc: '2.0', id: 1, result: { value: lamports } });
    }
    res.writeHead(404);
    res.end();
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  const base = `http://127.0.0.1:${server.address().port}`;
  return { base, calls, close: () => new Promise((r) => server.close(r)) };
}

/** A writer config as `writerConfig` gives it, with the test key and the fake endpoints. */
function fakeConfig(base, key, profile = 'turbo-dev') {
  const values = { SOLANA_PRIVATE_KEY_FILE: 'secrets/test.key', SOLANA_RPC_URL: `${base}/rpc` };
  return {
    profile,
    endpoints: { payment: base },
    secret: (k) => values[k] ?? '',
    secretFile: () => Buffer.from(key.base58),
  };
}

/** A terminal stand-in that answers `answer` to the first question. */
function terminal(answer) {
  const input = new PassThrough();
  const output = new PassThrough();
  input.isTTY = true;
  output.isTTY = true;
  let text = '';
  let answered = false;
  output.on('data', (c) => {
    text += c;
    if (!answered && text.includes('Type topup')) {
      answered = true;
      input.end(`${answer}\n`);
    }
  });
  return { input, output, text: () => text };
}

test('estimate: bytes per voter of the profile, Turbo prices for them, SOL and the 1.5 × limit', async () => {
  assert.equal(estimateBytes(1024, 'babybear8'), FIXED_BYTES + 1024 * BYTES_PER_VOTER.babybear8);
  assert.throws(() => estimateBytes(0, 'babybear4'));
  assert.throws(() => estimateBytes(10, 'goldilocks'));
  const s = await fakeServices();
  try {
    const e = await estimate({ payment: s.base }, 1024, 'babybear4');
    const bytes = FIXED_BYTES + 1024 * BYTES_PER_VOTER.babybear4;
    assert.equal(e.bytes, bytes);
    assert.equal(e.winc, String(bytes * 10));
    // SOL = winc / (18,000 × 10⁹ winc per SOL), rounded up to a lamport.
    const lamports = (BigInt(bytes * 10) * 1_000_000_000n + 18_000_000_000_000n - 1n) / 18_000_000_000_000n;
    assert.equal(e.sol, solText(lamports));
    assert.equal(e.limitWinc, String(Math.ceil(bytes * 10 * 1.5)));
  } finally {
    await s.close();
  }
});

/** A payment service that leaves its first `silent` requests without an answer, says 504 to the next `busy`, then answers. */
async function sleepyServices({ silent = 0, busy = 0 } = {}) {
  let n = 0;
  const server = createServer((req, res) => {
    n += 1;
    if (n <= silent) return;
    res.writeHead(n <= silent + busy ? 504 : 200, { 'content-type': 'application/json' });
    res.end(JSON.stringify({ winc: '1000' }));
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  return {
    base: `http://127.0.0.1:${server.address().port}`,
    asked: () => n,
    close: () => new Promise((r) => { server.close(r); server.closeAllConnections(); }),
  };
}

test('a price or balance question that turbo-dev leaves without an answer, or answers with 504, is asked again', async () => {
  const quick = { waitMs: 100, baseMs: 1 };
  for (const first of [{ silent: 2 }, { busy: 2 }, { silent: 1, busy: 1 }]) {
    const s = await sleepyServices(first);
    try {
      assert.equal((await estimate({ payment: s.base }, 8, 'babybear4', quick)).winc, '1000');
      assert.equal(s.asked(), 4, 'two questions, two of them asked again');
      assert.equal(await creditOf(s.base, 'anything', quick), 1000n);
    } finally {
      await s.close();
    }
  }
  // It gives up in the end, and says what it asked for.
  const s = await sleepyServices({ busy: 1_000 });
  try {
    await assert.rejects(creditOf(s.base, 'anything', quick), /Turbo balance: HTTP 504/);
    assert.equal(s.asked(), 6);
  } finally {
    await s.close();
  }
});

test('what of turbo-dev does not work is named, and nothing when all of it answers', async () => {
  const quick = { waitMs: 100, baseMs: 1 };
  const [up, down, quiet] = [await sleepyServices(), await sleepyServices({ busy: 1_000 }), await sleepyServices({ silent: 1_000 })];
  try {
    const all = { upload: up.base, payment: up.base, gateway: up.base };
    assert.deepEqual(await outOfOrder(all, quick), []);
    // As on 2026-12-24: no answer about the price, HTTP 503 from the gateway.
    assert.deepEqual(await outOfOrder({ ...all, payment: quiet.base, gateway: down.base }, quick), ['price', 'gateway']);
    assert.equal(down.asked(), 4);
  } finally {
    await Promise.all([up, down, quiet].map((s) => s.close()));
  }
});

test('the spending limit is reached at the limit, never without one', () => {
  const l = new SpendLimit(100n);
  l.add(60n);
  assert.equal(l.reached, false);
  l.add(40n);
  assert.equal(l.reached, true);
  const none = new SpendLimit(null);
  none.add(10n ** 18n);
  assert.equal(none.reached, false);
  assert.throws(() => new SpendLimit(0n));
});

test('the writer stops at a paid upload without --allow-paid (3) and at the limit with it (4)', () => {
  assert.equal(afterCharge(0n, { allowPaid: false, limit: new SpendLimit(null) }), null);
  assert.equal(afterCharge(5n, { allowPaid: false, limit: new SpendLimit(null) }), 3);
  const limit = new SpendLimit(100n);
  assert.equal(afterCharge(60n, { allowPaid: true, limit }), null);
  assert.equal(afterCharge(0n, { allowPaid: true, limit }), null);
  assert.equal(afterCharge(40n, { allowPaid: true, limit }), 4);
  // Without a limit a paid run never stops for its spending.
  assert.equal(afterCharge(10n ** 15n, { allowPaid: true, limit: new SpendLimit(null) }), null);
});

test('SOL amounts: decimal, above zero, at most the top-up maximum', () => {
  assert.equal(parseSol('0.15'), 150_000_000n);
  assert.equal(parseSol('1'), 1_000_000_000n);
  assert.equal(TOPUP_MAX_SOL, 1);
  for (const bad of ['0', '0.0', '1.000000001', '2', '-1', '1e3', '0.1234567891', 'abc', '']) assert.throws(() => parseSol(bad), bad);
  assert.equal(solText(150_000_000n), '0.15');
  assert.equal(solText(2_000_000_000n), '2');
});

test('the transaction signer signs the message bytes with plain Ed25519', async () => {
  const k = testKey();
  const s = transactionSignerFromSeed(Buffer.from(k.seed));
  assert.equal(s.address, k.address);
  const msg = Buffer.from('a solana transaction message');
  const sig = await s.signData(msg);
  const pub = await s.getPublicKey();
  // The public key as a key object, to verify with Node's crypto.
  const { createPublicKey } = await import('node:crypto');
  const key = createPublicKey({ key: { kty: 'OKP', crv: 'Ed25519', x: pub.toString('base64url') }, format: 'jwk' });
  assert.equal(verify(null, msg, key, sig), true);
});

test("the SDK's Solana transfer signed by our signer verifies (no network: blockhash and submission stubbed)", async () => {
  const k = testKey();
  const signer = transactionSignerFromSeed(Buffer.from(k.seed));
  const token = new SolanaToken({ gatewayUrl: 'http://127.0.0.1:9' });
  token.connection = { getLatestBlockhash: async () => ({ blockhash: bs58.encode(Buffer.alloc(32, 7)), lastValidBlockHeight: 1 }) };
  let sent = null;
  token.submitTx = async (tx, id) => { sent = { tx, id }; };
  const target = testKey().address;
  const r = await token.createAndSubmitTx({ target, tokenAmount: '100000000', signer });
  assert.equal(r.target, target);
  assert.equal(sent.id, r.id);
  // Every signature of the transaction checks out, and the one signer is our address.
  assert.equal(sent.tx.verifySignatures(), true);
  assert.equal(sent.tx.feePayer.toBase58(), k.address);
});

test('topup: refused outside turbo-dev, without a terminal, off devnet, above the wallet, without the word', async () => {
  const k = testKey();
  const s = await fakeServices();
  const notTty = { isTTY: false };
  let paid = 0;
  const makePayment = () => ({ topUpWithTokens: async () => { paid += 1; return {}; } });
  try {
    await assert.rejects(topup(fakeConfig(s.base, k, 'arweave-mainnet'), { sol: '0.1' }, { makePayment }), /turbo-dev only/);
    await assert.rejects(topup(fakeConfig(s.base, k, 'arlocal'), { sol: '0.1' }, { makePayment }), /turbo-dev only/);
    await assert.rejects(topup(fakeConfig(s.base, k), { sol: '5' }, { makePayment }), /at most 1 SOL/);
    await assert.rejects(topup(fakeConfig(s.base, k), { sol: '0.1' }, { input: notTty, output: notTty, makePayment }), /needs a terminal/);
    const t = terminal('no');
    await assert.rejects(topup(fakeConfig(s.base, k), { sol: '0.1' }, { input: t.input, output: t.output, makePayment }), /not confirmed/);
    // The screen shows the wallet's SOL, its credits and what the amount buys, and says it is test money.
    assert.match(t.text(), /devnet SOL now: +2\n/);
    assert.match(t.text(), /Turbo credits now: +5\.0000/);
    assert.match(t.text(), /send: +0\.1 devnet SOL \(test money, not real\) → about 1\.8000 credits/);
  } finally {
    await s.close();
  }
  const mainnetRpc = await fakeServices({ genesis: '5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d' });
  try {
    const t = terminal('topup');
    await assert.rejects(topup(fakeConfig(mainnetRpc.base, k), { sol: '0.1' }, { input: t.input, output: t.output, makePayment }), /not Solana devnet/);
  } finally {
    await mainnetRpc.close();
  }
  const poor = await fakeServices({ lamports: 100_000_000 });
  try {
    const t = terminal('topup');
    await assert.rejects(topup(fakeConfig(poor.base, k), { sol: '0.1' }, { input: t.input, output: t.output, makePayment }), /too little devnet SOL/);
  } finally {
    await poor.close();
  }
  assert.equal(paid, 0);
});

test('topup: after the typed word the payment client gets exactly the amount, and the key never reaches the screen', async () => {
  const k = testKey();
  const s = await fakeServices();
  const seen = [];
  const makePayment = ({ payment, rpc, signer }) => {
    seen.push({ payment, rpc, address: signer.address });
    return { topUpWithTokens: async (a) => { seen.push(a); return { id: 'TestTx111', winc: '1800000000000' }; } };
  };
  try {
    const t = terminal('topup');
    const code = await topup(fakeConfig(s.base, k), { sol: '0.1' }, { input: t.input, output: t.output, makePayment });
    assert.equal(code, 0);
    assert.deepEqual(seen, [{ payment: s.base, rpc: `${s.base}/rpc`, address: k.address }, { tokenAmount: '100000000' }]);
    assert.match(t.text(), /sent: Solana transaction TestTx111; credited 1\.8000 credits/);
    assert.ok(!t.text().includes(k.base58));
    assert.ok(!t.text().includes(bs58.encode(k.seed)));
  } finally {
    await s.close();
  }
});

/** Turbo's mainnet answers of 2026-12-23, with another allowance left. */
const FREE_TIER = 10_485_760;
function fakeFree({ left = FREE_TIER, answer = { bytesRemaining: left }, status = 200, info = { freeTier: { lifetimeBytes: FREE_TIER, maxItemBytes: 107_520 } } } = {}) {
  return async (url) => (String(url).endsWith('/info')
    ? { ok: true, status: 200, json: async () => info }
    : { ok: status === 200, status, json: async () => answer });
}
const ENDPOINTS = { upload: 'https://upload.example', payment: 'https://payment.example' };

test('mainnet size: above both measured 64-voter elections, inside the free tier, nothing larger', () => {
  const bytes = mainnetBytes(MAINNET_MAX_VOTERS, 'babybear4');
  // The two measured runs' own records (reports/): the estimate must not be below what they uploaded.
  for (const run of ['2026-12-22-sepolia-turbo-dev-64oy-bb4', '2026-12-22-sepolia-turbo-dev-64oy-bb4-slots']) {
    const spending = JSON.parse(readFileSync(new URL(`../../../reports/${run}/spending.json`, import.meta.url), 'utf8'));
    assert.ok(bytes > Number(spending.totals.upload_bytes), run);
  }
  assert.ok(bytes < FREE_TIER);
  assert.throws(() => mainnetBytes(MAINNET_MAX_VOTERS + 1, 'babybear4'), /1 to 64 voters/);
  assert.throws(() => mainnetBytes(8, 'babybear8'), /babybear4 only/);
});

test('mainnet plan: refused when the allowance is short, the wallet has credits or Turbo gives no clear answer', async () => {
  const run = { address: 'A', credit: 0n, voters: 64, profile: 'babybear4' };
  const plan = await planMainnet(ENDPOINTS, run, fakeFree());
  assert.deepEqual([plan.publisher, plan.bytes, plan.freeBytes, plan.maxItemBytes], ['A', mainnetBytes(64, 'babybear4'), FREE_TIER, 107_520]);
  await assert.rejects(planMainnet(ENDPOINTS, run, fakeFree({ left: plan.bytes - 1 })), /nothing was sent/);
  await assert.rejects(planMainnet(ENDPOINTS, { ...run, credit: 1n }, fakeFree()), /has Turbo credits/);
  // `null` is how the SDK says "no limit" and also what it makes of a missing answer: never taken as a yes.
  for (const bad of [{ left: null }, { answer: {} }, { left: '10485760' }, { status: 404 }, { status: 500 }, { info: {} }]) {
    await assert.rejects(freeTier(ENDPOINTS, 'A', fakeFree(bad)), /Turbo free allowance/, JSON.stringify(bad));
  }
});

test('the end of the free tier stops the writer with exit code 5; a passing failure does not', () => {
  assert.equal(afterFailure({ job: 1, errorKind: 'byte_limit', overLimit: 'why' }), 5);
  assert.equal(afterFailure({ job: 1, errorKind: 'payment_required', failed: false }), 5);
  assert.equal(afterFailure({ job: 1, errorKind: 'upload_unavailable', failed: false }), null);
});

test('byte limit: an item is refused before any of it is sent; without a limit everything passes', () => {
  const limit = new ByteLimit(1_000, 600);
  limit.admit([600, 400]);
  limit.take(600);
  assert.throws(() => limit.admit([300, 101]), ByteLimitError);
  assert.throws(() => limit.admit([601]), /larger than the free 600/);
  limit.admit([300, 100]);
  assert.equal(limit.sent, 600, 'asking counts nothing');
  // A piece that is sent again after a lost answer was not asked for before: it must fit too.
  limit.take(300);
  assert.throws(() => limit.take(101), ByteLimitError);
  assert.equal(limit.sent, 900);
  new ByteLimit().admit([1e12]);
});
