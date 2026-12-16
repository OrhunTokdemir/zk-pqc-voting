// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The voter application's core in a real browser: worker, WebCrypto, IndexedDB, and real HTTP requests to
// the test services. Every request the browser makes is recorded here with its body, and the services tell
// what they read after the OHTTP decryption, so "the secret is in no request" is checked on both sides.
//
// `make browser-test` builds what is needed and runs it; BROWSER=firefox picks another browser.

import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, beforeEach, test } from 'node:test';
import playwright from 'playwright';
import { buildCore } from '../scripts/build-core.mjs';
import { ROOT, serveFiles, startServices } from './site.mjs';

const PIN = '28461937';
/** BIP-39's 256-bit reference vector: a fixed, public test secret with known bytes. */
const WORDS =
  'hamster diagram private dutch cause delay private meat slide toddler razor book happy fancy gospel tennis maple dilemma loan word shrug inflict delay length';
const SECRET = Buffer.from('68a79eaca2324873eacc50cb9c6eca8cc68ea5d936f98787c60c7ebc74e6ce7c', 'hex');

let services, site, browser, folder;
let context, page, requests;

before(async () => {
  services = await startServices();
  folder = mkdtempSync(join(tmpdir(), 'zkv-browser-'));
  const { adminKey, edevletKey } = services;
  buildCore({
    config: { v: 1, environment: 'dev', adminKey, edevletKey, services: services.services, maxDelayMs: 20 },
    out: join(folder, 'voter'),
  });
  site = await serveFiles({
    '/': join(ROOT, 'apps/voter-web/browser/page.html'),
    '/voter/': join(folder, 'voter'),
    '/core/': join(ROOT, 'apps/voter-web/src/core'),
    '/wasm-js/': join(ROOT, 'crates/wasm/js'),
  });
  browser = await playwright[process.env.BROWSER ?? 'chromium'].launch();
});

after(async () => {
  await browser?.close();
  site?.close();
  services?.close();
  if (folder) rmSync(folder, { recursive: true, force: true });
});

// A new browser profile and new services for each test.
beforeEach(async () => {
  await services.reset();
  await context?.close();
  context = await browser.newContext();
  requests = [];
  context.on('request', (r) => requests.push(r));
  page = await context.newPage();
  await page.goto(site.origin);
});

/** Runs an operation of the session in the page; a refusal rejects with its code. */
const call = (op, ...args) =>
  page
    .evaluate(
      ([o, a]) => window.session.call(o, ...a).then((value) => ({ value }), (e) => ({ error: e.message })),
      [op, args],
    )
    .then(({ value, error }) => {
      if (error) throw new Error(error);
      return value;
    });
const refused = (promise, code) => assert.rejects(promise, { message: code });
const election = () => services.election;

/** A registered voter with the fixed secret, the PIN set, in the preparation phase. */
async function registered() {
  await call('restore', WORDS);
  await call('setPin', PIN);
  await call('register', services.identity, services.password);
  await services.set({ phase: 'preparation' });
  assert.equal((await call('elections')).refused, 0);
}
async function prepared() {
  await registered();
  assert.equal((await call('prepare', election())).commitment.step, 'accepted');
  await services.set({ phase: 'voting' });
}

/** Everything the browser keeps for the site, as one text of bytes (latin1) and one of JSON. */
const stored = () =>
  page.evaluate(async () => {
    const out = [];
    for (const { name } of await indexedDB.databases()) {
      const db = await new Promise((ok) => (indexedDB.open(name).onsuccess = (e) => ok(e.target.result)));
      for (const store of db.objectStoreNames) {
        const all = await new Promise(
          (ok) => (db.transaction(store).objectStore(store).getAll().onsuccess = (e) => ok(e.target.result)),
        );
        for (const v of all) out.push(v instanceof Uint8Array ? Array.from(v) : JSON.stringify(v));
      }
    }
    return { out, cookies: document.cookie, local: JSON.stringify(localStorage), session: JSON.stringify(sessionStorage) };
  });

/** Every form the bytes of a value could take in a request or a record. */
function spellings(value) {
  const hex = value.toString('hex');
  return [
    value, Buffer.from(hex), Buffer.from(hex.toUpperCase()),
    Buffer.from(value.toString('base64').replace(/=+$/, '')), Buffer.from(value.toString('base64url')),
    Buffer.from(JSON.stringify([...value]).slice(1, -1)),
  ];
}
const contains = (haystack, value) => spellings(value).some((s) => Buffer.from(haystack).includes(s));

