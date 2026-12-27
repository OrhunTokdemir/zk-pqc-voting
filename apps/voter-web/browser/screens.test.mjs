// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The voter application's screens in a real browser, as a voter uses them: the built static files under
// their Content-Security-Policy, against the in-memory test services. What the core sends and stores is
// checked in core.test.mjs; here, that a voter can get through every step and sees the warnings.
//
// SCREENSHOTS=<folder> also saves a picture of each screen.

import assert from 'node:assert/strict';
import { after, before, beforeEach, test } from 'node:test';
import playwright from 'playwright';
import { serveApp, startServices } from './site.mjs';
import { createSteps } from './steps.mjs';
import { checkThemeSwitch } from './theme.mjs';
import tr from '../messages/tr.json' with { type: 'json' };
import en from '../messages/en.json' with { type: 'json' };

const PIN = '28461937';
const VERIFIER = 'https://verifier.example';
const PICTURES = process.env.SCREENSHOTS;
/** The test election's registration cutoff (crates/wasm/tests/world): also the start of its preparation. */
const CUTOFF = 1_800_000_000;
/** A time inside each phase of its schedule. The screens go by the schedule, so the page's clock moves too. */
const TIMES = { registration: CUTOFF - 60, preparation: CUTOFF + 60, voting: CUTOFF + 7_260, counting: CUTOFF + 10_860, final: CUTOFF + 20_000 };

let services, site, browser, context, page, problems;

before(async () => {
  services = await startServices();
  const { adminKey, edevletKey } = services;
  site = await serveApp({
    v: 1, environment: 'dev', adminKey, edevletKey, services: services.services, maxDelayMs: 20, verifier: VERIFIER,
  });
  browser = await playwright[process.env.BROWSER ?? 'chromium'].launch();
});
after(async () => {
  await browser?.close();
  site?.close();
  services?.close();
});

async function open(locale) {
  await context?.close();
  context = await browser.newContext({ locale, viewport: { width: 900, height: 900 } });
  await context.clock.setFixedTime(TIMES.registration * 1000);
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

const { button, heading, text, picture, setUp, setPin, readWords, prepare: prepareNow, castChoice, showElection, shownPictures } = createSteps(() => page, {
  account: () => services, pin: PIN, pictures: PICTURES,
});

/** Moves the election on and shows it. */
async function openIn(phase, m = tr) {
  await services.set({ phase });
  await context.clock.setFixedTime(TIMES[phase] * 1000);
  await showElection(m, phase);
}
async function prepare(m = tr) {
  await openIn('preparation', m);
  await prepareNow(m);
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
    await castChoice(m, 0);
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
    // The survey is on this screen and on the result's: the first answer stands, and asked again it says which one.
    await button(m.survey.dispute).click();
    await text(m.survey.answered_dispute);
    await picture('survey');
    await button(m.election.result).click();
    await heading(m.result.title);
    await text(m.result.signed);
    assert.equal(await page.locator('tbody tr').count(), 3);
    await page.getByText(m.result.contracts).click();
    await picture('result');

    await button(m.survey.confirm).click();
    await text(m.survey.already.replace('{answer}', m.survey.name_dispute));
    // The answer and its proof went through the relay; the N_e is in no address.
    const sent = (await services.seen()).filter((r) => r.path === '/v1/survey');
    assert.equal(sent.length, 2);
    assert.ok(sent.every((r) => r.through_relay));

    // The address never changed, so neither the site nor the browser's history knows the election.
    assert.equal(page.url(), `${site.origin}/`);
    await page.goBack();
    await text(m.receipt.title);
    assert.equal(await page.locator('html').getAttribute('lang'), locale.slice(0, 2));
    // The refused password is the one failed request of this path.
    assert.deepEqual(problems.filter((p) => !/401/.test(p)), []);
  });
}

