// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Postgres as deploy/docker-compose.yml starts it (docs/decisions.md, "Faz 14"):
//
// - A voter who holds a receipt must find their ballot after a crash, so no setting that lets Postgres answer
//   "committed" before the disk has it is ever turned off: fsync, synchronous_commit, full_page_writes.
// - Every service's connections fit under max_connections, with the largest VERIFIER_CONCURRENCY the worker
//   accepts. The pools' sizes are read from the source, so a new or a larger pool is counted by itself.

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { ROOT } from './helpers.mjs';

const read = (file) => readFileSync(join(ROOT, file), 'utf8');

/** The settings of a Postgres command line written as a JSON list: `-c name=value` pairs, the last one wins. */
export function settingsOf(command) {
  assert.equal(command[0], 'postgres');
  const settings = new Map();
  for (let i = 1; i < command.length; i += 2) {
    assert.equal(command[i], '-c', `only "-c name=value" is used: ${command[i]}`);
    const [, name, value] = command[i + 1]?.match(/^([a-z_]+)=([^=]+)$/) ?? [];
    assert.ok(name, `not a setting: ${command[i + 1]}`);
    settings.set(name, value);
  }
  return settings;
}

/** The names of the durability settings that a settings Map turns off. */
export function lowered(settings) {
  return ['fsync', 'synchronous_commit', 'full_page_writes'].filter((n) => settings.has(n) && settings.get(n) !== 'on');
}

/** The Postgres service's command in the compose file: one line, a JSON list. */
function composeSettings() {
  const service = read('deploy/docker-compose.yml').match(/^ {2}postgres:\n(?: {3,}.*\n|\n)*/m)[0];
  return settingsOf(JSON.parse(service.match(/^ {4}command: (\[.*\])$/m)[1]));
}

/** Every pool the services and tools open: [file, connections]; the worker's depends on its concurrency. */
function pools(concurrency) {
  const files = execFileSync('git', ['ls-files', '--', 'services/*/src/*', 'apps/*/src/*', 'crates/*/src/*'], {
    cwd: ROOT,
    encoding: 'utf8',
  })
    .split('\n')
    .filter((f) => /\.(rs|mjs)$/.test(f) && f !== 'crates/db/src/testing.rs');
  const found = [];
  for (const file of files) {
    const text = read(file);
    for (const [, size] of text.matchAll(/\bconnect\(\s*&?config,\s*(?:zkv_db::)?(?:Database::\w+|db),\s*([^)]+?)\s*\)/g)) {
      const n = size === 'concurrency as u32 + 2' ? concurrency + 2 : Number(size);
      assert.ok(Number.isInteger(n), `${file}: a pool of an unknown size: ${size}`);
      found.push([file, n]);
    }
    for (const [, size] of text.matchAll(/new pg\.Pool\(\{[^\n]*\bmax: (\d+)/g)) found.push([file, Number(size)]);
    found.push(...Array.from(text.matchAll(/new pg\.Client\(/g), () => [file, 1]));
  }
  return found;
}

test('durability: a committed receipt is on the disk', () => {
  assert.deepEqual(lowered(composeSettings()), []);
  // The check itself: any value but "on" is found, the settings may also be left out.
  assert.deepEqual(lowered(settingsOf(['postgres'])), []);
  assert.deepEqual(lowered(settingsOf(['postgres', '-c', 'fsync=off', '-c', 'synchronous_commit=on'])), ['fsync']);
  assert.deepEqual(lowered(settingsOf(['postgres', '-c', 'synchronous_commit=local'])), ['synchronous_commit']);
  assert.throws(() => settingsOf(['postgres', '-F']), /only "-c name=value"/); // -F is fsync=off
});

test('connections: every pool fits, with the most jobs at once the worker accepts', () => {
  const worker = read('services/verifier-worker/src/main.rs');
  const most = Number(worker.match(/\(1\.\.=(\d+)\)\.contains\(n\)/)[1]);
  const all = pools(most);
  const by = (part) => all.filter(([file]) => file.includes(part)).length;
  // Each service with a pool was found (a renamed function would otherwise leave the sum too small).
  for (const service of ['voting-server', 'verifier-worker', 'admin-api', 'aggregator', 'edevlet-mock', 'arweave-writer']) {
    assert.ok(by(`services/${service}/`) > 0, service);
  }
  const RESERVED = 3; // superuser_reserved_connections, Postgres's default
  const needed = all.reduce((sum, [, n]) => sum + n, 0) + RESERVED;
  const limit = Number(composeSettings().get('max_connections'));
  assert.ok(limit >= needed, `max_connections=${limit}, needed ${needed}: ${JSON.stringify(all)}`);
});

test('concurrency: the committed values are ones the worker accepts', () => {
  for (const file of ['.env.example', '.env.ci']) {
    const n = Number(read(file).match(/^VERIFIER_CONCURRENCY=(\d+)$/m)?.[1]);
    assert.ok(n >= 1 && n <= 64, `${file}: ${n}`);
  }
});
