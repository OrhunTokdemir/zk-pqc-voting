// SPDX-License-Identifier: MIT OR Apache-2.0
//
// `make e2e-web`, at its end: every service of the election is stopped (scripts/e2e), and the verifier page
// checks the election in a browser from Anvil and ArLocal alone, with the guest voter's link and the
// receipt the voter application saved. The voter's N_e is in no request.
//
// Environment (set by scripts/e2e): E2E_VERIFIER, the page; E2E_RUN, devtool's run folder; E2E_ELECTION,
// the election's id; E2E_ALLOWED, the gateway and the node (space-separated).

import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import playwright from 'playwright';
import m from '../messages/tr.json' with { type: 'json' };

const { E2E_VERIFIER: origin, E2E_RUN: run, E2E_ELECTION: election, E2E_ALLOWED: allowed = '', SCREENSHOTS } = process.env;
const MINUTE = 60_000;

let browser;
before(async () => {
  browser = await playwright[process.env.BROWSER ?? 'chromium'].launch();
});
after(() => browser?.close());

test('with every service stopped, the voter verifies the election and finds their ballot in the browser', { timeout: 10 * MINUTE }, async () => {
  // The browser's own receipt; without a guest, a fake voter's.
  const file = ['guest-receipt.json', 'receipt.json'].map((f) => join(run, f)).find(existsSync);
  assert.ok(file, 'no receipt in the run folder');
  const bytes = readFileSync(file);
  const { statement } = JSON.parse(bytes);
  assert.equal(statement.election_id, election);

  const context = await browser.newContext({ locale: 'tr-TR', viewport: { width: 900, height: 1000 } });
  const page = await context.newPage();
  const problems = [];
  const requests = [];
  page.on('console', (e) => e.type() === 'error' && problems.push(e.text()));
  page.on('pageerror', (e) => problems.push(String(e)));
  context.on('request', (r) => requests.push([r.url(), r.postData() ?? '', JSON.stringify(r.headers())]));

  await page.goto(`${origin}/verify#e=${election}&n=${statement.nullifier}`);
  await page.waitForURL(`${origin}/verify`, { timeout: 5_000 });
  await page.getByText(m.summary.valid, { exact: true }).waitFor({ timeout: 5 * MINUTE });
  await page.getByText(/^Oyunuz sayılan oylar listesinde: /).waitFor();
  await page.getByLabel(m.verify.receipt).setInputFiles({ name: 'receipt.json', mimeType: 'application/json', buffer: bytes });
  await page.getByText(/^Fişiniz oylama sunucusunca imzalanmış ve oyunuz listede: /).waitFor();
  if (SCREENSHOTS) await page.screenshot({ path: join(SCREENSHOTS, 'verifier.png'), fullPage: true });

  // Only the page itself, the gateway and the node were asked, and none of them saw the N_e.
  const origins = [origin, ...allowed.split(' ').filter(Boolean)].map((o) => new URL(o).origin);
  // The worker's requests are seen too: otherwise this check would pass by seeing nothing.
  assert.ok(requests.some(([url]) => url.endsWith('/graphql')), 'no request of the worker was seen');
  for (const [url, ...rest] of requests) {
    assert.ok(origins.includes(new URL(url).origin), url);
    assert.ok(![url, ...rest].some((part) => part.includes(statement.nullifier)), `the N_e in a request to ${url}`);
  }
  assert.deepEqual(problems, []);
  await context.close();
});
