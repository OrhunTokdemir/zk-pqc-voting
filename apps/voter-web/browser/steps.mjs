// SPDX-License-Identifier: MIT OR Apache-2.0
//
// What a voter does on the screens, step by step, for the browser tests: screens.test.mjs (in-memory
// services) and election.e2e.mjs (the real services of `make e2e-web`).

import assert from 'node:assert/strict';
import { mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import tr from '../messages/tr.json' with { type: 'json' };

/**
 * @param page      () => the Playwright page in use
 * @param account   () => { identity, password } of the voter's test account
 * @param pictures  a folder for a picture of each screen, or nothing
 */
export function createSteps(page, { account, pin, pictures }) {
  let count = 0;
  if (pictures) mkdirSync(pictures, { recursive: true });
  const button = (name) => page().getByRole('button', { name, exact: true });
  const heading = (name) => page().getByRole('heading', { name, exact: true, level: 1 }).waitFor();
  const text = (value) => page().getByText(value).first().waitFor();
  async function picture(name) {
    const path = pictures && join(pictures, `${String(++count).padStart(2, '0')}-${name}.png`);
    if (path) await page().screenshot({ path, fullPage: true });
  }
  async function setPin(m, value) {
    await page().getByLabel(m.pin.new, { exact: true }).fill(value);
    await page().getByLabel(m.pin.again, { exact: true }).fill(value);
    await button(m.setup.pin_submit).click();
  }

  /** The 24 words on the screen; the downloaded file must hold exactly these, ready to be pasted. */
  async function readWords(m) {
    const words = await page().locator('.words li').allTextContents();
    const download = page().waitForEvent('download');
    await button(m.setup.download).click();
    const file = await download;
    assert.equal(file.suggestedFilename(), 'recovery-words.txt');
    assert.equal(readFileSync(await file.path(), 'utf8'), `${words.join(' ')}\n`);
    return words;
  }

  /** From the first screen to a registered device, with a few mistakes on the way. Returns the 24 words. */
  async function setUp(m = tr) {
    await heading(m.setup.welcome);
    await picture('welcome');
    await button(m.setup.create).click();
    await heading(m.setup.words);
    const words = await readWords(m);
    assert.equal(words.length, 24);
    await picture('words');
    await button(m.setup.wrote_down).click();
    await heading(m.setup.check);
    // A wrong word is refused, then the right ones pass.
    const fields = page().locator('main input');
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
    await setPin(m, pin);
    await heading(m.elections.title);
    await text(m.elections.not_registered);
    await button(m.elections.register).click();
    await heading(m.register.title);
    await picture('register');
    const { identity, password } = account();
    await page().getByLabel(m.register.identity).fill(identity);
    await page().getByLabel(m.register.password).fill('not-the-password');
    await button(m.register.submit).click();
    await text(m.errors.server_unauthorized);
    await page().getByLabel(m.register.password).fill(password);
    await button(m.register.submit).click();
    await heading(m.register.confirm);
    await picture('fingerprint');
    await button(m.register.confirm_submit).click();
    await heading(m.elections.title);
    return words;
  }

  /**
   * Refreshes the list until an election is in `phase` and opens it. `within`: how long that may take;
   * `name`: which election, if the list has more than one.
   */
  async function showElection(m, phase, { within = 10_000, name = '' } = {}) {
    if (await button(`← ${m.election.back}`).isVisible()) await button(`← ${m.election.back}`).click();
    await heading(m.elections.title);
    // By the card's phase label: its other texts also name phases ("wait for voting to start").
    const label = page().locator(`.phase.${phase}`, { hasText: m.phase[phase] });
    const card = page().locator('.card', { hasText: name }).filter({ has: label });
    for (const end = Date.now() + within; ; ) {
      await button(m.elections.refresh).click();
      const shown = await card.waitFor({ timeout: 2_000 }).then(() => true, () => false);
      if (shown) break;
      assert.ok(Date.now() < end, `no election in the phase ${phase}`);
    }
    await card.click();
    await button(`← ${m.election.back}`).waitFor();
  }

  /**
   * Waits until the ballot shows the candidates' pictures, and returns which options have one. The element is
   * there a moment before the browser has decoded the picture, so waiting for the element is not enough.
   */
  async function shownPictures() {
    await page().waitForFunction(() => {
      const all = [...document.querySelectorAll('.option img')];
      return all.length > 0 && all.every((image) => image.naturalWidth > 0);
    });
    return page().locator('.option').evaluateAll((all) => all.map((o) => o.querySelector('img') !== null));
  }

  async function prepare(m, timeout = 30_000) {
    await button(m.election.prepare).click();
    await page().getByText(m.election.prepared).waitFor({ timeout });
  }

  /** Chooses the option at `place` (0-based), confirms and sends. */
  async function castChoice(m, place) {
    await page().getByRole('radio').nth(place).check();
    await picture('choose');
    await button(m.election.review).click();
    await text(m.election.confirm_warning);
    await picture('confirm');
    await button(m.election.send).click();
  }

  return { button, heading, text, picture, setPin, readWords, setUp, showElection, shownPictures, prepare, castChoice };
}
