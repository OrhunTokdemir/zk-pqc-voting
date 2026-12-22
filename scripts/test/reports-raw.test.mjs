// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The archives of raw measurement files (scripts/reports-raw.mjs): nothing is lost, nothing is overwritten, and git
// holds only the archives.

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { ARCHIVE, archived, pack, RAW, rawFiles, unpack } from '../reports-raw.mjs';
import { ROOT } from './helpers.mjs';

function folder(t, files) {
  const dir = mkdtempSync(join(tmpdir(), 'zkv-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const [name, text] of Object.entries(files)) {
    mkdirSync(dirname(join(dir, name)), { recursive: true });
    writeFileSync(join(dir, name), text);
  }
  return dir;
}

test('raw files come back byte for byte; other files are not packed', (t) => {
  const files = { 'timings.csv': 'a,1\n', 'run 1/metrics.txt': 'x\n\n', 'run 1/deep/heat.txt': '', 'summary.md': '# s\n' };
  const dir = folder(t, files);
  assert.equal(pack(dir), 3);
  assert.deepEqual(archived(dir).sort(), ['run 1/deep/heat.txt', 'run 1/metrics.txt', 'timings.csv']);
  const first = readFileSync(join(dir, ARCHIVE));
  for (const f of rawFiles(dir)) rmSync(join(dir, f));
  assert.equal(unpack(dir), 3);
  for (const [name, text] of Object.entries(files)) assert.equal(readFileSync(join(dir, name), 'utf8'), text);
  pack(dir);
  assert.deepEqual(readFileSync(join(dir, ARCHIVE)), first, 'the same files give the same archive');
});

test('a file that is there is not overwritten; packing again keeps what only the archive held', (t) => {
  const dir = folder(t, { 'a/timings.csv': 'old\n', 'b/timings.csv': 'b\n' });
  pack(dir);
  writeFileSync(join(dir, 'a/timings.csv'), 'mine\n');
  rmSync(join(dir, 'b/timings.csv'));
  assert.equal(unpack(dir), 1);
  assert.equal(readFileSync(join(dir, 'a/timings.csv'), 'utf8'), 'mine\n');
  rmSync(join(dir, 'b/timings.csv'));
  assert.equal(pack(dir), 2);
  assert.equal(readFileSync(join(dir, 'b/timings.csv'), 'utf8'), 'b\n');
});

test('an archive with anything else in it is refused', (t) => {
  const dir = folder(t, { 'notes.sh': 'echo\n' });
  assert.equal(spawnSync('tar', ['-czf', join(dir, ARCHIVE), '-C', dir, 'notes.sh']).status, 0);
  rmSync(join(dir, 'notes.sh'));
  assert.throws(() => unpack(dir), /unexpected entry/);
  assert.ok(!existsSync(join(dir, 'notes.sh')));
});

test('git holds the archives and no raw file', () => {
  const tracked = spawnSync('git', ['ls-files', '-z', 'reports'], { cwd: ROOT, encoding: 'utf8' }).stdout.split('\0').filter(Boolean);
  assert.deepEqual(tracked.filter((f) => RAW.includes(f.split('/').at(-1))), [], 'run make reports-pack and commit the archive');
  const archives = tracked.filter((f) => f.endsWith(`/${ARCHIVE}`));
  assert.ok(archives.length > 0);
  for (const f of archives) assert.ok(archived(join(ROOT, dirname(f))).length > 0, f);
});