test('an election from registration to the result; s leaves nowhere, K only to e-Devlet', async () => {
  await prepared();
  // Bytes cross from the worker to the page as bytes; only a picture with the signed digest does.
  const images = await page.evaluate(
    (id) => window.session.call('images', id).then((all) => all.map(({ data, ...i }) => ({ ...i, jpeg: data[0] === 0xff }))),
    election(),
  );
  assert.deepEqual(images, [{ vote: 0, mediaType: 'image/jpeg', jpeg: true }]);
  await services.set({ slowDecisions: 2 });
  const { ballot } = await call('vote', election(), 1);
  assert.equal(ballot.step, 'counted');
  assert.equal(ballot.receipt.vote, 1);
  assert.equal(JSON.parse(await call('receiptFile', election())).statement.vote, 1);
  await services.set({ phase: 'final' });
  assert.deepEqual((await call('result', election())).tally, [0, 1, 0]);
  assert.equal((await call('publication', election())).on_ethereum, true);

  // --- What the browser sent, as it sent it ---
  const own = requests.filter((r) => !r.url().startsWith(site.origin) && !r.url().startsWith('blob:'));
  assert.ok(own.length > 10);
  const { services: origins } = services;
  for (const r of own) {
    const body = r.postDataBuffer() ?? Buffer.alloc(0);
    const headers = await r.allHeaders();
    assert.ok(!contains(body, SECRET) && !contains(r.url(), SECRET), r.url());
    assert.equal(headers.cookie, undefined);
    assert.equal(headers.authorization, undefined);
    assert.equal(headers.referer, undefined);
    // Only reads, the registration and the relay: nothing else is ever posted.
    if (r.method() === 'POST') {
      assert.ok([`${origins.edevlet}/v1/registration`, `${origins.relay}/v1/ohttp`].includes(r.url()), r.url());
    }
  }
  // Every relay request has the same size and type.
  const relayed = own.filter((r) => r.method() === 'POST' && r.url().startsWith(origins.relay));
  assert.equal(new Set(relayed.map((r) => r.postDataBuffer().length)).size, 1);

  // --- What the services read, after decryption ---
  const seen = await services.seen();
  for (const r of seen) assert.ok(!contains(r.body, SECRET) && !contains(r.path, SECRET), r.path);
  const k = JSON.parse(seen.find((r) => r.path === '/v1/registration').body).registration_key;
  assert.deepEqual(seen.filter((r) => r.body.includes(k)).map((r) => r.path), ['/v1/registration']);
  // The same on the browser's side. This is also the positive control of the search above: K is found where
  // it must be, so the bodies of the worker's requests are really recorded.
  const withK = own.filter((r) => contains(r.postDataBuffer() ?? '', Buffer.from(k, 'hex')) || r.url().includes(k));
  assert.deepEqual(withK.map((r) => r.url()), [`${origins.edevlet}/v1/registration`]);
  const { nullifier } = JSON.parse(seen.find((r) => r.path === '/v1/ballots').body);
  const { commitment } = JSON.parse(seen.find((r) => r.path === '/v1/permits').body);
  for (const value of [nullifier, commitment]) {
    assert.ok(seen.filter((r) => r.body.includes(value) || r.path.includes(value)).every((r) => r.through_relay));
    for (const r of own) assert.ok(!contains(r.postDataBuffer() ?? '', Buffer.from(value, 'hex')));
  }
  // The trees and the pictures are read whole; nobody asks for a path, a leaf or one candidate's picture.
  const reads = new Set(seen.filter((r) => r.method === 'GET').map((r) => r.path));
  const of = (what) => `/v1/elections/${election()}/${what}`;
  assert.deepEqual([...reads].sort(), [
    '/v1/elections', of('eligibility'), of('images'), of('publication'), of('result'), of('voting-tree'),
    '/v1/ohttp-keys',
  ].sort());
});

test('what the browser stores is encrypted and opens with the PIN only', async () => {
  await prepared();
  await call('vote', election(), 2);
  const { out, cookies, local, session } = await stored();
  assert.deepEqual([cookies, local, session], ['', '{}', '{}']);
  const record = Buffer.from(out.find((v) => Array.isArray(v)));
  const { ballot } = await call('election', election());
  for (const value of [SECRET, Buffer.from(ballot.receipt.nullifier, 'hex'), Buffer.from(election(), 'hex')]) {
    assert.ok(!contains(record, value));
    assert.ok(out.every((v) => Array.isArray(v) || !contains(v, value)));
  }
  for (const word of WORDS.split(' ')) assert.ok(!record.includes(word));

  // Locked: nothing is readable; a wrong PIN changes nothing; the right one brings the receipt back.
  await page.evaluate(() => window.session.lock());
  assert.equal((await call('status')).unlocked, false);
  await refused(call('words', '28461938'), 'wrong_pin');
  await refused(call('receiptFile', election()), 'locked');
  await call('unlock', PIN);
  await call('elections');
  assert.equal((await call('election', election())).ballot.step, 'counted');
  assert.equal(await call('words', PIN), WORDS);
});

