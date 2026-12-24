#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Puts together what the voter's worker runs from, as static files in one folder: the wasm package
// (`make wasm-pkg`), the modules of src/core and the built-in settings. The worker loads them by URL, so
// no bundler touches the code that handles the secret.
//
// Usage: node apps/voter-web/scripts/build-core.mjs [--config FILE] [--out DIR] [--wasm DIR]
//   --config  the settings (src/core/config.mjs). Default: apps/voter-web/voter-config.json; in development
//             `devtool voter-config --out apps/voter-web/voter-config.json` writes it. Without a valid file
//             the build stops: an application without its trust anchors must not exist.
//   --out     default: apps/voter-web/public/voter
//   --wasm    default: target/wasm-pkg/web

import { copyFileSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { parseConfig } from '../src/core/config.mjs';

const APP = fileURLToPath(new URL('..', import.meta.url));
const ROOT = resolve(APP, '../..');
const WASM_FILES = ['zk_pqc_voting_wasm.js', 'zk_pqc_voting_wasm_bg.wasm'];
/** src/core modules the page uses, not the worker. */
const PAGE_ONLY = ['groups.mjs', 'journey.mjs', 'session.mjs'];

/** Writes the folder `out` for the settings `config` (an object). */
export function buildCore({ config, out, wasm = join(ROOT, 'target/wasm-pkg/web') }) {
  // The same check the worker makes when it starts: a bad file stops the build, not the voter.
  parseConfig(config);
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  for (const f of WASM_FILES) copyFileSync(join(wasm, f), join(out, f));
  const core = join(APP, 'src/core');
  for (const f of readdirSync(core)) {
    if (f.endsWith('.mjs') && !PAGE_ONLY.includes(f)) copyFileSync(join(core, f), join(out, f));
  }
  writeFileSync(join(out, 'voter-config.json'), `${JSON.stringify(config, null, 2)}\n`);
}

function main() {
  const { values } = parseArgs({
    options: {
      config: { type: 'string', default: join(APP, 'voter-config.json') },
      out: { type: 'string', default: join(APP, 'public/voter') },
      wasm: { type: 'string' },
    },
  });
  let config;
  try {
    config = JSON.parse(readFileSync(values.config, 'utf8'));
    parseConfig(config);
  } catch {
    console.error(`build-core: ${values.config} is missing or not valid.`);
    console.error('  development: target/release/devtool voter-config --out apps/voter-web/voter-config.json');
    process.exit(1);
  }
  buildCore({ config, out: values.out, ...(values.wasm && { wasm: values.wasm }) });
  console.log(values.out);
}

if (import.meta.filename === resolve(process.argv[1] ?? '')) main();
