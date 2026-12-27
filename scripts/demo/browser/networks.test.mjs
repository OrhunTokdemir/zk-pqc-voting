// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The demo's page in a real browser, for the live networks: a local choice opens no wallet; a live network shows the
// wallets' addresses and balances; nothing is confirmed without a click on yes; Arweave's main network locks what it
// leaves no choice about and warns before the start, at the question and at an early stop. The wallets are made up and the runner
// is a few lines of bash with the real questions of scripts/lib/confirm.sh: no network and no .env is touched.
// BROWSER=firefox picks another browser; SCREENSHOTS=<folder> keeps pictures.

import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { after, before, test } from 'node:test';
import playwright from 'playwright';
import { TEXTS } from '../page/texts.mjs';
import { Demo } from '../run.mjs';
import { serve } from '../server.mjs';
import { checkThemeSwitch } from '../../../apps/voter-web/browser/theme.mjs';

const ROOT = resolve(import.meta.dirname, '../../..');
const m = TEXTS.tr;
const RUNNER = `
set -euo pipefail
source scripts/lib/confirm.sh
echo 'e2e: step build'
echo '   Compiling zk-pqc-voting-chain v0.1.0' >&2
sleep 3
echo 'e2e: step estimate'
confirm_page sepolia sepolia '{"costWei":"193956270","stepWei":"100000000000000000"}' || exit 1
confirm_page paid turbo-dev '{"bytes":7240000,"credits":"0.0825","sol":"0.0041","limitCredits":"0.1238"}' || exit 1
echo 'e2e: the mock election runs'
sleep 60
`;
const SEPOLIA = { address: '0x00000000000000000000000000000000000000aa', eth: '1.2345678' };
const SOLANA = { address: '11111111111111111111111111111111', sol: '4.5', turboWinc: '2500000000000', freeBytes: 95_000_000 };

let browser;
let page;
let demo;
let server;
let wallets;
const asked = [];
const problems = [];
before(async () => {
  const start = (command, args, options) => {
    // The panel is not part of this test.
    if (!command.endsWith('scripts/e2e')) return spawn('sleep', ['60'], options);
    return spawn('bash', ['--norc', '-c', RUNNER], options);
  };
  demo = new Demo({ root: ROOT, start, origins: () => ({ voting: 'http://127.0.0.1:9', voter: 'http://127.0.0.1:9', verifier: 'http://127.0.0.1:9' }) });
  server = await serve({
    demo,
    wallets: async (choice) => {
      asked.push(choice);
      return {
        ...(choice.ethereum === 'sepolia' && { sepolia: wallets.sepolia }),
        ...(choice.arweave === 'turbo-dev' && { solana: wallets.solana }),
        ...(choice.arweave === 'arweave-mainnet' && { permanent: wallets.permanent }),
      };
    },
  });
  browser = await playwright[process.env.BROWSER ?? 'chromium'].launch();
  const context = await browser.newContext({ locale: 'tr-TR', viewport: { width: 1000, height: 900 } });
  page = await context.newPage();
  // Firefox reports the icon it asks for by itself, which the page does not have and its policy refuses.
  page.on('console', (e) => e.type() === 'error' && !e.text().includes('/favicon.ico') && problems.push(e.text()));
  page.on('pageerror', (e) => problems.push(String(e)));
  await page.goto(server.origin);
});
after(async () => {
  await browser?.close();
  await demo?.stop();
  server?.close();
});

const picture = async (name) => {
  if (!process.env.SCREENSHOTS) return;
  mkdirSync(process.env.SCREENSHOTS, { recursive: true });
  await page.screenshot({ path: join(process.env.SCREENSHOTS, `demo-${name}.png`), fullPage: true });
};
const button = (name) => page.getByRole('button', { name, exact: true });

