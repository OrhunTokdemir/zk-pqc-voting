// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Shared helpers for the script tests. Tests never touch the real .env or secrets/: they work in temporary
// copies of the repo files they need, with values generated at run time.

import assert from 'node:assert/strict';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');

/** Environment without the CI markers (tests that exercise the non-CI path). */
export const NO_CI = { ...process.env, CI: '', GITHUB_ACTIONS: '' };
/** Environment with the CI markers. */
export const WITH_CI = { ...process.env, CI: 'true', GITHUB_ACTIONS: 'true' };

/** Temporary directory holding copies of `files` (paths relative to the repo root). Removed by `cleanup()`. */
export function tempRoot(files = ['.env.example', '.env.ci', 'rust-toolchain.toml', 'scripts/tool-versions']) {
  const dir = mkdtempSync(join(tmpdir(), 'zkv-test-'));
  for (const f of files) {
    mkdirSync(dirname(join(dir, f)), { recursive: true });
    cpSync(join(ROOT, f), join(dir, f));
  }
  return { dir, cleanup: () => rmSync(dir, { recursive: true, force: true }) };
}

/**
 * Fails if `output` contains any secret, or any `window`-character slice of one (so that a truncated or
 * partially masked value is caught too).
 */
export function assertNoLeak(output, secrets, window = 10) {
  for (const [label, value] of Object.entries(secrets)) {
    const v = String(value);
    if (!v) continue;
    assert.ok(!output.includes(v), `${label} leaked in full`);
    for (let i = 0; i + window <= v.length; i += 1) {
      const slice = v.slice(i, i + window);
      if (output.includes(slice)) assert.fail(`${label} leaked partially (offset ${i})`);
    }
  }
}