test('the list says what comes next, and nobody is told to prepare too early or too late', async () => {
  await setUp();
  const group = (name) => page.getByRole('heading', { name, exact: true, level: 2 }).waitFor();
  await page.locator('.card').waitFor();
  await group(tr.group.upcoming);
  await text(tr.election.registration_cutoff);
  // The server closed the registration, the preparation has not begun.
  await services.set({ phase: 'preparation' });
  await showElection(tr, 'preparation');
  await text(tr.election.prepare_from);
  assert.equal(await button(tr.election.prepare).count(), 0);
  await openIn('preparation');
  await button(tr.election.prepare).waitFor();
  // Its end passed without this device.
  await context.clock.setFixedTime((CUTOFF + 3_700) * 1000);
  await button(`← ${tr.election.back}`).click();
  await group(tr.group.open);
  await text(tr.next.prepare_over);
  await page.locator('.card').click();
  await text(tr.election.prepare_over);
  assert.equal(await button(tr.election.prepare).count(), 0);
  await openIn('counting');
  await button(`← ${tr.election.back}`).click();
  await group(tr.group.finished);
});

/**
 * Lets the page's time run until `shown` is on the screen: nobody clicks, so what appears came from the page's own
 * questions. The clock's date stands still meanwhile.
 */
async function comes(shown) {
  for (let i = 0; i < 40; i++) {
    if (await shown.isVisible()) return;
    await context.clock.runFor(5_000);
    // The answer comes from a real service, in real time.
    await page.waitForTimeout(50);
  }
  assert.fail(`did not come by itself: ${shown}`);
}
/** Its requests in the next two minutes, on the page's clock. */
async function askedInTwoMinutes() {
  const before = (await services.seen()).length;
  await context.clock.runFor(120_000);
  await page.waitForTimeout(200);
  return (await services.seen()).slice(before).map((r) => r.path);
}
const step = (key) => page.locator(`[data-step="${key}"]`);

test('the page moves on with the schedule by itself, and asks nothing while votes are cast', async () => {
  await setUp();
  await page.locator('.card').waitFor();
  assert.deepEqual(await askedInTwoMinutes(), []);
  // On the list: the registration closes.
  await services.set({ phase: 'preparation' });
  await context.clock.setFixedTime(TIMES.preparation * 1000);
  await comes(page.locator('.card .phase.preparation'));
  await page.locator('.card').click();
  await step('preparation').getByText(tr.journey.yours).waitFor();
  await prepareNow(tr);
  await step('preparation').getByText(tr.journey.preparation_done).waitFor();
  assert.deepEqual(await askedInTwoMinutes(), []);

  // The voting's time comes, but the server opens it late.
  await context.clock.setFixedTime(TIMES.voting * 1000);
  await comes(step('voting').getByText(tr.journey.now_opening));
  await step('voting').getByText(tr.journey.voting_awaited, { exact: true }).waitFor();
  await picture('opening');
  await services.set({ phase: 'voting' });
  await comes(page.locator('.option').first());
  await step('voting').getByText(tr.journey.yours).waitFor();
  // Whatever the page asked now would tell the server when this voter is there.
  assert.deepEqual(await askedInTwoMinutes(), []);
  await castChoice(tr, 0);
  await text(tr.receipt.counted_title);
  await step('voting').getByText(tr.journey.voting_done).waitFor();
  assert.deepEqual(await askedInTwoMinutes(), []);
});

test('the count is followed without a click, from the uploads to the result', async () => {
  await setUp();
  await prepare();
  await openIn('voting');
  await castChoice(tr, 0);
  await text(tr.receipt.counted_title);

  // The test services upload nothing: the numbers are put into their answer here.
  let published = { ballot_proofs: { uploaded: 12, total: 40 } };
  await page.route('**/publication', async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...(await response.json()), ...published } });
  });
  await services.set({ phase: 'counting' });
  await context.clock.setFixedTime(TIMES.counting * 1000);
  const count = step('counting');
  await comes(count.getByText(tr.journey.now_uploading));
  await count.getByText('12 / 40').waitFor();
  assert.equal(await count.getByRole('progressbar').evaluate((bar) => bar.value / bar.max), 0.3);
  await count.getByText('Oylama 1 dakika önce kapandı', { exact: true }).waitFor();
  await text(tr.journey.refreshes);
  await picture('count');
  published = { ballot_proofs: { uploaded: 40, total: 40 } };
  await comes(count.getByText(tr.journey.now_counting));
  const item = (kind, id) => ({ kind, sha256: '0'.repeat(64), arweave_id: id });
  published = { ...published, on_ethereum: true, items: [item('manifest', 'a'.repeat(43)), item('aggregate-proof', null)] };
  await comes(count.getByText(tr.journey.now_publishing));
  await count.getByText('1 / 2').waitFor();
  published.items[1].arweave_id = 'b'.repeat(43);
  await services.set({ phase: 'final' });
  await comes(button(tr.election.result));
  await step('result').getByText(tr.journey.result_done).waitFor();
  assert.equal(await page.getByText(tr.journey.refreshes).count(), 0);
  assert.deepEqual(await askedInTwoMinutes(), []);
  await picture('announced');
  await button(tr.election.result).click();
  await text(tr.result.signed);
  // Nothing was asked for that the server had to refuse, but for the password typed wrongly at first.
  assert.deepEqual(problems.filter((p) => !/401/.test(p)), []);
});

