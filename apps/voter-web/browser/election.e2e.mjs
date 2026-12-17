// SPDX-License-Identifier: MIT OR Apache-2.0
//
// `make e2e-web`: one voter uses the application in a browser during a whole election on the real
// services (scripts/e2e --web), next to devtool's fake voters. The receipt is saved to the run folder,
// where devtool compares it with the published list.
//
// Environment (set by scripts/e2e): E2E_ORIGIN, the application; E2E_RUN, devtool's run folder.

import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import playwright from 'playwright';
import { createSteps } from './steps.mjs';
import m from '../messages/tr.json' with { type: 'json' };

const { E2E_ORIGIN: origin, E2E_RUN: run, SCREENSHOTS } = process.env;
/** The second candidate: not the first choice on the list, which a mistake would most likely pick. */
const CHOICE = 1;
const MINUTE = 60_000;

let browser;
before(async () => {
  browser = await playwright[process.env.BROWSER ?? 'chromium'].launch();
});
after(() => browser?.close());

test('a voter in a browser: registration, preparation, ballot, receipt and the signed result', { timeout: 40 * MINUTE }, async () => {
  // devtool writes the account once the services answer and the fake voters are registered.
  const invitation = join(run, 'guest.json');
  for (const end = Date.now() + 10 * MINUTE; !existsSync(invitation); await sleep(500)) {
    assert.ok(Date.now() < end, 'devtool wrote no account for the guest');
  }
  const guest = JSON.parse(readFileSync(invitation, 'utf8'));
  const context = await browser.newContext({ locale: 'tr-TR', viewport: { width: 900, height: 900 } });
  const page = await context.newPage();
  const problems = [];
  page.on('console', (e) => e.type() === 'error' && problems.push(e.text()));
  page.on('pageerror', (e) => problems.push(String(e)));
  const steps = createSteps(() => page, { account: () => guest, pin: '28461937', pictures: SCREENSHOTS });
  const show = (phase, within) => steps.showElection(m, phase, { within });

  await page.goto(origin);
  await steps.setUp(m);
  await show('preparation', 3 * MINUTE);
  // The election on the screen is the one devtool is running.
  await page.getByText(guest.election).waitFor();
  await steps.prepare(m, 2 * MINUTE);
  await steps.picture('prepared');

  await show('voting', 5 * MINUTE);
  // Of devtool's four candidates the second has no picture; the blank vote never has one.
  assert.deepEqual(await steps.shownPictures(), [true, false, true, true, false]);
  await steps.castChoice(m, CHOICE);
  await page.getByText(m.receipt.counted_title).waitFor({ timeout: 2 * MINUTE });
  await steps.picture('receipt');
  const download = page.waitForEvent('download');
  await steps.button(m.receipt.download).click();
  const receipt = join(run, 'guest-receipt.json');
  await (await download).saveAs(receipt);
  assert.equal(JSON.parse(readFileSync(receipt, 'utf8')).statement.vote, CHOICE);

  // Aggregation, the administration's signature, Ethereum and Arweave.
  await show('final', 30 * MINUTE);
  await steps.button(m.election.result).click();
  await steps.text(m.result.signed);
  const votes = await page.locator('tbody td:nth-child(2)').allTextContents();
  assert.ok(Number(votes[CHOICE]) >= 1);
  const shown = Number(await page.locator('dl div', { hasText: m.result.valid_ballots }).locator('dd').first().textContent());
  assert.equal(votes.reduce((sum, v) => sum + Number(v), 0), shown);
  await page.getByText(/Sonuç Ethereum'a yazıldı/).waitFor();
  await steps.picture('result');
  // The survey through the real relay: devtool's end check allows this one confirmation.
  await steps.button(m.survey.confirm).click();
  await page.getByText(m.survey.answered_confirm).waitFor({ timeout: 2 * MINUTE });
  assert.equal(page.url(), `${origin}/`);
  // The one failed request is the password that setUp() types wrongly first.
  assert.deepEqual(problems.filter((p) => !/401/.test(p)), []);
});
