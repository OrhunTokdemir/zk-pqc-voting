// SPDX-License-Identifier: MIT OR Apache-2.0
//
// `make e2e-admin`: a whole mock election from the demo's page (scripts/demo), in a browser, by one person who
// is the administration and a voter. Nothing is done at a terminal. devtool's end checks then compare the
// counted ballots, the signatures and what was published with what the fake voters sent.

import assert from 'node:assert/strict';
import { mkdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { after, before, test } from 'node:test';
import playwright from 'playwright';
import admin from '../../apps/admin-web/messages/tr.json' with { type: 'json' };
import { toLocal } from '../../apps/admin-web/src/core/times.mjs';
import { createSteps } from '../../apps/voter-web/browser/steps.mjs';
import verifier from '../../apps/verifier-web/messages/tr.json' with { type: 'json' };
import voter from '../../apps/voter-web/messages/tr.json' with { type: 'json' };
import { TEXTS } from './page/texts.mjs';
import { Demo } from './run.mjs';
import { serve } from './server.mjs';

const ROOT = resolve(import.meta.dirname, '../..');
const PICTURES = process.env.SCREENSHOTS;
const MINUTE = 60_000;
const m = TEXTS.tr;

let browser;
let demo;
let server;
before(async () => {
  // This computer only: the test chooses no test network, and asking for a wallet would fail it.
  demo = new Demo({ root: ROOT });
  server = await serve({ demo, wallets: () => assert.fail('a local election opens no wallet') });
  browser = await playwright[process.env.BROWSER ?? 'chromium'].launch();
});
after(async () => {
  await browser?.close();
  await demo?.stop();
  server?.close();
});

test('one person sets up, signs and votes in a mock election, with buttons only', { timeout: 60 * MINUTE }, async (t) => {
  const context = await browser.newContext({ locale: 'tr-TR', viewport: { width: 1000, height: 900 } });
  const problems = [];
  context.on('console', (e) => e.type() === 'error' && problems.push(e.text()));
  context.on('weberror', (e) => problems.push(String(e.error())));
  let count = 0;
  const picture = async (page, name) => {
    if (!PICTURES) return;
    mkdirSync(PICTURES, { recursive: true });
    await page.screenshot({ path: join(PICTURES, `demo-${String(++count).padStart(2, '0')}-${name}.png`), fullPage: true });
  };
  /** Follows a link of the demo's page into its new tab. */
  const follow = async (name) => {
    const [tab] = await Promise.all([context.waitForEvent('page'), page.getByRole('link', { name, exact: true }).click()]);
    return tab;
  };

  const page = await context.newPage();
  await page.goto(server.origin);
  await page.getByRole('heading', { name: m.title }).waitFor();
  await picture(page, 'setup');
  await page.getByLabel(m.signing_panel).check();
  await page.getByLabel(m.cheating).check();
  await page.getByRole('button', { name: m.start }).click();
  await page.getByText(m.state_starting).waitFor();
  // The first time, this includes building every program.
  await page.getByText(m.state_waiting).waitFor({ timeout: 30 * MINUTE });
  await picture(page, 'ready');

  // As a voter: registered before there is an election.
  const account = { identity: await page.locator('#identity').textContent(), password: await page.locator('#password').textContent() };
  const app = await follow(m.open_voter);
  const steps = createSteps(() => app, { account: () => account, pin: '28461937' });
  await steps.setUp(voter);

  // As the administration: a new election from the ready-made quick schedule, shortened for a test run
  // (docs/decisions.md, "CI süresi"). Registration closes at a chosen time two to three minutes ahead: the
  // "as soon as possible" start leaves five, time for a person to read the election and sign it. Then 3 minutes
  // of preparation, the 1-minute pause in which the voting root is signed (the wizard's advice: without it the
  // voting opens late) and 2 minutes of voting.
  const panel = await follow(m.open_admin);
  const button = (name) => panel.getByRole('button', { name, exact: true });
  const sign = async (kind) => {
    await button(admin.sign[`open_${kind}`]).click({ timeout: 30 * MINUTE });
    await button(admin.sign[`confirm_${kind}`]).click({ timeout: 10 * MINUTE });
    await panel.getByText(admin.sign[`signed_${kind}`]).waitFor({ timeout: 2 * MINUTE });
    await button(admin.sign.close).click();
  };
  await button(admin.elections.new).click();
  await panel.getByLabel(admin.wizard.name, { exact: true }).fill('Kulüp başkanı');
  const names = panel.getByLabel(admin.wizard.candidate_name, { exact: true });
  await names.nth(0).fill('Ayşe Deneme');
  await names.nth(1).fill('Can Örnek');
  await button(admin.wizard.next).click();
  await button(admin.wizard.next).click();
  await button(admin.wizard.preset_quick).click();
  const cutoff = Math.ceil((Date.now() / 1000 + 2 * 60) / 60) * 60;
  const lengths = { preparation: 3, pause: 1, voting: 2 };
  await panel.getByLabel(admin.wizard.start_at, { exact: true }).check();
  await panel.getByLabel(admin.wizard.start_date, { exact: true }).fill(toLocal(cutoff));
  for (const [part, minutes] of Object.entries(lengths)) {
    await panel.getByLabel(admin.wizard[`length_${part}`], { exact: true }).fill(String(minutes));
  }
  const preparationEnd = cutoff + lengths.preparation * 60;
  const votingEnd = preparationEnd + (lengths.pause + lengths.voting) * 60;
  // How much of a window was left when this voter's step was done, in the test's report: the shortened
  // schedule is kept only while every run leaves about a minute (docs/decisions.md, "CI süresi").
  const left = (step, end) => t.diagnostic(`${step}: ${Math.round(end - Date.now() / 1000)} s before its window closes`);
  await button(admin.wizard.next).click();
  await button(admin.wizard.create).click();
  await sign('election');
  await page.getByText('Kulüp başkanı').waitFor();
  await picture(page, 'published');

  await steps.showElection(voter, 'preparation', { within: 8 * MINUTE });
  await steps.prepare(voter, 2 * MINUTE);
  left('preparation done', preparationEnd);
  await picture(panel, 'preparation');
  // The demo's page calls for the signature without which the voting does not start, and stops when it is there.
  await page.getByText(m.sign_voting_root, { exact: true }).waitFor({ timeout: 10 * MINUTE });
  await picture(page, 'sign');
  await sign('voting-root');
  await page.getByText(m.sign_voting_root, { exact: true }).waitFor({ state: 'hidden' });
  await steps.showElection(voter, 'voting', { within: 5 * MINUTE });
  await steps.castChoice(voter, 1);
  await app.getByText(voter.receipt.counted_title).waitFor({ timeout: 2 * MINUTE });
  left('ballot counted', votingEnd);
  await page.getByText(m.sign_result, { exact: true }).waitFor({ timeout: 30 * MINUTE });
  const [, uploaded, all] = /(\d+)\/(\d+)/.exec(await page.locator('#uploads-text').textContent());
  assert.ok(Number(all) > 0 && uploaded === all, `${uploaded} of ${all} ballots uploaded`);
  await sign('result');
  await steps.showElection(voter, 'final', { within: 10 * MINUTE });
  await steps.button(voter.election.result).click();
  await steps.text(voter.result.signed);
  await picture(app, 'result');

  // What the panel shows afterwards, from the real audit log: this election's steps, in their order.
  await button(admin.app.home).click();
  await panel.getByRole('heading', { name: admin.home.title }).waitFor();
  await button(admin.app.elections).click();
  const open = () => panel.locator('button.card').filter({ hasText: 'Kulüp başkanı' }).click();
  await open();
  const last = admin.audit.phase.replace('{phase}', admin.phase.final);
  await panel.locator('.timeline').getByText(last).waitFor({ timeout: MINUTE });
  const done = await panel.locator('.timeline li > span').allTextContents();
  const expected = ['create_draft', 'publish_election', 'voting_tree_frozen', 'sign_voting_root', 'sign_result'].map((a) => admin.audit[`action_${a}`]);
  assert.deepEqual(done.filter((s) => expected.includes(s)), expected);
  assert.equal(await panel.locator('.timeline .planned').count(), 0);
  // The live view: every step is done, and the notes that the services really wrote tell how it got there.
  await panel.locator('.events').getByText(admin.happened.ethereum_finished, { exact: true }).waitFor({ timeout: MINUTE });
  const shown = await panel.locator('.live > li').evaluateAll((list) => list.map((li) => [li.dataset.step, li.className]));
  assert.deepEqual(shown.filter(([, state]) => state !== 'done'), []);
  assert.ok(shown.some(([step]) => step === 'groups'), 'the count is shown by its groups');
  const events = await panel.locator('.events li > span').allTextContents();
  const uploads = admin.happened.arweave_uploaded_of.replace('{what}', admin.kind['ballot-proof']).replace('{done, number}', all).replace('{total, number}', all);
  for (const text of [uploads, ...['count_started', 'count_finished', 'ethereum_started'].map((note) => admin.happened[note])]) {
    assert.ok(events.includes(text), `the events lack "${text}"`);
  }
  await picture(panel, 'timeline');
  // The signed result as two files.
  await button(admin.election.open_result).click();
  const save = async (name) => {
    const [file] = await Promise.all([panel.waitForEvent('download'), button(name).click()]);
    return readFileSync(await file.path(), 'utf8');
  };
  const signed = JSON.parse(await save(admin.result.download_json));
  const table = (await save(admin.result.download_csv)).trim().split('\r\n').slice(1).map((line) => Number(line.split(';').at(-1)));
  assert.ok(signed.signature.length > 0);
  assert.deepEqual(table, signed.statement.tally);
  assert.ok(table[0] >= 1, 'this voter chose the first candidate');
  // A copy comes with its content and without a date.
  await button('← Kulüp başkanı').click();
  await button(admin.election.copy).click();
  await panel.getByText(admin.wizard.copied.replace('{name}', 'Kulüp başkanı')).waitFor();
  assert.deepEqual([await names.nth(0).inputValue(), await names.nth(1).inputValue()], ['Ayşe Deneme', 'Can Örnek']);
  await button(admin.wizard.next).click();
  await button(admin.wizard.next).click();
  assert.equal(await panel.getByLabel(admin.wizard.start_date).inputValue(), '');

  // devtool's end checks, on the page: the cheating voters were refused, and this voter's ballot is listed.
  await page.getByText(m.state_finished).waitFor({ timeout: 15 * MINUTE });
  assert.equal(await page.locator('#checks .wrong').count(), 0);
  assert.ok((await page.locator('#checks .ok').count()) >= 10);
  await picture(page, 'finished');

  // The verifier page: the demo's button opens the announced election, the voter's link their own ballot.
  // It reads only Anvil and ArLocal.
  const check = await follow(m.open_verifier);
  await check.getByText(verifier.summary.valid, { exact: true }).waitFor({ timeout: 5 * MINUTE });
  await picture(check, 'verifier');
  const [mine] = await Promise.all([context.waitForEvent('page'), app.getByRole('link', { name: voter.receipt.verify }).click()]);
  await mine.getByText(verifier.summary.valid, { exact: true }).waitFor({ timeout: 5 * MINUTE });
  await mine.getByText(/^Oyunuz sayılan oylar listesinde: /).waitFor();
  assert.equal(new URL(mine.url()).hash, '');
  await page.getByRole('button', { name: m.stop }).click();
  await page.getByRole('button', { name: m.start }).waitFor({ timeout: MINUTE });
  assert.equal(demo.busy, false);
  // The failed request is the password that setUp() types wrongly first.
  assert.deepEqual(problems.filter((p) => !/401/.test(p)), []);
});
