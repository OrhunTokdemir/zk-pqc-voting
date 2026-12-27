// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The administration panel's screens in a real browser: the built static files under their
// Content-Security-Policy, against a fake of the local server (fake.mjs). BROWSER=firefox picks another
// browser; SCREENSHOTS=<folder> also saves a picture of each screen.

import assert from 'node:assert/strict';
import { mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { after, before, beforeEach, test } from 'node:test';
import playwright from 'playwright';
import { IDS, serveFake, TOKEN } from './fake.mjs';
import { checkThemeSwitch } from '../../voter-web/browser/theme.mjs';
import en from '../messages/en.json' with { type: 'json' };
import tr from '../messages/tr.json' with { type: 'json' };
import { PRESETS } from '../src/core/plan.mjs';

const PICTURES = process.env.SCREENSHOTS;
const NOW = 1_800_000_000;
const CAT = new URL('../../../crates/api/fixtures/cat-orange.jpg', import.meta.url).pathname;

let fake, browser, context, page, problems;
before(async () => {
  fake = await serveFake();
  browser = await playwright[process.env.BROWSER ?? 'chromium'].launch();
});
after(async () => {
  await browser?.close();
  fake?.close();
});

/** A new browser profile; `change` is what the fake answers differently; `link` opens the terminal's link, without it the panel has no session. */
async function open({ locale = 'tr-TR', link = true, change } = {}) {
  await context?.close();
  fake.reset(NOW);
  if (change) Object.assign(fake.world, change);
  // Another zone than Türkiye's: the panel must show and read Türkiye time all the same.
  context = await browser.newContext({ locale, timezoneId: 'America/New_York', viewport: { width: 1100, height: 900 } });
  await context.clock.setFixedTime(NOW * 1000);
  page = await context.newPage();
  problems = [];
  // A 401, 403 or 409 answer is written to the console by the browser itself; the tests that cause one expect it.
  page.on('console', (m) => m.type() === 'error' && !/status of 40[139]|status: 40[139]/.test(m.text()) && problems.push(m.text()));
  page.on('pageerror', (e) => problems.push(String(e)));
  // Not before the panel knows its session: a page that is closed earlier could use up the next one's link.
  const session = page.waitForResponse((r) => r.url().endsWith('/v1/local/session'));
  await page.goto(`${fake.origin}/${link ? `#login=${TOKEN}` : ''}`);
  await session;
}
beforeEach(() => open());

const button = (name) => page.getByRole('button', { name, exact: true });
const heading = (name, level = 1) => page.getByRole('heading', { name, exact: true, level }).waitFor();
const text = (value) => page.getByText(value).first().waitFor();
const card = (name) => page.locator('.card', { hasText: name });
/** Opens an election from the list. */
async function openElection(name) {
  await button(tr.app.elections).click();
  await card(name).click();
}
const dialog = () => page.locator('dialog.sign');
/**
 * The page behind the signing window refreshes until it shows `behind`: the signature has arrived there, so it has no
 * button for it any more. The window must still say how it went, until the person closes it.
 */
async function staysOpen(outcome, behind) {
  await dialog().getByText(outcome).waitFor();
  await context.clock.runFor(5_000);
  await behind.waitFor();
  // One look, no waiting: the refresh that brought `behind` is the one that used to take the window away.
  assert.equal(await dialog().getByText(outcome).isVisible(), true);
  await button(tr.sign.close).click();
  await dialog().waitFor({ state: 'detached' });
}
let count = 0;
async function picture(name) {
  if (!PICTURES) return;
  mkdirSync(PICTURES, { recursive: true });
  await page.screenshot({ path: join(PICTURES, `${String(++count).padStart(2, '0')}-${name}.png`), fullPage: true });
}
/** Nothing was blocked by the policy, and the page had no error. */
const clean = () => assert.deepEqual(problems, []);
const sent = (path) => fake.world.requests.filter((r) => r.path.startsWith(path));

for (const [locale, m] of [['tr-TR', tr], ['en-GB', en]]) {
  test(`every screen shows what waits, the turnout and the accounts (${locale})`, async () => {
    await open({ locale });
    await heading(m.home.title);
    // What needs attention, what waits for a signature, and the next date of every election.
    const warnings = page.locator('.notice');
    await warnings.nth(2).waitFor();
    assert.deepEqual(await warnings.locator('button').allTextContents(), [m.home.go_draft, m.home.go_wallets, m.home.go_jobs]);
    await heading(m.home.for_you, 2);
    assert.deepEqual(await page.locator('.card strong').allTextContents(), ['Sayılan oylama', 'Taslak oylama']);
    assert.deepEqual(await page.locator('.dates button').allTextContents(), ['Hazırlanan oylama', 'Süren oylama', 'Hazırlığı bekleyen oylama']);
    await picture('home');
    await warnings.getByRole('button', { name: m.home.go_jobs }).click();
    await heading(m.jobs.title);

    await button(m.app.elections).click();
    await heading(m.elections.title);
    for (const name of ['open', 'upcoming', 'finished']) await heading(m.group[name], 2);
    assert.equal(await card('Sayılan oylama').count(), 1);
    await text(m.elections.draft_waits);
    // Between the cutoff and the preparation's start the election is still upcoming, whatever its phase is.
    await card('Hazırlığı bekleyen').getByText(m.phase.before_preparation).waitFor();
    await card('Sayılan oylama').getByText(m.elections.waits_for.replace('{what}', m.sign.kind_result)).waitFor();
    await picture('elections');

    await card('Hazırlanan oylama').click();
    await heading('Hazırlanan oylama');
    const row = page.getByRole('row', { name: m.turnout.prepared });
    assert.deepEqual((await row.locator('td').allTextContents()).map((s) => s.replace(/\s/g, '')), ['5', locale === 'tr-TR' ? '%62,5' : '62.5%', '1', '2']);
    assert.equal(await row.locator('.bar > span').evaluate((bar) => Math.round((bar.offsetWidth / bar.parentElement.offsetWidth) * 1000)), 625);
    await text(m.gates.voting_root_not_ready);
    await page.locator('.notice', { hasText: m.next.title }).waitFor();
    await picture('preparation');
    await button(`← ${m.app.elections}`).click();

    // Votes per candidate: after the close only.
    await card('Süren oylama').click();
    await heading('Süren oylama');
    await page.getByRole('row', { name: m.turnout.voted }).waitFor();
    assert.equal(await button(m.election.open_result).count(), 0);
    await button(`← ${m.app.elections}`).click();
    await card('Sayılan oylama').click();
    await button(m.election.open_result).click();
    await heading(m.result.title);
    await text(m.result.unofficial);
    // An unofficial count does not become a file.
    assert.equal(await page.getByText(m.result.download, { exact: true }).count(), 0);
    assert.deepEqual(await page.locator('tbody td:nth-of-type(1)').allTextContents(), ['4', '2', '1']);
    await picture('unofficial');
    assert.equal(sent(`/v1/admin/elections/${IDS.voting}/tally`).length, 0);

    // The browser's own way back, without loading the page again.
    const loaded = await page.evaluate(() => performance.timeOrigin);
    await page.goBack();
    await heading('Sayılan oylama');
    assert.equal(await page.evaluate(() => performance.timeOrigin), loaded);

    for (const [at, shown] of [['audit', 'rpc_timeout'], ['wallets', m.wallets.low], ['keys', m.keys.unreachable], ['jobs', 'timeout']]) {
      await button(m.app[at]).click();
      await text(shown);
      await picture(at);
    }
    await page.getByRole('button', { name: new RegExp(m.jobs.requeue) }).click();
    await text(m.jobs.none);
    assert.equal(sent('/v1/admin/jobs/42/requeue').length, 1);
    clean();
  });
}

for (const [locale, m] of [['tr-TR', tr], ['en-GB', en]]) {
  test(`a write that waits at its Sepolia limit goes on after one approval (${locale})`, async () => {
    await open({ locale });
    const [counting] = fake.world.elections.filter((e) => e.manifest.election_id === IDS.counting);
    counting.manifest.ethereum.profile = 'sepolia';
    counting.gates.result = 'signed';
    counting.spending = { limit_wei: '100000000000000000', spent_wei: '98765432100000000', needed_wei: '45600000000000000', step_wei: '100000000000000000' };
    fake.world.jobs.push({ id: 43, kind: 'chain_write', election_id: IDS.counting, attempts: 1, last_error: 'spending_limit' });
    // The list of failed jobs leads to the approval and offers no new try for this one.
    await button(m.app.jobs).click();
    await button(m.jobs.at_limit).waitFor();
    assert.equal(await page.getByRole('button', { name: new RegExp(m.jobs.requeue) }).count(), 1);
    await button(m.jobs.at_limit).click();
    await heading('Sayılan oylama');
    const eth = (text) => `${locale === 'tr-TR' ? text.replace('.', ',') : text} SepoliaETH`;
    for (const shown of ['0.1', '0.0987654…', '0.0456']) await page.getByRole('definition').getByText(eth(shown), { exact: true }).waitFor();
    await text(m.next.publishing);
    await picture('spending');
    // Allowed on the terminal in the meantime: the click with the old number allows nothing, and says so.
    const allow = page.locator('.notice', { hasText: m.spending.waits }).getByRole('button');
    assert.equal(await allow.textContent(), m.spending.allow.replace('<step></step>', eth('0.1')));
    counting.spending.limit_wei = '200000000000000000';
    await allow.click();
    await text(m.errors.conflict);
    await page.getByRole('definition').getByText(eth('0.2'), { exact: true }).waitFor();
    await allow.click();
    await page.getByRole('definition').getByText(eth('0.3'), { exact: true }).waitFor();
    assert.equal(await allow.count(), 0);
    assert.deepEqual(sent(`/v1/admin/elections/${IDS.counting}/allow-spending`).map((r) => r.body.limit_wei), ['100000000000000000', '200000000000000000']);
    // On Anvil there is no such section.
    await button(m.app.elections).click();
    await card('Süren oylama').click();
    await page.getByRole('row', { name: m.turnout.voted }).waitFor();
    assert.equal(await page.getByRole('heading', { name: m.spending.title }).count(), 0);
    clean();
  });
}

for (const [locale, m] of [['tr-TR', tr], ['en-GB', en]]) {
  test(`the live view follows an election from the uploads to the announcement (${locale})`, async () => {
    await open({ locale });
    const w = fake.world;
    const election = w.elections.find((e) => e.manifest.election_id === IDS.counting);
    const { publication, gates } = election;
    const set = (notes, change = () => {}) => {
      w.progress[IDS.counting] = notes;
      change();
    };
    const row = (key) => page.locator(`.live > [data-step=${key}]`);
    /** Waits until a row's words contain `parts`; the page asks by itself. */
    const shows = async (key, state, ...parts) => {
      await page.locator(`.live > .${state}[data-step=${key}]`).waitFor();
      for (const part of parts) await row(key).getByText(part).first().waitFor();
    };
    const fill = (text, values) => Object.entries(values).reduce((s, [k, v]) => s.replace(new RegExp(`\\{${k}(, number)?\\}`), v), text);
    const of = (done, total) => fill(m.live.numbers, { done, total });
    const ago = (text) => fill(m.live.since, { duration: text });
    const seconds = (n) => fill(m.live.seconds, { seconds: n });
    const minutes = (min, n) => fill(m.live.minutes, { minutes: min, seconds: n });

    // The voting closed a minute ago: 12 of 40 ballot proofs are uploaded, and Turbo has just fallen silent.
    gates.result = 'not_ready';
    publication.ballot_proofs = { total: 40, uploaded: 12 };
    const uploads = [[3_500, 'arweave', 'uploaded', null, null, 'manifest'], [40, 'arweave', 'uploaded', 8, 40, 'ballot-proof'], [36, 'arweave', 'uploaded', 12, 40, 'ballot-proof']];
    set([...uploads, [9, 'arweave', 'silent', null, null, 'ballot-proof']]);
    w.jobs = [];
    await page.getByRole('button', { name: m.app.elections, exact: true }).click();
    await card('Sayılan oylama').click();
    await text(fill(m.next.uploading, { done: 12, total: 40 }));
    await shows('voting', 'done', of(7, 8));
    await shows('proofs', 'stuck', of(12, 40), m.doing.arweave_silent, ago(seconds(9)));
    await shows('groups', 'waiting', m.live.waiting);
    // The newest line first, and among them, by its time, what the audit log has of this election.
    const lines = await page.getByRole('log', { name: m.live.events }).locator('li > span').allTextContents();
    const ballots = (done) => fill(m.happened.arweave_uploaded_of, { what: m.kind['ballot-proof'], done, total: 40 });
    assert.deepEqual(lines.toSpliced(3, 1), [
      fill(m.happened.arweave_silent, { what: m.kind['ballot-proof'] }), ballots(12), ballots(8), fill(m.happened.arweave_uploaded, { what: m.kind.manifest }),
    ]);
    assert.ok(lines[3].startsWith(m.audit.action_requeue_job), lines[3]);
    await picture(`live-uploads-${locale}`);

    // The count: three of five groups are proven after four minutes, 80 seconds each.
    const started = [[290, 'count', 'started', 0, 9], [289, 'count', 'checking', 0, 9], [280, 'count', 'preparing', 0, 9], [240, 'count', 'proving', 0, 9]];
    const groups = [1, 2, 3].map((n) => [240 - n * 80, 'count', 'group', n, 9]);
    set([...uploads, ...started, ...groups], () => (publication.ballot_proofs = { total: 40, uploaded: 40 }));
    await shows('proofs', 'done', of(40, 40));
    await shows('groups', 'running', of(3, 5), m.doing.count_group, ago(minutes(4, 50)), fill(m.live.about, { duration: minutes(2, 40) }));
    await shows('merge', 'waiting');
    await picture(`live-count-${locale}`);

    set([...started, ...groups, [5, 'count', 'group', 5, 9], [4, 'count', 'merging', 5, 9]]);
    await shows('groups', 'done', of(5, 5));
    await shows('merge', 'running', of(0, 4), m.doing.count_merging, ago(seconds(4)));

    // Signed, and on its way to Ethereum; then it stops for good and leads to the failed jobs.
    const sending = [[30, 'ethereum', 'started', 0, 19], [18, 'ethereum', 'transaction', 1, 19], [6, 'ethereum', 'transaction', 2, 19]];
    set(sending, () => (gates.result = 'signed'));
    await shows('result', 'done');
    await shows('ethereum', 'running', of(2, 19), m.doing.ethereum_transaction, ago(seconds(30)), fill(m.live.about, { duration: minutes(3, 18) }));
    await shows('files', 'waiting');
    await picture(`live-ethereum-${locale}`);
    set([...sending, [2, 'ethereum', 'failed']], () => (w.jobs = [{ id: 43, kind: 'chain_write', election_id: IDS.counting, attempts: 5, last_error: 'chain_write' }]));
    await shows('ethereum', 'failed', m.doing.ethereum_failed);
    assert.ok(!(await row('ethereum').innerText()).includes(fill(m.live.about, { duration: '' }).trim().split(' ')[0]), 'nothing is estimated for what stands still');
    await picture(`live-failed-${locale}`);
    await row('ethereum').getByRole('button', { name: m.live.open_jobs }).click();
    await heading(m.jobs.title);
    await page.goBack();

    // Everything is published and the result announced: every step is done, and nobody has to ask every second.
    w.jobs = [];
    set([...sending, [1, 'ethereum', 'finished']], () => {
      election.phase = 'final';
      publication.on_ethereum = true;
      publication.layer_proofs = { total: 9, uploaded: 9 };
    });
    await shows('final', 'done');
    assert.deepEqual(await page.locator('.live > li').evaluateAll((all) => [...new Set(all.map((li) => li.className))]), ['done']);
    clean();
  });
}

test('the language and the theme are chosen in the top bar', async () => {
  await button('English').click();
  await heading(en.home.title);
  await checkThemeSwitch(page, en.app.dark_theme);
  clean();
});

test('a name from outside is text, never markup', async () => {
  await card('Taslak oylama').click();
  await text('Ayşe <b>Deneme</b>');
  await button(tr.sign.open_election).click();
  await dialog().getByText('<img src=x onerror=alert(1)>').waitFor();
  clean();
});

test('a link works once and leaves the address; without a session there is only the hint', async () => {
  await heading(tr.home.title);
  assert.equal(await page.evaluate(() => location.href), `${fake.origin}/`);
  // Nothing about the session is readable by scripts or stored by the page.
  assert.deepEqual(await page.evaluate(() => [document.cookie, sessionStorage.length, Object.keys(localStorage)]), ['', 0, []]);
  await page.reload();
  await heading(tr.home.title);
  await button(tr.app.logout).click();
  await heading(tr.login.title);
  assert.equal(await page.locator('input').count(), 0);
  await page.goto(`${fake.origin}/#login=${TOKEN}`);
  await text(tr.errors.link_used);
  await open({ link: false });
  await heading(tr.login.title);
  assert.equal(await page.locator('.notice.danger').count(), 0);
  // The first use of a new link in the same tab, where only the part after `#` changes.
  await page.evaluate((token) => (location.hash = `login=${token}`), TOKEN);
  await heading(tr.home.title);
  // The session ends somewhere else: the next answer brings the login back, and nothing stays on the screen.
  // That answer is the click's, or the panel's own refresh's if it comes first; then the button is gone.
  fake.world.over = true;
  await button(tr.app.keys).click({ timeout: 5_000 }).catch(() => {});
  await heading(tr.login.title);
  clean();
});

test('the panel refreshes by itself in the background, and not in a hidden tab', async () => {
  await context.close();
  fake.reset(NOW);
  context = await browser.newContext({ locale: 'tr-TR' });
  await context.clock.install({ time: NOW * 1000 });
  page = await context.newPage();
  await page.goto(`${fake.origin}/#login=${TOKEN}`);
  await openElection('Süren oylama');
  const voted = page.getByRole('row', { name: tr.turnout.voted }).locator('td').first();
  await voted.getByText('6', { exact: true }).waitFor();
  /** The questions about an election and about what the services do with it: whether each came by itself. */
  const asked = (id, tail) => sent(`/v1/admin/elections/${id}`).filter((r) => r.path === `/v1/admin/elections/${id}${tail}`).map((r) => r.background);
  const both = (id) => [asked(id, ''), asked(id, '/progress')];
  /** Waits until both were asked `times` times; the page's own clock stands still meanwhile. */
  const until = async (id, times) => {
    for (const end = Date.now() + 5_000; both(id).some((all) => all.length < times) && Date.now() < end; ) await new Promise((done) => setTimeout(done, 20));
    assert.deepEqual(both(id).map((all) => all.length), [times, times]);
  };
  await until(IDS.voting, 1);
  assert.deepEqual(both(IDS.voting), [[false], [false]]);
  fake.world.elections[1].ballots.accepted = 7;
  fake.world.keyUntil = null;
  await context.clock.runFor(5_500);
  await voted.getByText('7', { exact: true }).waitFor();
  await text(tr.app.key_locked);
  await until(IDS.voting, 2);
  assert.deepEqual(both(IDS.voting), [[false, true], [false, true]]);

  const visibility = (value) => page.evaluate((v) => {
    Object.defineProperty(document, 'visibilityState', { value: v, configurable: true });
    document.dispatchEvent(new Event('visibilitychange'));
  }, value);
  await visibility('hidden');
  await context.clock.runFor(30_000);
  await until(IDS.voting, 2);
  await visibility('visible');
  await until(IDS.voting, 3);

  // While its votes are counted, an election is asked about every two seconds.
  await page.goBack();
  await card('Sayılan oylama').click();
  await page.locator('.live').waitFor();
  await until(IDS.counting, 1);
  for (const times of [2, 3, 4]) {
    await context.clock.runFor(2_000);
    await until(IDS.counting, times);
  }
});

test('the wizard names mistakes, makes a picture small, and creates a draft that can be signed', async () => {
  await button(tr.elections.new).click();
  await heading(tr.wizard.title);
  await button(tr.wizard.next).click();
  await text(tr.wizard.problem_name_missing);
  await picture('wizard-mistakes');
  await page.getByLabel(tr.wizard.name, { exact: true }).fill('Yeni kurul');
  const names = page.getByLabel(tr.wizard.candidate_name, { exact: true });
  await names.nth(0).fill('Bir');
  await names.nth(1).fill('İki');
  await page.getByLabel(tr.wizard.picture).nth(1).setInputFiles({ name: 'x.png', mimeType: 'image/png', buffer: Buffer.from('not a picture') });
  await text(tr.errors.picture_unreadable);
  // A photograph from a phone: far more pixels than the server takes.
  const big = await page.evaluate(async () => {
    const canvas = document.createElement('canvas');
    canvas.width = 3_000;
    canvas.height = 2_000;
    const context = canvas.getContext('2d');
    for (let i = 0; i < 4_000; i++) {
      context.fillStyle = `hsl(${(i * 37) % 360} 80% 50%)`;
      context.fillRect((i * 97) % 3_000, (i * 61) % 2_000, 60, 60);
    }
    return canvas.toDataURL('image/png').split(',')[1];
  });
  await page.getByLabel(tr.wizard.picture).nth(1).setInputFiles({ name: 'big.png', mimeType: 'image/png', buffer: Buffer.from(big, 'base64') });
  await page.locator('fieldset img').waitFor();
  assert.equal(await page.getByText(tr.errors.picture_unreadable).count(), 0);
  // The second candidate becomes the first, with its picture.
  await button(tr.wizard.up).click();
  await page.getByLabel(tr.wizard.picture).nth(1).setInputFiles(CAT);
  await page.locator('fieldset img').nth(1).waitFor();
  await picture('wizard-ballot');
  await button(tr.wizard.next).click();
  await page.getByLabel('6 Ankara').check();
  await page.getByLabel(tr.wizard.max_voters).fill('100');
  await picture('wizard-voters');
  await button(tr.wizard.next).click();
  // A start and lengths: the dates follow while they are typed.
  const dates = page.getByRole('region', { name: tr.wizard.dates });
  await button(tr.wizard.preset_quick).click();
  await dates.getByText('15 Ocak 2027 11:20').waitFor();
  await picture('wizard-lengths');
  await page.getByLabel(tr.wizard.length_voting, { exact: true }).fill('0');
  await dates.getByText(tr.wizard.dates_none).waitFor();
  await button(tr.wizard.next).click();
  await text(tr.wizard.problem_length_voting);
  assert.equal(await page.getByLabel(tr.wizard.length_voting, { exact: true }).getAttribute('aria-invalid'), 'true');
  await page.getByLabel(tr.wizard.length_voting, { exact: true }).fill('2');
  await page.getByLabel(tr.wizard.length_voting_unit).selectOption('hours');
  await dates.getByText('15 Ocak 2027 13:15').waitFor();
  // The summary has waited too long: the dates move, and the person sees them again.
  await button(tr.wizard.next).click();
  await text(tr.wizard.summary);
  await context.clock.setFixedTime((NOW + 400) * 1000);
  await button(tr.wizard.create).click();
  await text(tr.wizard.problem_moved);
  assert.equal(sent('/v1/admin/drafts').filter((r) => r.method === 'POST').length, 0);

  // Or every date typed. They begin with the worked-out ones, and a wrong one is marked.
  await button(tr.wizard.by_dates).click();
  assert.equal(await page.getByLabel(tr.schedule.voting_start).inputValue(), '2027-01-15T11:22');
  await page.getByLabel(tr.schedule.registration_cutoff).fill('2027-01-16T11:00');
  await button(tr.wizard.next).click();
  await text(tr.wizard.problem_preparation_early);
  assert.deepEqual(await page.locator('[aria-invalid=true]').evaluateAll((all) => all.map((i) => i.labels[0].textContent)), [tr.schedule.preparation_start]);
  for (const [key, time] of [['registration_cutoff', '12:00'], ['preparation_start', '12:00'], ['preparation_end', '13:00'], ['voting_start', '13:30'], ['voting_end', '14:00']]) {
    await page.getByLabel(tr.schedule[key]).fill(`2027-01-15T${time}`);
  }
  await picture('wizard-schedule');
  await button(tr.wizard.next).click();
  await text(tr.wizard.summary);
  await text('15 Ocak 2027 13:30');
  await picture('wizard-summary');
  await button(tr.wizard.create).click();
  await heading('Yeni kurul');
  await text(tr.draft.not_published);

  const [{ body }] = sent('/v1/admin/drafts').filter((r) => r.method === 'POST');
  assert.deepEqual(body.candidates.map((c) => c.name), ['İki', 'Bir']);
  for (const { image } of body.candidates) {
    const bytes = Buffer.from(image, 'base64');
    assert.ok(bytes.length < 100_000, `${bytes.length}`);
    assert.deepEqual([...bytes.subarray(0, 3)], [0xff, 0xd8, 0xff]);
  }
  // The drawn picture is a new one: nothing else of the chosen file goes along.
  assert.notDeepEqual(Buffer.from(body.candidates[1].image, 'base64'), readFileSync(CAT));
  assert.deepEqual(body.voter_criteria, { min_age: 18, max_age: null, provinces: [6] });
  assert.equal(body.tree_depth, 7);
  assert.equal(body.schedule.voting_start, Date.UTC(2027, 0, 15, 10, 30) / 1000);
  clean();
});

test('with the development key a new election starts as a quick trial', async () => {
  const start = async (length) => {
    await button(tr.elections.new).click();
    await page.getByLabel(tr.wizard.name, { exact: true }).fill('Deneme');
    const names = page.getByLabel(tr.wizard.candidate_name, { exact: true });
    await names.nth(0).fill('Bir');
    await names.nth(1).fill('İki');
    await button(tr.wizard.next).click();
    await button(tr.wizard.next).click();
    assert.equal(await page.getByLabel(tr.wizard.length_voting, { exact: true }).inputValue(), length.amount);
    assert.equal(await page.getByLabel(tr.wizard.length_voting_unit).inputValue(), length.unit);
  };
  await start(PRESETS.day.voting);
  await open({ change: { trial: true } });
  await start(PRESETS.quick.voting);
  clean();
});

test('before an election is signed, every picture stands with its candidate\'s name', async () => {
  fake.world.prepare.images = [{ number: 1, name: 'Ayşe <b>Yılmaz</b>', data: readFileSync(CAT).toString('base64') }];
  await card('Taslak oylama').click();
  await button(tr.sign.open_election).click();
  await dialog().locator('.pictures li', { hasText: '1. Ayşe <b>Yılmaz</b>' }).locator('img').waitFor();
  clean();
});

test('a draft is thrown away only after a second thought', async () => {
  await card('Taslak oylama').click();
  await button(tr.draft.discard).click();
  assert.equal(sent(`/v1/admin/drafts/${IDS.draft}/discard`).length, 0);
  await page.getByLabel(tr.draft.discard_sure).check();
  await button(tr.draft.discard).click();
  await heading(tr.home.title);
  await card('Sayılan oylama').waitFor();
  assert.equal(await card('Taslak oylama').count(), 0);
  clean();
});

test('a signature: checked content first, then one button; the browser sends only the confirmation', async () => {
  const w = fake.world;
  w.prepare.steps = [{ step: 'checking' }, { step: 'downloading', done: 3, files: 9 }, { step: 'verifying', last: 'group 2' }];
  w.outcomes = [{ state: 'locked' }, { state: 'signed' }];
  w.onSigned = () => (w.elections[2].gates.result = 'signed');
  await card('Sayılan oylama').click();
  await text(tr.gates.result_waiting);
  await button(tr.sign.open_result).click();
  await text('3 / 9');
  await text(tr.sign.verifying);
  await dialog().locator('.line.warning').waitFor();
  await picture('sign-result');
  await button(tr.sign.confirm_result).click();
  // The key is locked: the same content stays, and the same button works after the password.
  await text(tr.sign.locked);
  await button(tr.sign.confirm_result).click();
  await staysOpen(tr.sign.signed_result, page.locator('.gate').nth(2).getByText(tr.gates.signed));
  const confirmed = sent('/v1/local/sign/confirm');
  assert.equal(confirmed.length, 2);
  for (const { body } of confirmed) assert.deepEqual(Object.keys(body).sort(), ['confirmation', 'v']);
  assert.equal(confirmed[0].body.confirmation, confirmed[1].body.confirmation);
  assert.equal(await button(tr.sign.open_result).count(), 0);
  clean();
});

test('what must not be signed has no button; a used confirmation says so; a failure can be repeated', async () => {
  const w = fake.world;
  w.prepare.refused = 'ispat geçersiz: grup 3';
  await card('Sayılan oylama').click();
  await button(tr.sign.open_result).click();
  await text('ispat geçersiz: grup 3');
  assert.equal(await button(tr.sign.confirm_result).count(), 0);
  w.prepare.refused = null;
  w.outcomes = [{ state: 'gone' }, { state: 'failed', message: 'voting-server: 503', half: false, ends_at: null }];
  await button(tr.sign.again).click();
  await button(tr.sign.confirm_result).click();
  await text(tr.sign.gone);
  await button(tr.sign.again).click();
  await button(tr.sign.confirm_result).click();
  await text('voting-server: 503');
  await button(tr.sign.cancel).click();
  await dialog().waitFor({ state: 'detached' });
  // Nothing was signed: the election still waits.
  await text(tr.gates.result_waiting);
  // A confirmation that runs out while the window is open takes the button away.
  await button(tr.sign.open_result).click();
  await button(tr.sign.confirm_result).waitFor();
  await context.clock.setFixedTime((NOW + 301) * 1000);
  await text(tr.sign.run_out);
  assert.equal(await button(tr.sign.confirm_result).count(), 0);
  clean();
});

test('an early end asks for a notice time; a half-sent one is signed again with the same time', async () => {
  const w = fake.world;
  w.outcomes = [{ state: 'failed', message: 'voting-server: 503', half: true, ends_at: NOW + 600 }];
  w.onSigned = () => (w.elections[0].preparation_end = NOW + 600);
  await openElection('Hazırlanan oylama');
  await page.getByText(tr.early_end.title).click();
  await page.getByLabel(tr.early_end.notice).selectOption('10');
  await button(tr['sign']['open_preparation-end']).click();
  await picture('sign-early-end');
  await button(tr['sign']['confirm_preparation-end']).click();
  await text(tr.sign.half);
  await button(tr.sign.again).click();
  await button(tr['sign']['confirm_preparation-end']).click();
  await staysOpen(tr['sign']['signed_preparation-end'], page.getByText(tr.election.ended_early));
  const asked = sent(`/v1/local/sign/preparation-end/${IDS.preparation}/prepare`).map((r) => [r.body.lang, r.body.ends_at]);
  assert.deepEqual(asked, [['tr', NOW + 600], ['tr', NOW + 600]]);
  // It can be decided once.
  assert.equal(await page.getByText(tr.early_end.title).count(), 0);
  clean();
});

test('a signed result replaces the count, and a difference between them is an alarm', async () => {
  const w = fake.world;
  w.elections[2].phase = 'final';
  w.tally.signed = { statement: { tally: [4, 2, 1], eligible: 8, commitments: 8, valid_ballots: 7 }, signature: 'x' };
  w.tally.survey = { confirm: 5, dispute: 1 };
  await card('Sayılan oylama').click();
  await button(tr.election.open_result).click();
  await text(tr.result.official);
  // The survey's totals, and that someone disputes.
  await text(tr.result.survey_disputed);
  await picture('official');
  assert.equal(await page.locator('.notice.danger').count(), 0);
  // Two files, made in the browser.
  const save = async (name) => {
    const [file] = await Promise.all([page.waitForEvent('download'), button(name).click()]);
    return [file.suggestedFilename(), readFileSync(await file.path(), 'utf8')];
  };
  const [csvName, csv] = await save(tr.result.download_csv);
  assert.equal(csvName, 'result-04040404.csv');
  assert.deepEqual(csv.slice(1).split('\r\n'), ['"Sıra";"Seçenek";"Oy"', '1;"Ayşe <b>Deneme</b>";4', '2;"Can Örnek";2', ';"Boş oy";1', '']);
  const [jsonName, json] = await save(tr.result.download_json);
  assert.equal(jsonName, 'result-04040404.json');
  assert.deepEqual(JSON.parse(json), w.tally.signed);
  await button('← Sayılan oylama').click();
  w.tally.unofficial = [5, 1, 1];
  await button(tr.election.open_result).click();
  await page.getByRole('alert').getByText(tr.result.differs).waitFor();
  assert.deepEqual(await page.locator('tbody td:nth-of-type(1)').allTextContents(), ['4', '2', '1']);
  clean();
});

test('an election report opens from the list of reports', async () => {
  await button(tr.app.reports).click();
  await page.locator('tr', { hasText: 'Sayılan oylama' }).getByRole('button', { name: tr.reports.open, exact: true }).click();
  await heading(tr.reports.report_title);
  await text(`0x${'0b'.repeat(32)}`);
  assert.equal(sent(`/v1/admin/elections/${IDS.counting}/report`).length, 1);
  await picture('report');
  clean();
});

test('what cannot be read is said, and that there is nothing to warn of is said too', async () => {
  await open({ change: { drafts: [], jobs: [], walletsFail: true } });
  await text(tr.home.unread_wallets);
  assert.equal(await page.getByText(tr.home.no_alerts).count(), 0);
  await open({ change: { drafts: [], jobs: [], noLow: true } });
  await text(tr.home.no_alerts);
  assert.equal(await page.locator('.notice').count(), 0);
  clean();
});

test('the list is searched and filtered, and "back" finds the search again', async () => {
  await button(tr.app.elections).click();
  await card('Taslak oylama').waitFor();
  const names = () => page.locator('.card strong').allTextContents();
  const search = page.getByLabel(tr.elections.search, { exact: true });
  await search.fill('HAZIRLIGI');
  await card('Süren oylama').waitFor({ state: 'detached' });
  assert.deepEqual(await names(), ['Hazırlığı bekleyen oylama']);
  await card('Hazırlığı bekleyen').click();
  await heading('Hazırlığı bekleyen oylama');
  await button(`← ${tr.app.elections}`).click();
  await card('Hazırlığı bekleyen').waitFor();
  assert.equal(await search.inputValue(), 'HAZIRLIGI');
  assert.deepEqual(await names(), ['Hazırlığı bekleyen oylama']);
  await search.fill('yok böyle bir şey');
  await text(tr.elections.not_found);
  await search.fill('');
  const show = page.getByLabel(tr.elections.show, { exact: true });
  const expected = { waiting: ['Taslak oylama', 'Sayılan oylama'], open: ['Hazırlanan oylama', 'Süren oylama'], finished: ['Sayılan oylama'] };
  for (const [value, shown] of Object.entries(expected)) {
    await show.selectOption(value);
    assert.deepEqual(await names(), shown, value);
  }
  await picture('filter');
  clean();
});

test('the timeline of an election, and the audit log with its filters and older pages', async () => {
  await openElection('Süren oylama');
  const steps = page.locator('.timeline li');
  await steps.first().waitFor();
  const { audit } = tr;
  const words = (await steps.locator('> span').allTextContents()).map((s) => s.replace(/ \(.*/, ''));
  assert.deepEqual(words, [
    audit.action_create_draft, audit.phase.replace('{phase}', tr.phase.preparation), audit.action_end_preparation,
    audit.action_voting_tree_frozen, audit.action_sign_voting_root, audit.planned.replace('{what}', tr.schedule.voting_end),
  ]);
  assert.equal(await page.locator('.timeline .planned').count(), 1);
  await picture('timeline');

  // From there to the same entries in the log, with the filter set.
  await button(audit.open).click();
  await heading(audit.title);
  const rows = page.locator('tbody tr');
  await rows.nth(4).waitFor();
  assert.equal(await rows.count(), 5);
  const [election, action] = [audit.election, audit.action].map((label) => page.getByLabel(label, { exact: true }));
  assert.equal(await election.inputValue(), IDS.voting);
  assert.deepEqual((await rows.nth(1).locator('td').allTextContents()).slice(1), [audit.action_voting_tree_frozen, audit.system, 'Süren oylama']);
  await action.selectOption('sign_voting_root');
  await rows.nth(1).waitFor({ state: 'detached' });
  // The table may be empty for a moment while the filtered page comes.
  await rows.first().waitFor();
  assert.equal(await rows.count(), 1);

  // Everything, page by page.
  await election.selectOption('');
  await action.selectOption('');
  await rows.nth(99).waitFor();
  assert.equal(await rows.count(), 100);
  await button(audit.older).click();
  await rows.nth(129).waitFor();
  assert.equal(await rows.count(), 130);
  assert.equal(await button(audit.older).count(), 0);
  assert.equal(sent('/v1/admin/audit').filter((r) => r.query.startsWith('before')).at(-1).query, 'before=31');
  // Another administration's key is shown as it is; a deleted draft has an id and no way to it.
  assert.match(await rows.last().textContent(), /(06){32}(08){32}/);
  assert.equal(await rows.last().locator('button').count(), 0);
  clean();
});

test('a copied election brings its content and pictures, and no date', async () => {
  const w = fake.world;
  const old = w.elections[2].manifest;
  const cat = readFileSync(CAT).toString('base64');
  const [first, second] = old.candidates;
  w.published.push({ manifest: { ...old, candidates: [{ ...first, image: 'digest' }, second] }, images: [{ number: 1, data: cat }] });
  await card('Sayılan oylama').click();
  await button(tr.election.copy).click();
  await text(tr.wizard.copied.replace('{name}', 'Sayılan oylama'));
  assert.equal(await page.getByText(tr.wizard.copied_no_pictures).count(), 0);
  const name = page.getByLabel(tr.wizard.name, { exact: true });
  assert.equal(await name.inputValue(), 'Sayılan oylama');
  await page.locator('fieldset img').waitFor();
  await picture('copy');
  await name.fill('Yeni dönem');
  await button(tr.wizard.next).click();
  assert.equal(await page.getByLabel('34 İstanbul').isChecked(), true);
  assert.equal(await page.getByLabel(tr.wizard.max_voters).inputValue(), '16');
  await button(tr.wizard.next).click();
  assert.equal(await page.getByLabel(tr.wizard.start_date).inputValue(), '');
  await button(tr.wizard.next).click();
  await text(tr.wizard.problem_start_missing);
  await button(tr.wizard.preset_quick).click();
  await button(tr.wizard.next).click();
  await button(tr.wizard.create).click();
  await heading('Yeni dönem');
  const [{ body }] = sent('/v1/admin/drafts').filter((r) => r.method === 'POST');
  // The picture as it was published, not drawn again.
  assert.deepEqual(body.candidates.map((c) => c.image === cat), [true, false]);
  assert.deepEqual(body.voter_criteria, { min_age: 18, max_age: null, provinces: [6, 34] });
  clean();

  // An election that was not prepared in the panel has no draft: its manifest only names the picture.
  w.published = [];
  first.image = 'digest';
  await openElection('Sayılan oylama');
  await button(tr.election.copy).click();
  await text(tr.wizard.copied_no_pictures);
  assert.deepEqual(problems.filter((p) => !/404/.test(p)), []);
});

test('a BabyBear⁸ election: the wizard asks for it, the content says it, the result rests on the recount', async () => {
  await button(tr.elections.new).click();
  await page.getByLabel(tr.wizard.name, { exact: true }).fill('Geniş kurul');
  const names = page.getByLabel(tr.wizard.candidate_name, { exact: true });
  await names.nth(0).fill('Bir');
  await names.nth(1).fill('İki');
  await button(tr.wizard.next).click();
  // BabyBear⁴ unless the person chooses otherwise; each choice says what it means.
  const profile = (name) => page.getByRole('radio', { name: new RegExp(`^${name}`) });
  assert.equal(await profile('BabyBear⁴').isChecked(), true);
  await text(tr.wizard.profile_babybear8);
  await profile('BabyBear⁸').check();
  await picture('wizard-profile');
  await button(tr.wizard.next).click();
  await button(tr.wizard.preset_quick).click();
  await button(tr.wizard.next).click();
  await text(tr.wizard.summary);
  await text('BabyBear⁸');
  await text(tr.manifest.count_recount);
  await button(tr.wizard.create).click();
  await heading('Geniş kurul');
  await text('BabyBear⁸');
  const [{ body }] = sent('/v1/admin/drafts').filter((r) => r.method === 'POST');
  assert.equal(body.proof_profile, 'babybear8');

  // A published one: its content, its result packet on Arweave and what its signed result rests on.
  const w = fake.world;
  const counted = w.elections[2];
  counted.manifest.proof_profile = 'babybear8';
  counted.phase = 'final';
  counted.publication.items.push({ kind: 'aggregate-proof', sha256: '0a'.repeat(32), arweave_id: 'arweave-id-2' });
  w.tally.signed = { statement: { tally: [4, 2, 1], eligible: 8, commitments: 8, valid_ballots: 7 }, signature: 'x' };
  await button(tr.app.elections).click();
  await card('Sayılan oylama').click();
  await text(`${tr.kind['result-packet']} (Arweave)`);
  assert.equal(await page.getByText(`${tr.kind['aggregate-proof']} (Arweave)`).count(), 0);
  await page.getByText(tr.election.content).click();
  await text(tr.manifest.count_recount);
  await button(tr.election.open_result).click();
  await text(tr.result.official_recount);
  assert.equal(await page.getByText(tr.result.official, { exact: true }).count(), 0);
  await picture('wide-result');
  clean();
});