test('a local election asks for no wallet; a test network shows addresses and balances', async () => {
  wallets = { sepolia: SEPOLIA, solana: null };
  await button(m.start).waitFor();
  await picture('start');
  await page.getByLabel(m.signing_panel).check();
  await page.getByLabel(m.profile_babybear8).check();
  await page.getByText(m.banner, { exact: true }).waitFor();
  assert.deepEqual(asked, []);
  assert.equal(await page.locator('#wallets').isVisible(), false);

  // BabyBear⁸ has no aggregate proof, and the choice says so.
  await page.getByLabel(m.network_ethereum_wide).check();
  await page.getByText(m.banner_live, { exact: true }).waitFor();
  await page.getByText(SEPOLIA.address).waitFor();
  await page.getByText('1,234567 SepoliaETH').waitFor();
  assert.deepEqual(asked.splice(0), [{ ethereum: 'sepolia', arweave: 'local' }]);
  assert.equal(await button(m.start).isEnabled(), true);

  // Without a usable wallet the election cannot start.
  await page.getByLabel(m.network_arweave).check();
  await page.locator('#wallets').getByText(m.wallet_missing).waitFor();
  assert.equal(await button(m.start).isDisabled(), true);
  wallets.solana = SOLANA;
  await button(m.wallets_again).click();
  await page.getByText(`2,5 ${m.credits}`).waitFor();
  await page.getByText('4,5 devnet SOL').waitFor();
  await page.getByText(`${m.free}: 95 MB`).waitFor();
  await page.getByLabel(m.profile_babybear4).check();
  await page.getByLabel(m.network_ethereum, { exact: true }).waitFor();
  assert.equal(await button(m.start).isEnabled(), true);
  await picture('networks');
});

test('the language and the theme are chosen in the top bar', async () => {
  // A page of its own: the other tests go on with the one they share.
  const own = await browser.newPage({ locale: 'tr-TR' });
  own.on('pageerror', (e) => problems.push(String(e)));
  await own.goto(server.origin);
  await checkThemeSwitch(own, m.dark_theme);
  await own.getByRole('banner').getByRole('button', { name: 'English', exact: true }).click();
  await own.getByRole('switch', { name: TEXTS.en.dark_theme, exact: true }).waitFor();
  await own.context().close();
  assert.deepEqual(problems, []);
});

test('only a yes confirms, each question for itself, and a no ends the run', async () => {
  await button(m.start).click();
  const form = page.locator('#question');
  // A long step shows that it is working: which one, for how long, and the programs' last line.
  await page.locator('#steps .running', { hasText: m.step_build }).waitFor();
  await page.getByText('Compiling zk-pqc-voting-chain v0.1.0').waitFor();
  assert.equal(await page.locator('#steps li').count(), 5);
  assert.equal(await page.locator('#permanent').isVisible(), false);
  await picture('progress');
  await form.getByText(m.question_sepolia, { exact: true }).waitFor();
  await form.getByText('<0,000001 SepoliaETH').waitFor();
  await form.getByText(SEPOLIA.address).waitFor();
  await form.getByText(/^Kalan süre (10:00|9:\d\d)\./).waitFor();
  await picture('question');
  await form.getByText(m.question_accept, { exact: true }).waitFor();
  assert.equal(demo.question.kind, 'sepolia', 'nothing is confirmed by itself');
  await button(m.question_allow).click();

  await form.getByText(m.question_paid, { exact: true }).waitFor();
  assert.equal(demo.question.kind, 'paid', 'the first yes does not answer the second question');
  await form.getByText(/make turbo-dev-topup SOL=0\.005/).waitFor();
  await picture('paid');
  await button(m.question_decline).click();
  await page.getByText(m.state_declined).waitFor();
  assert.equal(demo.busy, false);
  assert.equal(await form.isVisible(), false);
  await button(m.stop).click();
  await button(m.start).waitFor();
  assert.deepEqual(problems, []);
});

