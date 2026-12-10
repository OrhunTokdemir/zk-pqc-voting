// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Rule 10: check-workflows tests itself. Every fixture under bad/ breaks exactly the rule named by its file
// name prefix ("7-run-profile.yml" → rule 7); good/ fixtures and the repo's own workflows must pass.

import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { checkWorkflow, listActions } from '../check-workflows.mjs';
import { ROOT } from './helpers.mjs';

const FIX = join(ROOT, 'scripts', 'test', 'fixtures', 'workflows');
const files = (dir) => readdirSync(dir).filter((f) => f.endsWith('.yml')).sort();

test('good fixtures pass', () => {
  for (const f of files(join(FIX, 'good'))) {
    assert.deepEqual(checkWorkflow(readFileSync(join(FIX, 'good', f), 'utf8'), f), [], f);
  }
});

test('each bad fixture is rejected for exactly its rule', () => {
  const bad = files(join(FIX, 'bad'));
  // Every rule 0–9 has at least one example.
  assert.deepEqual([...new Set(bad.map((f) => f.split('-')[0]))].sort(), ['0', '1', '2', '3', '4', '5', '6', '7', '8', '9']);
  for (const f of bad) {
    const rule = f.split('-')[0];
    const errs = checkWorkflow(readFileSync(join(FIX, 'bad', f), 'utf8'), f);
    assert.ok(errs.length > 0, `${f} should be rejected`);
    for (const e of errs) assert.match(e, new RegExp(`: rule ${rule}: `), `${f}: unexpected ${e}`);
  }
});

test('the plan\'s named examples are rejected', () => {
  const sha = 'a'.repeat(40);
  const base = (extra) => `on: push\npermissions:\n  contents: read\njobs:\n  j:\n    runs-on: ubuntu-24.04\n    timeout-minutes: 5\n    steps:\n      - uses: actions/checkout@${sha} # v1\n        with:\n          persist-credentials: false\n${extra}`;
  assert.ok(checkWorkflow(base('      - run: echo "${{ secrets.SEPOLIA_PRIVATE_KEY }}"\n'), 'x.yml').some((e) => e.includes('rule 1')));
  assert.ok(checkWorkflow(base('').replace('on: push', 'on: pull_request_target'), 'x.yml').some((e) => e.includes('rule 2')));
  assert.ok(checkWorkflow(base('      - run: echo "${{ secrets[\'SOLANA_PRIVATE_KEY\'] }}"\n'), 'x.yml').some((e) => e.includes('rule 1')));
});

test('the repository\'s own workflows pass', () => {
  const dir = join(ROOT, '.github', 'workflows');
  const wfs = existsSync(dir) ? files(dir) : [];
  assert.ok(wfs.length >= 2, 'ci.yml and guard.yml are expected');
  for (const f of wfs) assert.deepEqual(checkWorkflow(readFileSync(join(dir, f), 'utf8'), f), [], f);
});

test('listActions lists the actions in use', () => {
  const t = readFileSync(join(FIX, 'good', 'conforming.yml'), 'utf8');
  assert.deepEqual(listActions([t]), ['actions/cache', 'actions/checkout', 'actions/upload-artifact']);
});
