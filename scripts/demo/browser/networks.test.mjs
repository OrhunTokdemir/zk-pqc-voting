// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The demo's page in a real browser, for the test networks: a local choice opens no wallet; a test network shows the
// wallets' addresses and balances; nothing is confirmed without the typed word. The wallets are made up and the runner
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
      return { ...(choice.ethereum === 'sepolia' && { sepolia: wallets.sepolia }), ...(choice.arweave === 'turbo-dev' && { solana: wallets.solana }) };
    },
  });
  browser = await playwright[process.env.BROWSER ?? 'chromium'].launch();
  const context = await browser.newContext({ locale: 'tr-TR', viewport: { width: 1000, height: 900 } });
  page = await context.newPage();
  page.on('console', (e) => e.type() === 'error' && problems.push(e.text()));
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

test('only the typed word confirms, and a no ends the run', async () => {
  await button(m.start).click();
  const form = page.locator('#question');
  // A long step shows that it is working: which one, for how long, and the programs' last line.
  await page.locator('#steps .running', { hasText: m.step_build }).waitFor();
  await page.getByText('Compiling zk-pqc-voting-chain v0.1.0').waitFor();
  assert.equal(await page.locator('#steps li').count(), 4);
  await picture('progress');
  await form.getByText(m.question_sepolia, { exact: true }).waitFor();
  await form.getByText('<0,000001 SepoliaETH').waitFor();
  await form.getByText(SEPOLIA.address).waitFor();
  await form.getByText(/^Kalan süre (10:00|9:\d\d)\./).waitFor();
  await picture('question');
  const word = page.locator('#word');
  for (const wrong of ['', 'Sepolia', 'turbo-dev']) {
    await word.fill(wrong);
    assert.equal(await button(m.question_allow).isDisabled(), true, wrong);
  }
  await word.fill('sepolia');
  // The two-second refresh keeps what was typed.
  await page.waitForTimeout(2_500);
  assert.equal(await word.inputValue(), 'sepolia');
  await button(m.question_allow).click();

  await form.getByText(m.question_paid, { exact: true }).waitFor();
  assert.equal(await word.inputValue(), '', 'every question needs its own word');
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
