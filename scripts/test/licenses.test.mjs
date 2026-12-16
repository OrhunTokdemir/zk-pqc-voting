// SPDX-License-Identifier: MIT OR Apache-2.0

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { EXCEPTIONS, OVERRIDES, analyzeLock, checkPolicy, licenseAllowed, resolveDep, run } from '../licenses.mjs';
import { ROOT } from './helpers.mjs';

test('licenseAllowed handles SPDX OR / AND expressions', () => {
  assert.equal(licenseAllowed('MIT'), true);
  assert.equal(licenseAllowed('(MIT OR GPL-3.0-only)'), true);
  assert.equal(licenseAllowed('MIT AND BSD-3-Clause'), true);
  assert.equal(licenseAllowed('MIT AND GPL-3.0-only'), false);
  assert.equal(licenseAllowed('GPL-3.0-only'), false);
  assert.equal(licenseAllowed('BlueOak-1.0.0'), true);
  assert.equal(licenseAllowed('CC-BY-4.0'), false);
  assert.equal(licenseAllowed(null), false);
});

/** A small synthetic lockfile: root + two workspaces, hoisted and nested packages. */
const lock = {
  packages: {
    '': { name: 'root', devDependencies: { lint: '1' }, workspaces: ['apps/web', 'services/arweave-writer'] },
    'apps/web': { name: '@x/web', dependencies: { shared: '1' } },
    'services/arweave-writer': { name: '@x/arweave-writer', dependencies: { turbo: '1', shared: '1' } },
    'node_modules/@x/web': { resolved: 'apps/web', link: true },
    'node_modules/@x/arweave-writer': { resolved: 'services/arweave-writer', link: true },
    'node_modules/lint': { version: '1.0.0', license: 'BlueOak-1.0.0', dependencies: { tiny: '2' } },
    'node_modules/lint/node_modules/tiny': { version: '2.0.0', license: 'ISC' },
    'node_modules/tiny': { version: '1.0.0', license: 'MIT' },
    'node_modules/shared': { version: '1.0.0', license: 'MIT' },
    'node_modules/turbo': { version: '1.0.0', license: 'Apache-2.0', dependencies: { 'stream-tx': '1' }, optionalDependencies: { fsevents: '2' } },
    'node_modules/stream-tx': { version: '1.0.0', license: 'GPL-3.0-only' },
  },
};

test('resolveDep follows Node lookup (nested first, then hoisted)', () => {
  assert.equal(resolveDep(lock.packages, 'node_modules/lint', 'tiny'), 'node_modules/lint/node_modules/tiny');
  assert.equal(resolveDep(lock.packages, 'apps/web', 'shared'), 'node_modules/shared');
  assert.equal(resolveDep(lock.packages, '', '@x/web'), 'apps/web');
  assert.equal(resolveDep(lock.packages, '', 'missing'), null);
});

test('GPL is accepted only when reachable solely from arweave-writer', () => {
  const a = analyzeLock(lock);
  assert.deepEqual(a.problems, []); // fsevents is optional
  assert.deepEqual(checkPolicy(a.packages), []);
  const shared = structuredClone(lock);
  shared.packages['apps/web'].dependencies['stream-tx'] = '1';
  const bad = checkPolicy(analyzeLock(shared).packages);
  assert.equal(bad.length, 1);
  assert.match(bad[0], /stream-tx@1\.0\.0: GPL-3\.0-only \(used by .*apps\/web/);
});

test('a missing license field is a violation', () => {
  const l = structuredClone(lock);
  delete l.packages['node_modules/shared'].license;
  assert.match(checkPolicy(analyzeLock(l).packages).join('\n'), /shared@1\.0\.0: no license field/);
});

test('the approved overrides: what the two unlabelled Turbo SDK packages\' LICENSE files say', () => {
  assert.deepEqual(OVERRIDES, { 'arweave-stream-tx': 'GPL-3.0-only', 'text-encoding-utf-8': 'Unlicense' });
  // A GPL override still counts as GPL: allowed only behind arweave-writer.
  const l = structuredClone(lock);
  l.packages['node_modules/arweave-stream-tx'] = { version: '1.1.0' };
  l.packages['apps/web'].dependencies['arweave-stream-tx'] = '1';
  assert.match(checkPolicy(analyzeLock(l).packages).join('\n'), /arweave-stream-tx@1\.1\.0: GPL-3\.0-only \(used by .*apps\/web/);
});

test('the approved exceptions hold for the named package and its one license only', () => {
  const pkg = (name, license) => ({ name, license, version: '1.0.0', importers: new Set(['apps/web']) });
  const refused = (name, license) => checkPolicy([pkg(name, license)]).length === 1;
  assert.equal(refused('caniuse-lite', 'CC-BY-4.0'), false);
  assert.equal(refused('@img/sharp-libvips-linux-x64', 'LGPL-3.0-or-later'), false);
  assert.equal(refused('@img/sharp-wasm32', 'Apache-2.0 AND LGPL-3.0-or-later AND MIT'), false);
  // Another package with the same license, or a listed package that changed its license.
  assert.equal(refused('other-data', 'CC-BY-4.0'), true);
  assert.equal(refused('@img/sharp-libvips-new-platform', 'LGPL-3.0-or-later'), true);
  assert.equal(refused('caniuse-lite', 'LGPL-3.0-or-later'), true);
  assert.equal(refused('@img/sharp-wasm32', 'GPL-3.0-only'), true);
  assert.deepEqual([...new Set(EXCEPTIONS.values())].sort(), ['CC-BY-4.0', 'LGPL-3.0-or-later']);
});

test('the repository passes the license check', () => {
  const { problems } = run({ root: ROOT, out: () => {} });
  assert.deepEqual(problems, []);
});
