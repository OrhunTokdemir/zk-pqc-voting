// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The setup page in a real browser (task.md Faz 13, acceptance: "no answer in the browser's network tab holds a
// secret"). Secrets generated here are typed into the page and a JWK file is imported, against a temporary copy
// of the repository; every answer the browser receives is recorded and searched for them. Also: the inputs are
// emptied after saving, autocomplete is off, the page has no console error, another tab without the link gets
// nothing. BROWSER=firefox picks another browser.

import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { ed25519 } from '@noble/curves/ed25519.js';
import { base58, base64url } from '@scure/base';
import playwright from 'playwright';
import { ethAddress } from '../../../scripts/doctor.mjs';
import { assertNoLeak, NO_CI, tempRoot } from '../../../scripts/test/helpers.mjs';
import { MESSAGES } from '../public/messages.js';
import { checkThemeSwitch } from '../../voter-web/browser/theme.mjs';
import { createSetupServer } from '../src/server.mjs';

const tr = MESSAGES.tr;
const b64u = (n) => base64url.encode(randomBytes(n)).replace(/=+$/, '');
const seed = randomBytes(32);
const jwk = { kty: 'RSA', n: b64u(512), e: 'AQAB', d: b64u(512), p: b64u(256), q: b64u(256), dp: b64u(256), dq: b64u(256), qi: b64u(256) };
const SECRETS = {
  sepolia: `0x${randomBytes(32).toString('hex')}`,
  solana: base58.encode(new Uint8Array([...seed, ...ed25519.getPublicKey(seed)])),
  rpc: `https://sepolia.example.invalid/v2/${randomBytes(16).toString('hex')}`,
  etherscan: randomBytes(17).toString('hex').toUpperCase(),
  ...Object.fromEntries(['n', 'd', 'p', 'q', 'dp', 'dq', 'qi'].map((f) => [`jwk.${f}`, jwk[f]])),
};

let r, ui, origin, link, browser, context, page;
const answers = []; // every answer body the browser got
const problems = [];

before(async () => {
  r = tempRoot();
  writeFileSync(join(r.dir, 'wallet.json'), JSON.stringify(jwk), { mode: 0o600 });
  // No network: the balances are answered by a fake that knows nothing.
  const fetchImpl = async () => new Response('{}', { status: 503 });
  ui = createSetupServer({ root: r.dir, env: NO_CI, port: 0, fetchImpl });
  ({ origin, link } = await ui.listen());
  browser = await playwright[process.env.BROWSER ?? 'chromium'].launch();
  context = await browser.newContext({ locale: 'tr-TR' });
  page = await context.newPage();
  page.on('response', async (res) => answers.push(`${res.url()}\n${JSON.stringify(await res.allHeaders())}\n${await res.text().catch(() => '')}`));
  page.on('console', (m) => m.type() === 'error' && !/status of 40[139]|status: 40[139]/.test(m.text()) && problems.push(m.text()));
  page.on('pageerror', (e) => problems.push(String(e)));
});
after(async () => {
  await browser?.close();
  await ui?.close();
  r?.cleanup();
});

const section = (id) => page.locator(`#group-${id}`);
/** The row of a field, by its config key. */
const row = (key) => page.locator('.field', { hasText: key });

async function typeAndSave(key, value) {
  const input = row(key).locator('input[type=password]');
  assert.equal(await input.getAttribute('autocomplete'), 'off');
  await input.fill(value);
  await row(key).getByRole('button', { name: tr.save, exact: true }).click();
  await row(key).locator('.notice.good').waitFor(); // next to the field, not at the top of the page
  assert.equal(await row(key).locator('input[type=password]').inputValue(), '', 'emptied after saving');
}

test('the link opens the page once; the fragment leaves the address bar', async () => {
  await page.goto(link);
  await section('ethereum').waitFor();
  assert.equal(new URL(page.url()).hash, '');
  // Another tab of another profile, without the link: no session, nothing shown.
  const other = await (await browser.newContext()).newPage();
  await other.goto(`${origin}/`);
  await other.getByText(MESSAGES.en.need_link).or(other.getByText(tr.need_link)).waitFor();
  assert.equal(await other.locator('#group-ethereum').count(), 0);
  await other.context().close();
});

test('the theme follows the device until the switch at the top is pressed', async () => {
  const own = await browser.newPage({ locale: 'tr-TR' });
  await own.goto(origin);
  await checkThemeSwitch(own, tr.dark_theme);
  await own.context().close();
});

test('a mistake is named while the person types, and nothing is sent', async () => {
  const input = row('SEPOLIA_PRIVATE_KEY_FILE').locator('input[type=password]');
  const hint = row('SEPOLIA_PRIVATE_KEY_FILE').locator('.hint');
  const save = row('SEPOLIA_PRIVATE_KEY_FILE').getByRole('button', { name: tr.save, exact: true });
  const sent = [];
  const listen = (q) => q.method() === 'POST' && sent.push(q.url());
  page.on('request', listen);
  await save.click();
  assert.equal(await hint.textContent(), tr.key_errors.empty);
  await input.fill(`0x${randomBytes(20).toString('hex')}`);
  assert.equal(await hint.textContent(), tr.key_errors.address);
  await save.click();
  // The recovery words do not even stay in the field.
  await input.fill(Array.from({ length: 12 }, () => 'river').join(' '));
  assert.equal(await hint.textContent(), tr.key_errors.phrase);
  assert.equal(await input.inputValue(), '');
  // The key as MetaMask copies it, without 0x.
  await input.fill(SECRETS.sepolia.slice(2));
  assert.equal(await hint.textContent(), tr.key_ok);
  await input.fill('');
  assert.deepEqual(sent, []);
  page.off('request', listen);
  await page.locator('#guide-SEPOLIA_PRIVATE_KEY_FILE > summary').click();
  assert.equal(await page.locator('#guide-SEPOLIA_PRIVATE_KEY_FILE li').count(), tr.guides.SEPOLIA_PRIVATE_KEY_FILE.steps.length);
});

