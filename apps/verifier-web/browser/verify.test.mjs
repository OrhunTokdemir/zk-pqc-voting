// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The verifier page in a real browser, under its Content-Security-Policy, against an election's public
// records alone (records_fixture.rs): no service of the election exists. An honest election passes; one
// with somebody else's records beside it passes as well; a changed list, a broken proof and a foreign
// publisher do not; a node that does not answer leaves the result "not fully checked". A voter's N_e and
// receipt are in no request, and the N_e leaves the address bar as soon as the page has read it. A BabyBear⁸
// election has no aggregate proof: it is valid only once its recount passed.
//
// SCREENSHOTS=<folder> also saves a picture of each result.

import assert from 'node:assert/strict';
import { after, before, beforeEach, test } from 'node:test';
import playwright from 'playwright';
import { servePage, startRecords } from './site.mjs';
import tr from '../messages/tr.json' with { type: 'json' };
import en from '../messages/en.json' with { type: 'json' };
import { checkThemeSwitch } from '../../voter-web/browser/theme.mjs';

const PICTURES = process.env.SCREENSHOTS;

let records, page_, small, browser, context, page, problems, requests;

before(async () => {
  records = await startRecords();
  const config = { v: 1, adminKey: records.adminKey, gateway: records.addresses.gateway, node: records.addresses.node };
  page_ = await servePage(config);
  // The same page with a recount that waits for a click (any election is "large").
  small = await servePage({ ...config, recountBytes: 1 });
  browser = await playwright[process.env.BROWSER ?? 'chromium'].launch();
});
after(async () => {
  await browser?.close();
  page_?.close();
  small?.close();
  records?.close();
});

/** A new browser profile on `url`; every request of the page and its worker is kept. */
async function open(url, locale = 'tr-TR') {
  await context?.close();
  context = await browser.newContext({ locale, viewport: { width: 900, height: 1000 } });
  page = await context.newPage();
  problems = [];
  requests = [];
  page.on('console', (m) => m.type() === 'error' && problems.push(m.text()));
  page.on('pageerror', (e) => problems.push(String(e)));
  context.on('request', (r) => requests.push({ url: r.url(), body: r.postData() ?? '', headers: JSON.stringify(r.headers()) }));
  await page.goto(url);
}
beforeEach(() => records.publish('honest'));

const nullifier = () => records.ballots[0];
const link = (site = page_, n = nullifier()) => `${site.origin}/verify#e=${records.election}&n=${n}`;
const choice = (m, vote) => records.candidates[vote] ?? m.verify.blank_vote;
/** ICU text without its values, to find it on the page. */
const text = (s, values = {}) => s.replace(/\{(\w+)\}/g, (_, k) => values[k]);

async function summary(m, state) {
  await page.getByText(m.summary[state], { exact: true }).waitFor({ timeout: 120_000 });
}
const state = (id) => page.locator(`[data-check="${id}"]`).getAttribute('data-state');
async function picture(name) {
  if (PICTURES) await page.screenshot({ path: `${PICTURES}/verifier-${name}.png`, fullPage: true });
}

/** Nothing the page or its worker sent holds an N_e, and nothing went anywhere but the three addresses. */
function nothingLeft() {
  // The worker's requests are seen too: otherwise this check would pass by seeing nothing.
  assert.ok(requests.some((r) => r.url === `${records.addresses.gateway}/graphql`), 'no request of the worker was seen');
  const allowed = [page_.origin, small.origin, records.addresses.gateway, records.addresses.node].map((o) => new URL(o).origin);
  for (const r of requests) {
    assert.ok(allowed.includes(new URL(r.url).origin), r.url);
    for (const n of [...records.ballots, ...records.wide.ballots]) {
      for (const part of [r.url, r.body, r.headers]) assert.ok(!part.includes(n), `an N_e in a request to ${r.url}`);
    }
  }
}

