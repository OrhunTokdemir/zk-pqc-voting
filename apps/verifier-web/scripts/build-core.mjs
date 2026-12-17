#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Puts together what the verifier's worker runs from, as static files in one folder: the wasm package
// (`make wasm-pkg`, target/wasm-pkg/verify), the worker's modules of src/core and the page's settings. The
// worker loads them by URL; no bundler touches the code that checks the records.
//
// Usage: node apps/verifier-web/scripts/build-core.mjs [--config FILE] [--out DIR] [--wasm DIR]
//   --config  the settings (src/core/config.mjs). Default: apps/verifier-web/verifier-config.json; in
//             development `devtool verifier-config --out apps/verifier-web/verifier-config.json` writes it.
//             Without a valid file the build stops: a verifier without its trust anchor must not exist.
//   --out     default: apps/verifier-web/public/verifier
//   --wasm    default: target/wasm-pkg/verify

import { copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { parseConfig } from '../src/core/config.mjs';

const APP = fileURLToPath(new URL('..', import.meta.url));
const ROOT = resolve(APP, '../..');
const WASM_FILES = ['zk_pqc_voting_verify_wasm.js', 'zk_pqc_voting_verify_wasm_bg.wasm'];
/** The worker's modules; link.mjs belongs to the page. */
const WORKER = ['config.mjs', 'errors.mjs', 'net.mjs', 'worker.mjs'];

/** Writes the folder `out` for the settings `config` (an object). */
export function buildCore({ config, out, wasm = join(ROOT, 'target/wasm-pkg/verify') }) {
  // The same check the worker makes when it starts: a bad file stops the build, not the reader.
  parseConfig(config);
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  for (const f of WASM_FILES) copyFileSync(join(wasm, f), join(out, f));
  for (const f of WORKER) copyFileSync(join(APP, 'src/core', f), join(out, f));
  writeFileSync(join(out, 'verifier-config.json'), `${JSON.stringify(config, null, 2)}\n`);
}

function main() {
  const { values } = parseArgs({
    options: {
      config: { type: 'string', default: join(APP, 'verifier-config.json') },
      out: { type: 'string', default: join(APP, 'public/verifier') },
      wasm: { type: 'string' },
    },
  });
  let config;
  try {
    config = JSON.parse(readFileSync(values.config, 'utf8'));
    parseConfig(config);
  } catch {
    console.error(`build-core: ${values.config} is missing or not valid.`);
    console.error('  development: target/release/devtool verifier-config --out apps/verifier-web/verifier-config.json');
    process.exit(1);
  }
  buildCore({ config, out: values.out, ...(values.wasm && { wasm: values.wasm }) });
  console.log(values.out);
}

if (import.meta.filename === resolve(process.argv[1] ?? '')) main();