test('when turbo-dev does not work the page says so in a sentence, without program output', async () => {
  const view = demo.view;
  const ended = {
    state: 'failed', signing: 'automatic', panel: false, voter: null, checks: [], lines: ['arweave-writer: turbo-dev is out of order'], refused: null,
    networks: { ethereum: 'local', arweave: 'turbo-dev' }, progress: null, question: null, declined: null, outage: true, atLimit: false, uploads: null,
    joined: null, elections: [], signature: null,
  };
  demo.view = async () => ended;
  try {
    await page.getByText(m.state_outage, { exact: true }).waitFor();
    assert.equal(await page.locator('#lines').isVisible(), false);
    await picture('outage');
  } finally {
    demo.view = view;
  }
  await button(m.start).waitFor();
  assert.deepEqual(problems, []);
});

test('Arweave\'s main network: what it fixes is locked, the account decides how many voters, and the warnings are shown', async () => {
  const account = { address: SOLANA.address, freeBytes: 3_100_000, voters: 11, noCredits: true };
  wallets = { sepolia: SEPOLIA, solana: SOLANA, permanent: { ...account, freeBytes: 900_000, voters: 0 } };
  await page.reload();
  await button(m.start).waitFor();
  // Whatever was chosen before gives way, and comes back afterwards.
  await page.getByLabel(m.signing_panel).check();
  await page.getByLabel(m.network_permanent).check();
  await page.getByText(m.banner_live_permanent, { exact: true }).waitFor();
  await page.getByText(m.permanent, { exact: true }).waitFor();
  assert.deepEqual(asked.splice(0).at(-1), { ethereum: 'sepolia', arweave: 'arweave-mainnet' });
  const box = (label) => page.getByLabel(label, { exact: true });
  assert.deepEqual([await box(m.signing_automatic).isChecked(), await box(m.signing_panel).isDisabled(), await box(m.profile_babybear8).isDisabled()], [true, true, true]);
  assert.deepEqual([await box(m.network_ethereum).isChecked(), await box(m.network_ethereum).isDisabled()], [true, true]);

  // An account without room, or with credits that could be spent, does not start.
  await page.getByText(m.no_room).waitFor();
  assert.equal(await button(m.start).isDisabled(), true);
  wallets.permanent = { ...account, noCredits: false };
  await button(m.wallets_again).click();
  await page.getByText(m.has_credits).waitFor();
  assert.equal(await button(m.start).isDisabled(), true);
  wallets.permanent = account;
  await button(m.wallets_again).click();
  await page.getByText(m.room.replace('{most}', 11)).waitFor();
  assert.equal(await button(m.start).isEnabled(), true);
  await picture('permanent');
  // One more than fits: the browser itself refuses the form.
  await page.locator('#voters').fill('12');
  await button(m.start).click();
  assert.equal(demo.busy, false);
  assert.equal(await page.locator('#voters').evaluate((field) => field.validity.rangeOverflow), true);

  await page.getByLabel(m.network_local).check();
  assert.deepEqual([await box(m.network_ethereum).isChecked(), await box(m.network_ethereum).isDisabled(), await box(m.signing_panel).isDisabled()], [false, false, false]);
  await page.getByText(m.banner, { exact: true }).waitFor();

  // The question has its own words and button; an early stop asks once more.
  const view = demo.view;
  const stop = demo.stop;
  const answers = [];
  const now = {
    state: 'starting', signing: 'automatic', panel: false, voter: null, checks: [], lines: [], refused: null, networks: { ethereum: 'sepolia', arweave: 'arweave-mainnet' },
    progress: null, declined: null, outage: false, partial: false, kept: null, atLimit: false, uploads: null, joined: null, elections: [], signature: null,
    question: { id: 2, kind: 'arweave-mainnet', word: 'arweave-mainnet', until: Date.now() + 600_000, shown: { bytes: 2_725_000, freeBytes: 10_485_760 } },
  };
  let stopped = 0;
  const answer = demo.answer;
  Object.assign(demo, { view: async () => now, stop: async () => { stopped += 1; }, answer: (a) => { answers.push(a); now.question = null; } });
  try {
    const form = page.locator('#question');
    await form.getByText(m['question_arweave-mainnet'], { exact: true }).waitFor();
    await form.getByText(/yaklaşık 2,7 MB yüklenir; kalan ücretsiz hakkınız 10,5 MB/).waitFor();
    await picture('permanent-question');
    await button(m.question_allow_permanent).click();
    await form.waitFor({ state: 'hidden' });
    assert.deepEqual(answers, [{ id: 2, word: 'arweave-mainnet' }]);

    now.state = 'running';
    await page.getByText(m.state_preparing_voters).waitFor();
    const said = [];
    page.once('dialog', async (dialog) => { said.push(dialog.message()); await dialog.dismiss(); });
    await button(m.stop).click();
    assert.deepEqual([said, stopped], [[m.stop_permanent], 0]);

    Object.assign(now, { state: 'failed', partial: true, lines: ['e2e: arweave-writer exited'] });
    await page.getByText(m.partial, { exact: true }).waitFor();
    const id = '0c'.repeat(28);
    Object.assign(now, { state: 'finished', partial: false, kept: { id, folder: 'reports/2026-12-24-arweave-mainnet-0c0c0c0c' } });
    await page.getByText(id).waitFor();
    await page.getByText(m.verifier_text_live_permanent, { exact: true }).waitFor();
    assert.equal(await page.getByText(m.partial, { exact: true }).isVisible(), false);
    await picture('permanent-finished');
  } finally {
    Object.assign(demo, { view, stop, answer });
  }
  await button(m.start).waitFor();
  assert.deepEqual(problems, []);
});