async function upload(receipt) {
  await page.getByLabel(tr.verify.receipt).setInputFiles({ name: 'receipt.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(receipt)) });
}

test('an honest election is verified from its records alone, and the voter finds their ballot locally', async () => {
  await open(link());
  // The fragment is read and gone as soon as the page runs: the address bar shows /verify only, and so does
  // this entry of the history.
  await page.waitForURL(`${page_.origin}/verify`, { timeout: 5_000 });
  assert.equal(await page.evaluate(() => location.hash), '');
  await summary(tr, 'valid');
  for (const id of ['manifest', 'eligibility-tree', 'voting-tree', 'ballot-list', 'ethereum-packet', 'result', 'ethereum-nullifiers', 'recount']) {
    assert.equal(await state(id), 'passed', id);
  }
  await page.getByText(text(tr.own.counted_link, { choice: choice(tr, records.vote) })).waitFor();
  const votes = await page.locator('tbody td:nth-child(2)').allTextContents();
  assert.deepEqual(votes.map(Number), records.tally);
  await picture('valid');

  // The command says the same at a terminal, from the same addresses.
  const command = await page.locator('pre.command').textContent();
  assert.ok(command.startsWith(`ETH_RPC_URL=${new URL(records.addresses.node).href} verifier-cli election `), command);
  assert.ok(command.endsWith(` --gateway ${new URL(records.addresses.gateway).origin} --recount`), command);

  // The receipt: read on the page, its signature checked, and found in the list. The answer stands beside the field.
  await upload(records.receipt);
  await page.locator('.file').getByText(tr.verify.receipt_file.replace('{file}', 'receipt.json')).waitFor();
  await page.locator('.file').getByText(text(tr.own.counted_receipt, { choice: choice(tr, records.vote) })).waitFor();
  await page.getByText(text(tr.own.counted_receipt, { choice: choice(tr, records.vote) })).waitFor();
  // A receipt the server signed for another vote: evidence for a complaint.
  await upload(records.otherReceipt);
  await page.getByText(tr.own.evidence, { exact: true }).waitFor();
  await page.getByText(text(tr.own.counted_differently, { receipt: choice(tr, records.otherVote), listed: choice(tr, records.vote) })).waitFor();
  // A changed receipt does not carry the server's signature any more.
  await upload({ ...records.receipt, statement: { ...records.receipt.statement, vote: records.otherVote } });
  await page.getByText(tr.errors.receipt_signature).waitFor();
  await upload({ not: 'a receipt' });
  await page.locator('.file').getByText(tr.errors.receipt_malformed).waitFor();
  await picture('receipt');

  nothingLeft();
  assert.deepEqual(problems, []);
});

test('the theme follows the device until the switch in the top bar is pressed', async () => {
  await open(page_.origin);
  await checkThemeSwitch(page, tr.app.dark_theme);
  assert.deepEqual(problems, []);
});

test('records that somebody else posted with the same tags change nothing', async () => {
  await records.publish('flooded');
  await open(link());
  await summary(tr, 'valid');
  nothingLeft();
  assert.deepEqual(problems, []);
});

test('only somebody else\'s records: nothing is accepted in their place', async () => {
  await records.publish('foreign');
  await open(link());
  await summary(tr, 'invalid');
  assert.equal(await state('manifest'), 'failed');
  await page.getByText(tr.problem['bad-signature'], { exact: false }).first().waitFor();
  await page.getByText(tr.own.unknown).waitFor();
  nothingLeft();
});

test('a list that is not the signed one says nothing about anybody\'s ballot', async () => {
  await records.publish('changed-list');
  await open(link());
  await summary(tr, 'invalid');
  assert.equal(await state('result'), 'failed');
  await page.getByText(tr.own.unknown).waitFor();
  await picture('invalid');
  nothingLeft();
});

test('a ballot proof that is not what was published fails the recount', async () => {
  await records.publish('broken-proof');
  await open(link());
  await summary(tr, 'invalid');
  assert.equal(await state('recount'), 'failed');
  nothingLeft();
});

test('a signed receipt that the published list leaves out is evidence for a complaint', async () => {
  await records.publish('left-out');
  await open(link());
  // The election is consistent in itself: only the receipt shows what is missing.
  await summary(tr, 'valid');
  await page.getByText(tr.own.missing_link).waitFor();
  await upload(records.receipt);
  await page.getByText(tr.own.missing_receipt).waitFor();
  await picture('evidence');
  nothingLeft();
});

test('without an answer from the Ethereum node the result is not fully checked, never valid', async () => {
  await records.publish('node-down');
  await open(link());
  await summary(tr, 'incomplete');
  assert.equal(await state('ethereum-packet'), 'unchecked');
  assert.equal(await state('ethereum-nullifiers'), 'unchecked');
  // The signed result still comes from Arweave, checked against the list.
  assert.equal(await state('result'), 'passed');
  nothingLeft();
});

test('a large election waits for a click before the recount, and the reader can paste a link (English)', async () => {
  await open(small.origin, 'en-GB');
  await page.getByRole('heading', { name: en.verify.title }).waitFor();
  const field = page.getByLabel(en.verify.link);
  await field.fill(link(small));
  await page.getByRole('button', { name: en.verify.check }).click();
  // The field held an N_e: it is empty again.
  assert.equal(await field.inputValue(), '');
  await summary(en, 'not_recounted');
  assert.equal(await page.locator('[data-check="recount"]').count(), 0);
  await page.getByRole('button', { name: /full recount/ }).click();
  await summary(en, 'valid');
  await page.getByText(text(en.own.counted_link, { choice: choice(en, records.vote) })).waitFor();
  nothingLeft();
  assert.deepEqual(problems, []);
});

test('a link that names no election is refused without a request to the records', async () => {
  await open(page_.origin);
  await page.getByLabel(tr.verify.link).fill('e=');
  await page.getByRole('button', { name: tr.verify.check }).click();
  await page.getByText(tr.errors.bad_link).waitFor();
  assert.deepEqual(requests.filter((r) => !r.url.startsWith(page_.origin)), []);
});

/** The link of the BabyBear⁸ election, with its first listed ballot's wide N_e (120 hex digits). */
const wideLink = (site = page_) => `${site.origin}/verify#e=${records.wide.election}&n=${records.wide.ballots[0]}`;

test('a BabyBear⁸ election has no aggregate proof: it is valid only after its recount', async () => {
  await records.publish('babybear8');
  // A page whose recount waits for a click: the result must not look verified before it.
  await open(wideLink(small));
  await summary(tr, 'not_recounted');
  await page.getByText(tr.summary.not_recounted_required_text).waitFor();
  await page.locator('[data-profile="BabyBear⁸"]').waitFor();
  await page.getByText(tr.verify.profile_recount, { exact: false }).waitFor();
  assert.equal(await page.locator('[data-check="final-proof"]').count(), 0);
  await page.getByText(tr.verify.no_final_proof_text).waitFor();
  for (const id of ['manifest', 'eligibility-tree', 'voting-tree', 'ballot-list', 'ethereum-packet', 'result', 'ethereum-nullifiers']) {
    assert.equal(await state(id), 'passed', id);
  }
  // The voter's ballot, from the wide N_e of the link and from the server's wide receipt.
  await page.getByText(text(tr.own.counted_link, { choice: choice(tr, records.wide.vote) })).waitFor();
  await upload(records.wide.receipt);
  await page.getByText(text(tr.own.counted_receipt, { choice: choice(tr, records.wide.vote) })).waitFor();
  await picture('babybear8-not-recounted');
  await page.getByRole('button', { name: /yeniden sayım/ }).click();
  await summary(tr, 'valid');
  assert.equal(await state('recount'), 'passed');
  const votes = await page.locator('tbody td:nth-child(2)').allTextContents();
  assert.deepEqual(votes.map(Number), records.wide.tally);
  await picture('babybear8-valid');
  nothingLeft();
  assert.deepEqual(problems, []);
});

test('a BabyBear⁸ election with a broken ballot proof fails its recount (English)', async () => {
  await records.publish('babybear8-broken-proof');
  // Small enough to be recounted at once.
  await open(wideLink(), 'en-GB');
  await summary(en, 'invalid');
  assert.equal(await state('recount'), 'failed');
  await page.getByText(en.verify.profile_recount, { exact: false }).waitFor();
  nothingLeft();
});
