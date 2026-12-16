// SPDX-License-Identifier: MIT OR Apache-2.0
//
// scripts/test-summary.mjs and scripts/test-reporter.mjs: the CI job summary groups tests by the right
// file, keeps failures visible, and says so when there is no test output at all.

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { ROOT } from './helpers.mjs';
import { record } from '../test-reporter.mjs';
import { anchor, packageOf, parseCargo, parseCatalog, parseDevtool, parseForge, parseNode, readable, render, unitTestFile } from '../test-summary.mjs';

const PACKAGES = [
  { name: 'zk-pqc-voting-pq-crypto', dir: 'crates/pq-crypto', targets: [{ name: 'zk_pqc_voting_pq_crypto', kinds: ['lib'] }] },
  { name: 'zk-pqc-voting-db', dir: 'crates/db', targets: [{ name: 'zk_pqc_voting_db', kinds: ['lib'] }, { name: 'queue', kinds: ['test'] }] },
];
const FILES = new Set(['crates/pq-crypto/src/mldsa/tests.rs', 'crates/pq-crypto/src/mldsa/mod.rs', 'crates/pq-crypto/src/hash.rs']);
const exists = (f) => FILES.has(f);

// Real cargo output shape, colours included (CI sets CARGO_TERM_COLOR=always).
const CARGO_LOG = [
  '   Compiling zk-pqc-voting-db v0.1.0',
  '\x1b[1m\x1b[92m     Running\x1b[0m unittests src/lib.rs (target/debug/build/zk-pqc-voting-pq-crypto/abc/out/zk_pqc_voting_pq_crypto-0123456789abcdef)',
  '',
  'running 3 tests',
  'test mldsa::tests::sign_then_verify ... ok',
  'test hash::tests::sha3_known_answer ... FAILED',
  'test top_level_check ... ok',
  'test result: FAILED. 2 passed; 1 failed; 0 ignored',
  '     Running tests/queue.rs (target/debug/deps/queue-0123456789abcdef)',
  'test claims_each_job_once ... ignored, needs PostgreSQL',
  'test retry::gives_up_after_limit ... ok',
  '   Doc-tests zk_pqc_voting_db',
  'test crates/db/src/lib.rs - connect (line 12) ... ok',
  'test src/lib.rs - Pool (line 30) ... ok',
].join('\n');

test('unit tests are traced to the file of their module', () => {
  assert.deepEqual(unitTestFile('crates/pq-crypto/src/lib.rs', ['mldsa', 'tests'], exists), { file: 'crates/pq-crypto/src/mldsa/tests.rs', used: 2 });
  assert.deepEqual(unitTestFile('crates/pq-crypto/src/lib.rs', ['hash', 'tests'], exists), { file: 'crates/pq-crypto/src/hash.rs', used: 1 });
  assert.deepEqual(unitTestFile('crates/pq-crypto/src/lib.rs', [], exists), { file: 'crates/pq-crypto/src/lib.rs', used: 0 });
});

test('the package of a test binary comes from the build directory or the target name', () => {
  assert.equal(packageOf('target/debug/build/zk-pqc-voting-db/x/out/queue-0123456789abcdef', 'tests', PACKAGES).dir, 'crates/db');
  assert.equal(packageOf('target/debug/deps/queue-0123456789abcdef', 'tests', PACKAGES).dir, 'crates/db');
  assert.equal(packageOf('target/debug/deps/unknown-0123456789abcdef', 'tests', PACKAGES), null);
});

test('cargo output becomes records per file with readable names', () => {
  assert.deepEqual(parseCargo(CARGO_LOG, PACKAGES, exists), [
    { file: 'crates/pq-crypto/src/mldsa/tests.rs', name: 'sign then verify', status: 'pass' },
    { file: 'crates/pq-crypto/src/hash.rs', name: 'sha3 known answer', status: 'fail' },
    { file: 'crates/pq-crypto/src/lib.rs', name: 'top level check', status: 'pass' },
    { file: 'crates/db/tests/queue.rs', name: 'claims each job once', status: 'skip' },
    { file: 'crates/db/tests/queue.rs', name: 'retry › gives up after limit', status: 'pass' },
    { file: 'crates/db/src/lib.rs', name: 'doc: connect (line 12)', status: 'pass' },
    { file: 'crates/db/src/lib.rs', name: 'doc: Pool (line 30)', status: 'pass' },
  ]);
  assert.equal(readable(['tests', 'a_b']), 'a b');
});

test('the node reporter keeps tests, drops suites and marks skips', () => {
  const file = join(ROOT, 'scripts/test/x.test.mjs');
  assert.deepEqual(record('test:pass', { name: 'works', file, nesting: 0, details: { duration_ms: 1.6 } }),
    { file: 'scripts/test/x.test.mjs', name: 'works', nesting: 0, status: 'pass', ms: 2 });
  assert.equal(record('test:fail', { name: 'x', file, details: { duration_ms: 1 } }).status, 'fail');
  assert.equal(record('test:pass', { name: 'x', file, skip: 'no gitleaks', details: {} }).status, 'skip');
  assert.equal(record('test:pass', { name: 's', file, details: { type: 'suite' } }), null);
  assert.deepEqual(parseNode('{"file":"a.test.mjs","name":"inner","nesting":1,"status":"pass"}\nnot json\n'),
    [{ file: 'a.test.mjs', name: '↳ inner', status: 'pass' }]);
});

