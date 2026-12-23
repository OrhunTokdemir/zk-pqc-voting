// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The raw measurement files under reports/ (every single timing, every sample of a run) are hundreds of thousands
// of lines that nobody reads in a diff. Git keeps them as one archive per report folder, <folder>/raw.tar.gz; the
// files themselves are ignored (.gitignore). Summaries, tables, charts and tools stay as they are.
//
//   node scripts/reports-raw.mjs pack [folder…]     make reports-pack: writes the archives, reads each one back and
//                                                   compares it with the files. Deletes nothing.
//   node scripts/reports-raw.mjs unpack [folder…]   make reports-unpack: puts missing raw files back beside the
//                                                   archive; a file that is there is never overwritten.
//
// Without folders: every folder of reports/ except reports/e2e (the last `make e2e`, never committed).

import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

/** Names of the raw files: devtool's single timings and what the measurement tools sample during a run. */
export const RAW = ['timings.csv', 'metrics.txt', 'cpu.txt', 'vmstat.txt', 'waits.txt', 'wal.txt', 'rtt.txt', 'heat.txt'];
export const ARCHIVE = 'raw.tar.gz';

function tar(args, input) {
  const r = spawnSync('tar', args, { input, encoding: 'utf8', maxBuffer: 1 << 28 });
  if (r.error || r.status !== 0) throw new Error(`tar: ${r.error?.message ?? r.stderr.trim()}`);
  return r.stdout;
}

/** The raw files under `folder`, as sorted relative paths. */
export function rawFiles(folder) {
  return readdirSync(folder, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile() && RAW.includes(e.name))
    .map((e) => relative(folder, join(e.parentPath, e.name)))
    .sort();
}

/** The paths in `folder`'s archive. Refuses one that holds anything but raw files inside the folder. */
export function archived(folder) {
  const names = tar(['-tzf', join(folder, ARCHIVE)]).split('\n').filter(Boolean);
  const bad = names.find((n) => n.startsWith('/') || n.split('/').includes('..') || !RAW.includes(n.split('/').at(-1)));
  if (bad) throw new Error(`${join(folder, ARCHIVE)}: unexpected entry ${JSON.stringify(bad)}`);
  return names;
}

const sha256 = (file) => createHash('sha256').update(readFileSync(file)).digest('hex');

/** Puts the archive's missing files back; returns how many. */
export function unpack(folder) {
  if (!existsSync(join(folder, ARCHIVE))) return 0;
  const missing = archived(folder).filter((n) => !existsSync(join(folder, n)));
  if (missing.length) tar(['-xzf', join(folder, ARCHIVE), '-C', folder, '--no-same-owner', '-T', '-'], missing.join('\n'));
  return missing.length;
}

/** Writes the archive of `folder`'s raw files; returns how many it holds. The old one is replaced only at the end. */
export function pack(folder) {
  unpack(folder); // files that are only in the old archive stay in the new one
  const names = rawFiles(folder);
  if (!names.length) return 0;
  const next = join(folder, `${ARCHIVE}.new`);
  const copy = mkdtempSync(join(tmpdir(), 'zkv-raw-'));
  try {
    // The same files always give the same archive, and it carries no user name and no date.
    tar(['-cf', next, '--use-compress-program=gzip -9n', '--sort=name', '--format=ustar', '--owner=0', '--group=0', '--numeric-owner',
      '--mode=644', '--mtime=@0', '-C', folder, '-T', '-'], names.join('\n'));
    tar(['-xzf', next, '-C', copy]);
    const back = rawFiles(copy);
    if (back.join('\n') !== names.join('\n')) throw new Error(`${folder}: the archive does not hold the same files`);
    const other = names.find((n) => sha256(join(copy, n)) !== sha256(join(folder, n)));
    if (other) throw new Error(`${folder}: ${other} differs in the archive`);
    renameSync(next, join(folder, ARCHIVE));
  } finally {
    rmSync(copy, { recursive: true, force: true });
    rmSync(next, { force: true });
  }
  return names.length;
}

function main([command, ...given]) {
  const work = { pack, unpack }[command];
  if (!work) {
    console.error('usage: reports-raw.mjs pack|unpack [folder…]');
    return 2;
  }
  const root = fileURLToPath(new URL('../reports/', import.meta.url));
  const folders = given.length ? given.map((f) => resolve(f))
    : readdirSync(root, { withFileTypes: true }).filter((e) => e.isDirectory() && e.name !== 'e2e').map((e) => join(root, e.name)).sort();
  for (const folder of folders) {
    const n = work(folder);
    if (n) console.log(`${command === 'pack' ? 'packed and compared' : 'put back'} ${n} files: ${relative(process.cwd(), folder)}`);
  }
  return 0;
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) process.exitCode = main(process.argv.slice(2));
