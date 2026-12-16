// SPDX-License-Identifier: MIT OR Apache-2.0
//
// docs/TESTS.md lists every test file with what it checks and why. A new test file without an entry, or
// an entry for a file that no longer exists, fails here (and so in CI's node job): the catalog cannot
// silently fall behind the code. The CI job summary shows each file's "Özet" line next to its tests.

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { ROOT } from './helpers.mjs';
import { parseCatalog } from '../test-summary.mjs';

// A Rust file holds tests when it has a test attribute: #[test], #[tokio::test], #[sqlx::test], ...
// (#[cfg(test)] alone does not count: `mod tests;` declarations point at the file that has them.)
// Foundry tests are the `*.t.sol` files under contracts/test (forge-std's own, inside the git submodule, are not
// files of this repository and are not listed by git ls-files). `*.e2e.mjs` needs the running system of
// `make e2e-web`, so its name keeps it out of every other run.
const RUST_TEST_ATTR = /#\[(\w+::)*test\b/;

/**
 * Not test files by name, but their results appear in a CI summary under their path, so they have an entry:
 * `scripts/e2e` (the end checks of `make e2e`, see scripts/test-summary.mjs `devtool`).
 */
const RUNS = ['scripts/e2e'];

/** The repo's test files, from git (tracked and new, not ignored): paths relative to the repo root. */
function testFiles() {
  const out = execFileSync('git', ['ls-files', '--cached', '--others', '--exclude-standard', '-z', '--', '*.rs', '*.test.mjs', '*.e2e.mjs', '*.test.js', '*.t.sol'], { cwd: ROOT, encoding: 'utf8' });
  const files = out.split('\0').filter(Boolean).filter((f) => {
    if (!f.endsWith('.rs')) return true;
    try {
      return RUST_TEST_ATTR.test(readFileSync(join(ROOT, f), 'utf8'));
    } catch {
      return false; // deleted in the working tree but still in the index
    }
  });
  return [...files, ...RUNS.filter((f) => existsSync(join(ROOT, f)))].sort();
}

const catalog = parseCatalog(readFileSync(join(ROOT, 'docs/TESTS.md'), 'utf8'));

test('every test file in the repo has an entry in docs/TESTS.md', () => {
  const missing = testFiles().filter((f) => !catalog.has(f));
  assert.deepEqual(missing, [], `add these to docs/TESTS.md (### \`path\` and an **Özet:** line): ${missing.join(', ')}`);
});

test('docs/TESTS.md lists no file that is gone or holds no tests', () => {
  const files = new Set(testFiles());
  const stale = [...catalog.keys()].filter((f) => !files.has(f));
  assert.deepEqual(stale, [], `remove or rename these entries in docs/TESTS.md: ${stale.join(', ')}`);
});

test('every entry has a one-line Özet', () => {
  const empty = [...catalog].filter(([, summary]) => !summary).map(([f]) => f);
  assert.deepEqual(empty, [], `these entries need an **Özet:** line: ${empty.join(', ')}`);
});