test('forge JSON becomes records per contract test file, fuzz runs and failure reasons kept', () => {
  const json = JSON.stringify({
    'test/A.t.sol:ATest': {
      duration: '1ms',
      test_results: {
        'test_writes_once()': { status: 'Success', reason: null, kind: { Unit: { gas: 1 } } },
        'testFuzz_round_trip(bytes)': { status: 'Success', reason: null, kind: { Fuzz: { runs: 256 } } },
        'test_refuses()': { status: 'Failure', reason: 'assertion failed', kind: { Unit: { gas: 1 } } },
      },
    },
    'test/B.t.sol:BTest': { test_results: { 'test_skipped()': { status: 'Skipped', reason: null, kind: {} } } },
  });
  assert.deepEqual(parseForge(json), [
    { file: 'contracts/test/A.t.sol', name: 'writes once', status: 'pass' },
    { file: 'contracts/test/A.t.sol', name: 'fuzz: round trip (256 runs)', status: 'pass' },
    { file: 'contracts/test/A.t.sol', name: 'refuses — assertion failed', status: 'fail' },
    { file: 'contracts/test/B.t.sol', name: 'skipped', status: 'skip' },
  ]);
  assert.deepEqual(parseForge('Compiler run failed'), []);
  assert.deepEqual(parseForge('null'), []);
});

test('a devtool run summary becomes one record per end check under scripts/e2e', () => {
  const text = JSON.stringify({
    format: 'zkv-devtool-run/v1',
    checks: [
      { name: 'ispatlanan sayım beklenen sayıma eşit', ok: true, detail: 'beklenen [3, 2, 2]' },
      { name: 'zincirden geri okunan paket', ok: false, detail: '' },
    ],
  });
  assert.deepEqual(parseDevtool(text), [
    { file: 'scripts/e2e', name: 'ispatlanan sayım beklenen sayıma eşit (beklenen [3, 2, 2])', status: 'pass' },
    { file: 'scripts/e2e', name: 'zincirden geri okunan paket', status: 'fail' },
  ]);
  // A run that stopped before writing its summary, or any other file, gives no records (reported as such).
  assert.deepEqual(parseDevtool(''), []);
  assert.deepEqual(parseDevtool('{"checks": "no"}'), []);
});

test('the summary opens failing files, shows catalog lines and flags files missing from it', () => {
  const catalog = parseCatalog('## core\n\n### `crates/pq-crypto/src/hash.rs`\n\n**Özet:** SHA-3 known answers.\n\n### `crates/db/tests/queue.rs`\n');
  const md = render(parseCargo(CARGO_LOG, PACKAGES, exists), { title: 'Rust', catalog });
  assert.match(md, /\*\*7 test\*\* · ✅ 5 geçti · ❌ 1 kaldı · ⏭️ 1 atlandı/);
  assert.match(md, /<details open><summary>❌ <a href="docs\/TESTS.md#cratespq-cryptosrchashrs"><code>crates\/pq-crypto\/src\/hash.rs<\/code><\/a> \(0\/1 geçti\) — SHA-3 known answers\.<\/summary>/);
  assert.match(md, /<details><summary>✅ <code>crates\/pq-crypto\/src\/mldsa\/tests.rs<\/code> \(1\/1 geçti\) — <i>docs\/TESTS.md katalogunda yok<\/i>/);
  assert.match(md, /✅ <a [^>]+><code>crates\/db\/tests\/queue.rs<\/code><\/a> \(1\/1 geçti, 1 atlandı\)<\/summary>/);
  assert.match(md, /\| retry › gives up after limit \| ✅ \|/);
  assert.equal(anchor('crates/circuits/tests/bb5_trial.rs'), 'cratescircuitstestsbb5_trialrs');
});

test('no test output is reported, not shown as an empty success', () => {
  const md = render([], { title: 'Rust' });
  assert.match(md, /Test çıktısı bulunamadı/);
  assert.doesNotMatch(md, /✅/);
});

test('CLI: reads a log and writes Markdown, exit 0 even when tests failed', () => {
  const dir = mkdtempSync(join(tmpdir(), 'zkv-summary-'));
  try {
    const log = join(dir, 'node.jsonl');
    writeFileSync(log, '{"file":"scripts/test/x.test.mjs","name":"broken","nesting":0,"status":"fail"}\n');
    const r = spawnSync(process.execPath, [join(ROOT, 'scripts/test-summary.mjs'), '--title', 'Node', 'node', log], { encoding: 'utf8' });
    assert.equal(r.status, 0, r.stderr);
    assert.match(r.stdout, /^## Node/);
    assert.match(r.stdout, /❌ 1 kaldı/);
    // A missing file (the test step never ran) gives the "no output" note.
    const missing = spawnSync(process.execPath, [join(ROOT, 'scripts/test-summary.mjs'), 'node', join(dir, 'none')], { encoding: 'utf8' });
    assert.equal(missing.status, 0);
    assert.match(missing.stdout, /Test çıktısı bulunamadı/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('the reporter works inside a real node --test run', () => {
  const dir = mkdtempSync(join(tmpdir(), 'zkv-reporter-'));
  try {
    const file = join(dir, 'sample.test.mjs');
    writeFileSync(file, "import { test } from 'node:test';\ntest('passes', () => {});\ntest('skipped', { skip: true }, () => {});\n");
    const out = join(dir, 'report.jsonl');
    // Without NODE_TEST_CONTEXT, which would make the inner run report to this one instead.
    const env = { ...process.env };
    delete env.NODE_TEST_CONTEXT;
    const r = spawnSync(process.execPath, ['--test', '--test-reporter', join(ROOT, 'scripts/test-reporter.mjs'), '--test-reporter-destination', out, file], { encoding: 'utf8', env });
    assert.equal(r.status, 0, r.stderr);
    const rows = readFileSync(out, 'utf8').trim().split('\n').map((l) => JSON.parse(l));
    assert.deepEqual(rows.map((x) => [x.name, x.status]), [['passes', 'pass'], ['skipped', 'skip']]);
    assert.ok(rows.every((x) => x.file.endsWith('sample.test.mjs')));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