test('secrets typed and imported on the page are never in any answer', async () => {
  await typeAndSave('SEPOLIA_PRIVATE_KEY_FILE', SECRETS.sepolia);
  // The derived public address is shown instead.
  await row('SEPOLIA_PRIVATE_KEY_FILE').getByText(ethAddress(SECRETS.sepolia).value).waitFor();
  // The optional settings are folded; the part stays open after a save.
  await page.locator('#more-ethereum > summary').click();
  await typeAndSave('SEPOLIA_RPC_URL', SECRETS.rpc);
  await typeAndSave('ETHERSCAN_API_KEY', SECRETS.etherscan);
  await typeAndSave('SOLANA_PRIVATE_KEY_FILE', SECRETS.solana);
  await page.getByRole('tab', { name: tr.tabs.mainnet }).click();
  await row('ARWEAVE_JWK_FILE').locator('input[type=file]').setInputFiles(join(r.dir, 'wallet.json'));
  await row('ARWEAVE_JWK_FILE').locator('.notice.good').waitFor();
  // A reload reads everything again: still no secret. The page comes back on the same tab.
  await page.reload();
  await section('arweave').waitFor();
  await page.getByRole('tab', { name: tr.tabs.test }).click();
  await section('ethereum').waitFor();
  await page.locator('#balances').waitFor();

  assert.ok(answers.length > 10, `${answers.length} answers recorded`);
  assertNoLeak(answers.join('\n'), SECRETS);
  // The page itself does not hold them either (the inputs were emptied).
  assertNoLeak(await page.content(), SECRETS);
  // They did reach this computer's files.
  const env = readFileSync(join(r.dir, '.env'), 'utf8');
  assert.match(env, /^SEPOLIA_PRIVATE_KEY_FILE=secrets\/wallets\/sepolia-private-key$/m);
  assert.equal(readFileSync(join(r.dir, 'secrets/wallets/sepolia-private-key'), 'utf8').trim(), SECRETS.sepolia);
  assert.deepEqual(problems, []);
});

test('the test networks: one button, then the commands to run', async () => {
  const open = (id) => page.locator(id).evaluate((d) => d.open);
  // The wallets are there: their steps are folded, the networks are the step that is open.
  assert.deepEqual([await open('#group-ethereum'), await open('#group-solana'), await open('#step-networks'), await open('#step-run')], [false, false, true, false]);
  assert.equal(await page.locator('#step-run pre').count(), 0, 'no command before the networks are chosen');
  await page.locator('#step-networks').getByRole('button', { name: tr.use_test }).click();
  await page.getByText(tr.networks_saved.test).waitFor();
  assert.equal(await page.locator('#panel-test .step > summary .badge.set').count(), 3);
  assert.equal(await page.locator('#step-run pre').textContent(), tr.commands.join('\n'));
  assert.deepEqual([await open('#step-networks'), await open('#step-run')], [false, true]);
  assert.match(readFileSync(join(r.dir, '.env'), 'utf8'), /^ETH_PROFILE=sepolia$/m);
});

test('tabs: one part at a time, also with the arrow keys', async () => {
  const shown = async () => (await page.locator('[role=tabpanel]:visible').evaluateAll((all) => all.map((p) => p.id))).join();
  assert.equal(await shown(), 'panel-test');
  await page.getByRole('tab', { name: tr.tabs.test }).press('ArrowRight');
  assert.equal(await shown(), 'panel-mainnet');
  await page.locator('[role=tab]:focus').press('ArrowRight');
  assert.equal(await shown(), 'panel-dev');
  await section('mldsa').waitFor();
  await page.locator('[role=tab]:focus').press('ArrowRight');
  assert.equal(await shown(), 'panel-test');
  // A finished step opens again with a click, for the tests below and for a person who wants to change it.
  for (const id of ['ethereum', 'solana']) await page.locator(`#group-${id} > summary`).click();
  await row('SOLANA_PRIVATE_KEY_FILE').locator('input[type=password]').waitFor();
});

test('the balances arriving do not empty a field someone is typing in', async () => {
  const input = row('SOLANA_PRIVATE_KEY_FILE').locator('input[type=password]');
  await input.fill('half-typed');
  const answered = page.waitForResponse((a) => a.url().endsWith('/api/balances'));
  await page.locator('#balances').getByRole('button', { name: tr.refresh }).click();
  await answered;
  await page.waitForTimeout(200);
  assert.equal(await input.inputValue(), 'half-typed');
  await input.fill('');
});

test('replacing a set wallet asks first; saying no sends nothing', async () => {
  let asked = 0;
  page.once('dialog', (d) => { asked += 1; d.dismiss(); });
  const before = answers.length;
  await row('SEPOLIA_PRIVATE_KEY_FILE').locator('input[type=password]').fill(`0x${randomBytes(32).toString('hex')}`);
  await row('SEPOLIA_PRIVATE_KEY_FILE').getByRole('button', { name: tr.replace, exact: true }).click();
  await page.waitForTimeout(200);
  assert.equal(asked, 1);
  assert.ok(answers.slice(before).every((a) => !a.includes('/api/save')), 'nothing was saved');
  assert.equal(await row('SEPOLIA_PRIVATE_KEY_FILE').locator('input[type=password]').inputValue(), '');
});