test('candidates have their pictures; a changed or missing one never stops the voter', async () => {
  await setUp();
  await prepare();
  await openIn('voting');
  // The first candidate has a picture, the second none, the blank vote its own mark.
  assert.deepEqual(await shownPictures(), [true, false, false]);
  assert.equal(await page.locator('.option svg').count(), 2);
  assert.equal(await page.locator('.image-problem').count(), 0);
  assert.match(await page.locator('.option img').getAttribute('src'), /^blob:/);

  // The server sends another picture than the signed one: it is not shown, and the voter is told. The
  // pictures are asked for once per unlocking, so the device is locked in between.
  const relock = async () => {
    await button(tr.app.lock).click();
    await page.getByLabel(tr.unlock.pin, { exact: true }).fill(PIN);
    await button(tr.unlock.submit).click();
    await openIn('voting');
  };
  await services.set({ faults: ['ForgedImage'] });
  await relock();
  await text(tr.image.refused);
  assert.equal(await page.locator('.option img').count(), 0);
  // Only the first candidate's option says it: the second never had a picture.
  assert.deepEqual(
    await page.locator('.option').evaluateAll((all) => all.map((o) => o.querySelector('.image-problem')?.textContent ?? null)),
    [tr.image.refused, null, null],
  );
  await picture('refused-picture');

  // No pictures at all: said differently, and voting goes on.
  await page.route('**/images', (route) => route.abort());
  await relock();
  await text(tr.image.unavailable);
  await castChoice(tr, 0);
  await text(tr.receipt.counted_title);
  await page.unroute('**/images');
});

test('a picture at another address cannot load', async () => {
  // Not even from a service the page may talk to: pictures come only as bytes the core has checked.
  const address = `${services.services.voting}/v1/elections/${services.election}/images`;
  const blocked = await page.evaluate(
    (src) =>
      new Promise((resolve) => {
        document.addEventListener('securitypolicyviolation', (e) => resolve([e.effectiveDirective, e.blockedURI]), { once: true });
        const image = new Image();
        image.onload = () => resolve('loaded');
        image.src = src;
        document.body.append(image);
      }),
    address,
  );
  assert.deepEqual(blocked, ['img-src', address]);
  assert.ok(!(await services.seen()).some((r) => r.path.endsWith('/images')));
});

test('locking hides everything; the PIN brings it back; the words show again for the PIN', async () => {
  const words = await setUp();
  await button(tr.app.settings).click();
  await heading(tr.settings.title);
  await picture('settings');
  await page.getByLabel(tr.settings.current_pin, { exact: true }).last().fill(PIN);
  await button(tr.settings.show_words).click();
  await page.locator('.words').waitFor();
  assert.deepEqual(await readWords(tr), words);
  await button(tr.app.lock).click();
  await heading(tr.unlock.title);
  await picture('unlock');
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
  await castChoice(tr, 0);
  await text(tr.receipt.counted_title);

  await open('tr-TR');
  await button(tr.setup.have_words).click();
  await heading(tr.setup.restore);
  await picture('restore');
  await page.getByLabel(tr.setup.restore_label).fill(words.slice(0, 23).join(' '));
  await button(tr.setup.restore_submit).click();
  await text(tr.errors.phrase_length);
  // As pasted from the downloaded file, with the line break at its end.
  await page.getByLabel(tr.setup.restore_label).fill(`${words.join(' ')}\n`);
  await button(tr.setup.restore_submit).click();
  await setPin(tr, PIN);
  await openIn('counting');
  await button(tr.election.find).click();
  await text(tr.receipt.found_title);
  await step('voting').getByText(tr.journey.voting_other).waitFor();
  await picture('found-ballot');
});