test('the page calls for the signature an election waits for, and counts the uploads', async () => {
  const view = demo.view;
  const at = Math.floor(Date.now() / 1000);
  const schedule = { registration_cutoff: at - 600, preparation_end: at - 5, voting_start: at + 120, voting_end: at + 420 };
  const now = {
    state: 'running', signing: 'panel', panel: true, voter: null, checks: [], lines: [], refused: null, networks: { ethereum: 'sepolia', arweave: 'turbo-dev' },
    progress: null, question: null, declined: null, outage: false, atLimit: false, uploads: null, joined: null,
    elections: [{ id: 'ab', name: 'Kulüp başkanı', wide: false, phase: 'preparation', schedule }],
    signature: { kind: 'voting_root', name: 'Kulüp başkanı', start: schedule.voting_start },
  };
  demo.view = async () => now;
  try {
    const call = page.getByRole('alert').filter({ hasText: m.sign_voting_root });
    await call.getByRole('link', { name: m.sign_open, exact: true }).waitFor();
    await call.getByText(/Siz imzalamadan oylama başlamaz/).waitFor();
    await picture('sign-root');
    // Late: the page says that the voting gets shorter.
    now.signature.start = at - 1;
    await call.getByText(/imzanızı bekliyor/).waitFor();

    Object.assign(now, { signature: null, uploads: { done: 37, total: 44, silent: true }, joined: 'Kulüp başkanı' });
    now.elections[0].phase = 'counting';
    await page.getByText(m.uploads.replace('{done}', 37).replace('{total}', 44)).waitFor();
    await page.getByText(m.uploads_silent).waitFor();
    await page.getByText(m.joined.replace('{name}', 'Kulüp başkanı')).waitFor();
    assert.equal(await page.locator('#uploads-bar').evaluate((bar) => bar.position), 37 / 44);
    assert.equal(await call.isVisible(), false);
    await picture('uploads');
    now.uploads.silent = false;
    await page.getByText(m.uploads_silent).waitFor({ state: 'hidden' });
    assert.deepEqual(problems, []);
  } finally {
    demo.view = view;
  }
});
