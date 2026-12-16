#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Median times of both voter proofs and the PIN's Argon2id in real browsers, for the wasm package with and
// without simd128 (docs/METRICS.md). `make browser-measure` builds both packages and the fixture first.
// Prints a Markdown table.
//
// Usage: node apps/voter-web/browser/measure.mjs [runs] [browser,...]

import { join } from 'node:path';
import playwright from 'playwright';
import { ROOT, serveFiles } from './site.mjs';

const runs = Number(process.argv[2] ?? 11);
const browsers = (process.argv[3] ?? 'chromium,firefox').split(',');
const BUILDS = { 'simd128 off': '/plain/', 'simd128 on': '/simd/' };
const median = (a) => a.toSorted((x, y) => x - y)[a.length >> 1];

const pkg = join(ROOT, 'target/wasm-pkg');
const site = await serveFiles({
  '/': join(ROOT, 'apps/voter-web/browser/blank.html'),
  '/bench/': join(ROOT, 'apps/voter-web/browser'),
  '/plain/': join(pkg, 'web'),
  '/simd/': join(pkg, 'web-simd'),
  '/fixture.json': join(pkg, 'fixture.json'),
});
console.log(`| Browser | Build | Proof 1 (ms) | Proof 2 (ms) | Argon2id (ms) | Load (ms) |`);
console.log('|---|---|---|---|---|---|');
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    for (const [build, path] of Object.entries(BUILDS)) {
      const page = await browser.newPage();
      await page.goto(site.origin);
      const { times, error } = await page.evaluate(
        (message) =>
          new Promise((resolve) => {
            const worker = new Worker('/bench/bench-worker.mjs', { type: 'module' });
            worker.onmessage = (e) => resolve(e.data);
            worker.onerror = (e) => resolve({ error: e.message });
            worker.postMessage(message);
          }),
        { module: `${path}zk_pqc_voting_wasm.js`, fixture: '/fixture.json', runs },
      );
      if (error) throw new Error(`${name}, ${build}: ${error}`);
      const cell = (step) => median(times[step]).toFixed(0);
      console.log(
        `| ${name} ${browser.version()} | ${build} | ${cell('permit_prove')} | ${cell('ballot_prove')} | ${cell('argon2id')} | ${cell('load')} |`,
      );
      await page.close();
    }
    await browser.close();
  }
} finally {
  site.close();
}
