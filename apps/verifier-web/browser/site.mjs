// SPDX-License-Identifier: MIT OR Apache-2.0
//
// What the verifier page's browser tests run against: the built page on a loopback port, and the public
// records of an election as a child process (crates/verify/examples/records_fixture.rs): an Arweave gateway
// and an Ethereum node, with no service of an election behind them.

import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { cpSync, existsSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { buildCore } from '../scripts/build-core.mjs';
import { OUT } from '../scripts/headers.mjs';
import { serve } from '../scripts/serve.mjs';

export const ROOT = resolve(fileURLToPath(new URL('../../..', import.meta.url)));

/** Starts the records. They end when this process does, or with `close()`. */
export async function startRecords(binary = join(ROOT, 'target/debug/examples/records_fixture')) {
  if (!existsSync(binary)) {
    throw new Error(`${binary} is missing: cargo build -p zk-pqc-voting-verify --features aws-lc --example records_fixture`);
  }
  const child = spawn(binary, { stdio: ['pipe', 'pipe', 'inherit'] });
  const [line] = await once(createInterface({ input: child.stdout }), 'line');
  const info = JSON.parse(line);
  return {
    ...info,
    /** Publishes another version of the election (records_fixture.rs, `SCENARIOS`). */
    async publish(scenario) {
      const response = await fetch(`${info.addresses.control}/records`, { method: 'POST', body: scenario });
      if (response.status !== 200) throw new Error(`records_fixture refused ${scenario}: ${await response.text()}`);
    },
    close: () => child.stdin.end(),
  };
}

/**
 * Serves the built page (`make verifier-web`) with these settings: a copy of its files whose `verifier/`
 * folder has `config`. The headers follow the settings, as in a real installation.
 */
export async function servePage(config) {
  if (!existsSync(join(OUT, 'index.html'))) throw new Error(`${OUT} is missing: make verifier-web`);
  const folder = mkdtempSync(join(tmpdir(), 'zkv-verifier-'));
  cpSync(OUT, folder, { recursive: true });
  buildCore({ config, out: join(folder, 'verifier') });
  const site = await serve({ out: folder });
  return {
    origin: site.origin,
    close() {
      site.close();
      rmSync(folder, { recursive: true, force: true });
    },
  };
}
