// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The voter application's screens in a real browser, as a voter uses them: the built static files under
// their Content-Security-Policy, against the in-memory test services. What the core sends and stores is
// checked in core.test.mjs; here, that a voter can get through every step and sees the warnings.
//
// SCREENSHOTS=<folder> also saves a picture of each screen.

import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { after, before, beforeEach, test } from 'node:test';
import playwright from 'playwright';
import { serveApp, startServices } from './site.mjs';
import tr from '../messages/tr.json' with { type: 'json' };
import en from '../messages/en.json' with { type: 'json' };

const PIN = '28461937';
const VERIFIER = 'https://verifier.example';
const PICTURES = process.env.SCREENSHOTS;

let services, site, browser, context, page, problems;
let pictures = 0;

before(async () => {
  services = await startServices();
  const { adminKey, edevletKey } = services;
  site = await serveApp({
    v: 1, environment: 'dev', adminKey, edevletKey, services: services.services, maxDelayMs: 20, verifier: VERIFIER,
  });
  browser = await playwright[process.env.BROWSER ?? 'chromium'].launch();
  if (PICTURES) mkdirSync(PICTURES, { recursive: true });
});
after(async () => {
  await browser?.close();
  site?.close();
  services?.close();
});

async function open(locale) {
  await context?.close();
  context = await browser.newContext({ locale, viewport: { width: 900, height: 900 } });
  page = await context.newPage();
  // Anything the policy blocked, and any error of the page, fails the test that caused it.
  problems = [];
  page.on('console', (m) => m.type() === 'error' && problems.push(m.text()));
  page.on('pageerror', (e) => problems.push(String(e)));
  await page.goto(site.origin);
}
beforeEach(async () => {
  await services.reset();
  await open('tr-TR');
});

const button = (name) => page.getByRole('button', { name, exact: true });
const heading = (name) => page.getByRole('heading', { name, exact: true, level: 1 }).waitFor();
const text = (value) => page.getByText(value).first().waitFor();
async function picture(name) {
  if (PICTURES) await page.screenshot({ path: join(PICTURES, `${String(++pictures).padStart(2, '0')}-${name}.png`), fullPage: true });
}

/** From the first screen to a registered device. Returns the 24 words. */
async function setUp(m = tr) {
  await heading(m.setup.welcome);
  await picture('welcome');
  await button(m.setup.create).click();
  await heading(m.setup.words);
  const words = await page.locator('.words li').allTextContents();
  assert.equal(words.length, 24);
  await picture('words');
  await button(m.setup.wrote_down).click();
  await heading(m.setup.check);
  // A wrong word is refused, then the right ones pass.
  const fields = page.locator('main input');
  const asked = await fields.evaluateAll((all) => all.map((f) => Number(f.name.slice('word-'.length))));
  assert.equal(new Set(asked).size, 3);
  for (let i = 0; i < asked.length; i++) await fields.nth(i).fill('wrong');
  await button(m.setup.check_submit).click();
  await text(m.errors.words_differ);
  for (let i = 0; i < asked.length; i++) await fields.nth(i).fill(words[asked[i]]);
  await button(m.setup.check_submit).click();
  await heading(m.setup.pin);
  await setPin(m, '12345678');
  await text(m.errors.pin_too_simple);
  await picture('pin');
  await setPin(m, PIN);
  await heading(m.elections.title);
  await text(m.elections.not_registered);
  await button(m.elections.register).click();
  await heading(m.register.title);
  await picture('register');
  await page.getByLabel(m.register.identity).fill(services.identity);
  await page.getByLabel(m.register.password).fill('not-the-password');
  await button(m.register.submit).click();
  await text(m.errors.server_unauthorized);
  await page.getByLabel(m.register.password).fill(services.password);
  await button(m.register.submit).click();
  await heading(m.register.confirm);
  await picture('fingerprint');
  await button(m.register.confirm_submit).click();
  await heading(m.elections.title);
  return words;
}
async function setPin(m, pin) {
  await page.getByLabel(m.pin.new, { exact: true }).fill(pin);
  await page.getByLabel(m.pin.again, { exact: true }).fill(pin);
  await button(m.setup.pin_submit).click();
}