test('another ballot with this N_e, a changed language, a second tab', async () => {
  await setUp();
  await prepare();
  await services.set({ faults: ['RivalBallot'] });
  await openIn('voting');
  await castChoice(tr, 0);
  await text(tr.receipt.other_title);
  await step('voting').getByText(tr.journey.voting_failed).waitFor();
  await picture('other-ballot');
  await button('English').click();
  await text(en.receipt.other_title);
  await text(en.app.unaudited);

  const second = await context.newPage();
  await second.goto(site.origin);
  // The language is remembered in this browser.
  await second.getByText(en.errors.another_tab).waitFor();
});

test('the theme follows the device until the switch in the top bar is pressed', async () => {
  await checkThemeSwitch(page, tr.app.dark_theme);
  assert.deepEqual(problems, []);
});

test('a BabyBear⁸ election: the profile is shown, every proof goes in two buckets, the result is checked by recount', async () => {
  // Services and an application of their own: the election of this world is of the BabyBear⁸ profile
  // (wide K, C_e and N_e; ~400 KB proofs; docs/proof-profiles.md).
  const wide = await startServices({ profile: 'babybear8' });
  const app = await serveApp({
    v: 1, environment: 'dev', adminKey: wide.adminKey, edevletKey: wide.edevletKey, services: wide.services, maxDelayMs: 20, verifier: VERIFIER,
  });
  try {
    await context?.close();
    context = await browser.newContext({ locale: 'tr-TR', viewport: { width: 900, height: 900 } });
    await context.clock.setFixedTime(TIMES.registration * 1000);
    page = await context.newPage();
    problems = [];
    page.on('console', (m) => m.type() === 'error' && problems.push(m.text()));
    page.on('pageerror', (e) => problems.push(String(e)));
    await page.goto(app.origin);
    const move = async (phase) => {
      await wide.set({ phase });
      await context.clock.setFixedTime(TIMES[phase] * 1000);
      await showElection(tr, phase);
    };

    await setUp(tr);
    await move('preparation');
    const profile = page.locator('dd[data-profile="babybear8"]');
    await profile.getByText('BabyBear⁸').waitFor();
    await profile.getByText(tr.election.profile_babybear8).waitFor();
    await picture('wide-election');
    await prepareNow(tr, 60_000);

    await move('voting');
    // While the server takes its time to decide, the running step says why it may take longer.
    await wide.set({ slowDecisions: 1_000 });
    await castChoice(tr, 0);
    await text(tr.progress.wide);
    // Every part of the operation is there from the start, each with its state.
    const parts = page.locator('.parts > li');
    assert.equal(await parts.count(), 4);
    await parts.first().getByText(tr.progress.earlier_ballot.replace('…', '')).waitFor();
    assert.equal(await parts.first().getAttribute('class'), 'done');
    await picture('wide-progress');
    await wide.set({ slowDecisions: 0 });
    await text(tr.receipt.counted_title);
    // The receipt's N_e is the wide one: 60 bytes.
    assert.match(await page.locator('.receipt code').first().textContent(), /^[0-9a-f]{120}$/);
    // Every request through the relay was padded to this profile's two OHTTP buckets (640 KiB).
    const buckets = await wide.buckets();
    assert.ok(buckets.length > 0);
    assert.ok(buckets.every((b) => b === 2), JSON.stringify(buckets));

    await move('counting');
    await move('final');
    await button(tr.election.result).click();
    await text(tr.result.signed);
    await text(tr.result.not_verified_here_recount);
    await picture('wide-result');
    // The refused password is the one failed request of this path.
    assert.deepEqual(problems.filter((p) => !/401/.test(p)), []);
  } finally {
    app.close();
    wide.close();
  }
});
