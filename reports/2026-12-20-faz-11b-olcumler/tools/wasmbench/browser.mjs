// SPDX-License-Identifier: MIT OR Apache-2.0
// Measurement only (phase 11b, PR 5): the harness in Chromium and Firefox (Playwright, headless), in a Web
// Worker, for the build without and with simd128. Uses the browser tests' static file server.
// node browser.mjs <plain.wasm> <simd.wasm> <runs> [browser,...]
/* global Worker */ // used inside page.evaluate, which runs in the browser
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import playwright from 'playwright';
import { ROOT, serveFiles } from '../../../../apps/voter-web/browser/site.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const [plain, simd, runsArg, list] = process.argv.slice(2);
const runs = Number(runsArg ?? 11);
const browsers = (list ?? 'chromium,firefox').split(',');
const site = await serveFiles({
  '/': join(ROOT, 'apps/voter-web/browser/blank.html'),
  '/bench/': here,
  '/plain.wasm': plain,
  '/simd.wasm': simd,
});
try {
  for (const name of browsers) {
    const browser = await playwright[name].launch();
    for (const [build, url] of [['wasm32', '/plain.wasm'], ['wasm32+simd128', '/simd.wasm']]) {
      const page = await browser.newPage();
      await page.goto(site.origin);
      const { results, error } = await page.evaluate(
        (message) =>
          new Promise((resolve) => {
            const worker = new Worker('/bench/worker.mjs', { type: 'module' });
            worker.onmessage = (e) => resolve(e.data);
            worker.onerror = (e) => resolve({ error: e.message });
            worker.postMessage(message);
          }),
        { url, runs },
      );
      if (error) throw new Error(`${name}, ${build}: ${error}`);
      for (const r of results) console.log(JSON.stringify({ runtime: `${name} ${browser.version()}`, build, ...r }));
      await page.close();
    }
    await browser.close();
  }
} finally {
  site.close();
}