/** Moves the election on and shows it: the list is asked again, then its only card is opened. */
async function openIn(phase, m = tr) {
  await services.set({ phase });
  if (await button(`← ${m.election.back}`).isVisible()) await button(`← ${m.election.back}`).click();
  await heading(m.elections.title);
  await button(m.elections.refresh).click();
  await page.locator('.card', { hasText: m.phase[phase] }).click();
  await button(`← ${m.election.back}`).waitFor();
}
async function prepare(m = tr) {
  await openIn('preparation', m);
  await button(m.election.prepare).click();
  await text(m.election.prepared);
}
async function castFirstChoice(m = tr) {
  await page.getByRole('radio').first().check();
  await picture('choose');
  await button(m.election.review).click();
  await text(m.election.confirm_warning);
  await picture('confirm');
  await button(m.election.send).click();
}

for (const [locale, m] of [['tr-TR', tr], ['en-GB', en]]) {
  test(`a voter goes from the first screen to the result (${locale})`, async () => {
    await open(locale);
    await setUp(m);
    await page.locator('.card').waitFor();
    await picture('elections');
    await prepare(m);
    await picture('prepared');
    await openIn('voting', m);
    await castFirstChoice(m);
    await text(m.receipt.counted_title);
    await picture('receipt');
    const nullifier = await page.locator('.receipt code').first().textContent();
    const download = page.waitForEvent('download');
    await button(m.receipt.download).click();
    assert.equal((await download).suggestedFilename(), 'receipt.json');

    await openIn('counting', m);
    await openIn('final', m);
    await text(m.receipt.check_now);
    const link = page.getByRole('link', { name: m.receipt.verify });
    assert.equal(await link.getAttribute('href'), `${VERIFIER}/verify#e=${services.election}&n=${nullifier}`);
    await button(m.election.result).click();
    await heading(m.result.title);
    await text(m.result.signed);
    assert.equal(await page.locator('tbody tr').count(), 3);
    await page.getByText(m.result.contracts).click();
    await picture('result');

    // The address never changed, so neither the site nor the browser's history knows the election.
    assert.equal(page.url(), `${site.origin}/`);
    await page.goBack();
    await text(m.receipt.title);
    assert.equal(await page.locator('html').getAttribute('lang'), locale.slice(0, 2));
    // The refused password is the one failed request of this path.
    assert.deepEqual(problems.filter((p) => !/401/.test(p)), []);
  });
}

test('locking hides everything; the PIN brings it back; the words show again for the PIN', async () => {
  const words = await setUp();
  await button(tr.app.settings).click();
  await page.getByLabel(tr.settings.current_pin, { exact: true }).last().fill(PIN);
  await button(tr.settings.show_words).click();
  await page.locator('.words').waitFor();
  assert.deepEqual(await page.locator('.words li').allTextContents(), words);
  await button(tr.app.lock).click();
  await heading(tr.unlock.title);
  assert.equal(await page.locator('.words').count(), 0);
  const unlock = async (pin) => {
    await page.getByLabel(tr.unlock.pin, { exact: true }).fill(pin);
    await button(tr.unlock.submit).click();
  };
  await unlock(PIN);
  await heading(tr.elections.title);
  assert.equal(await page.locator('.words').count(), 0);
  await button(tr.app.lock).click();
  await heading(tr.unlock.title);
  for (let i = 0; i < 5; i++) {
    await unlock(`0000000${i}x`);
    await text(tr.errors.wrong_pin);
    await page.waitForFunction(() => !document.querySelector('form button').disabled);
  }
  await page.locator('.notice.warning').waitFor();
  await picture('pin-wait');
});

test('a restored device finds the ballot that the first one cast', async () => {
  const words = await setUp();
  await prepare();
  await openIn('voting');
  await castFirstChoice();
  await text(tr.receipt.counted_title);

  await open('tr-TR');
  await button(tr.setup.have_words).click();
  await page.getByLabel(tr.setup.restore_label).fill(words.slice(0, 23).join(' '));
  await button(tr.setup.restore_submit).click();
  await text(tr.errors.phrase_length);
  await page.getByLabel(tr.setup.restore_label).fill(words.join(' '));
  await button(tr.setup.restore_submit).click();
  await setPin(tr, PIN);
  await openIn('counting');
  await button(tr.election.find).click();
  await text(tr.receipt.found_title);
  await picture('found-ballot');
});

test('another ballot with this N_e, a changed language, a second tab', async () => {
  await setUp();
  await prepare();
  await services.set({ faults: ['RivalBallot'] });
  await openIn('voting');
  await castFirstChoice();
  await text(tr.receipt.other_title);
  await picture('other-ballot');
  await button('English').click();
  await text(en.receipt.other_title);
  await text(en.app.unaudited);

  const second = await context.newPage();
  await second.goto(site.origin);
  // The language is remembered in this browser.
  await second.getByText(en.errors.another_tab).waitFor();
});