test('five wrong PINs: the browser waits, also after a reload; the record stays', async () => {
  await call('restore', WORDS);
  await call('setPin', PIN);
  const before = createHash('sha256').update(JSON.stringify((await stored()).out.find(Array.isArray))).digest('hex');
  await page.reload();
  for (let i = 0; i < 5; i++) await refused(call('unlock', '00000001'), 'wrong_pin');
  await refused(call('unlock', PIN), 'pin_wait');
  await page.reload();
  await refused(call('unlock', PIN), 'pin_wait');
  const { waitMs } = await call('status');
  assert.ok(waitMs > 0 && waitMs <= 30_000);
  const now = createHash('sha256').update(JSON.stringify((await stored()).out.find(Array.isArray))).digest('hex');
  assert.equal(now, before);
});

test('a page closed after the ballot was sent shows its receipt on the next visit', async () => {
  await prepared();
  // The relay takes the ballot but its answer never arrives: the page closes while it waits.
  await services.set({ slowDecisions: 1_000 });
  await page.evaluate((id) => void window.session.call('vote', id, 0).catch(() => {}), election());
  while (!(await services.seen()).some((r) => r.path === '/v1/ballots')) await page.waitForTimeout(50);
  await page.reload();
  await services.set({ slowDecisions: 0 });
  await call('unlock', PIN);
  await call('elections');
  assert.deepEqual((await call('election', election())).ballot, { step: 'cast', vote: 0 });
  assert.equal((await call('resumeBallot', election())).ballot.step, 'counted');
  const ballots = (await services.seen()).filter((r) => r.path === '/v1/ballots');
  assert.equal(new Set(ballots.map((r) => r.body)).size, 1);
});

test('forged manifests and gateway keys are refused', async () => {
  await call('restore', WORDS);
  await call('setPin', PIN);
  for (const fault of ['ForgedManifest', 'ForeignEdevletKey']) {
    await services.set({ faults: [fault] });
    assert.deepEqual(await call('elections'), { elections: [], refused: 1 });
  }
  await services.set({ faults: [] });
  await call('register', services.identity, services.password);
  await services.set({ phase: 'preparation' });
  await call('elections');
  for (const [fault, code] of [['ForgedOhttpKeys', 'untrusted_ohttp_keys'], ['ExpiredOhttpKeys', 'expired_ohttp_keys']]) {
    await services.set({ faults: [fault] });
    await refused(call('prepare', election()), code);
  }
  assert.ok(!(await services.seen()).some((r) => r.through_relay));
});

test('forged receipts, dropped commitments and forged results are refused', async () => {
  await prepared();
  await services.set({ faults: ['DroppedCommitment'] });
  await refused(call('vote', election(), 1), 'not_in_voting_tree');
  await services.set({ faults: ['ForgedReceipt'] });
  await refused(call('vote', election(), 1), 'bad_signature');
  assert.equal((await call('election', election())).ballot.step, 'cast');
  await services.set({ faults: [] });
  assert.equal((await call('resumeBallot', election())).ballot.step, 'counted');
  await services.set({ phase: 'final', faults: ['ForgedResult'] });
  await refused(call('result', election()), 'bad_signature');
});

test('another ballot with the same N_e is reported with its receipt', async () => {
  await prepared();
  await services.set({ faults: ['RivalBallot'] });
  const { ballot } = await call('vote', election(), 1);
  assert.equal(ballot.step, 'other');
  assert.equal(ballot.sent, 1);
  assert.equal(ballot.receipt.vote, 2);
});

test('a changed gateway key and a busy relay do not stop the voter', async () => {
  await registered();
  await call('prepare', election());
  await services.set({ phase: 'voting', rotateGateway: 6, relayStatus: [429] });
  assert.equal((await call('vote', election(), 1)).ballot.step, 'counted');
  assert.equal((await services.seen()).filter((r) => r.path === '/v1/ohttp-keys').length, 2);
});

test('only one tab works with the device', async () => {
  assert.equal((await call('status')).hasRecord, false);
  const second = await context.newPage();
  await second.goto(site.origin);
  const answer = await second.evaluate(() => window.session.call('status').catch((e) => e.message));
  assert.equal(answer, 'another_tab');
});
