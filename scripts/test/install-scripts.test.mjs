// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Which npm packages may run a script while they are installed (docs/decisions.md, "Faz 15", "ArLocal
// uyarıları ve Turbo SDK zinciri").
//
// An install script is foreign code that runs on the developer's machine and in CI. npm 12 blocks one that
// nobody decided on, but npm 11 (it comes with Node 24, also in CI) only warns and runs it. So every package
// that has one is named in `allowScripts` of the package.json next to its lock file: `false`, or an exact
// version set to `true`. A new package with a script fails here until someone decides.

import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { ROOT } from './helpers.mjs';

/** The two separate npm trees, with the scripts that are allowed to run. */
const TREES = [
  { folder: '.', allowed: [] },
  { folder: 'tools/arlocal', allowed: ['sqlite3@5.1.7'] },
];

const readJson = (path) => JSON.parse(readFileSync(join(ROOT, path), 'utf8'));

for (const { folder, allowed } of TREES) {
  test(`${folder}: every package with an install script has a decision, and only the known ones may run it`, () => {
    const decisions = readJson(join(folder, 'package.json')).allowScripts ?? {};
    assert.deepEqual(Object.keys(decisions).filter((k) => decisions[k] === true), allowed);

    const { packages } = readJson(join(folder, 'package-lock.json'));
    const undecided = Object.entries(packages)
      .filter(([, p]) => p.hasInstallScript)
      .map(([path, p]) => ({ name: path.split('node_modules/').at(-1), version: p.version }))
      .filter(({ name, version }) => decisions[name] !== false && decisions[`${name}@${version}`] !== true)
      .map(({ name, version }) => `${name}@${version}`);
    assert.deepEqual(undecided, [], 'decide with `npm install-scripts deny <package>` (or approve)');
  });
}

test("bigint-buffer's native code is not built: its unpatched overflow (GHSA-3gc7-fjrx-p6mg) is only there", () => {
  // The package comes with the Turbo SDK (Solana tokens, which the writer does not use). Without the native
  // part it converts in plain JavaScript.
  assert.ok(!existsSync(join(ROOT, 'node_modules/bigint-buffer/build')));
});
