// SPDX-License-Identifier: MIT OR Apache-2.0
//
// metrics.mjs: the text format (same spelling as crates/metrics), fixed label lists, and the loopback-only
// listener.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Registry, kindLabel, profileLabel, serveMetrics, writerMetrics } from '../src/metrics.mjs';

test('families render in the Prometheus text format', () => {
  const r = new Registry();
  const c = r.counter('ballots_received_total', 'Ballots recorded.');
  const h = r.histogram('verify_seconds', 'Verification time.', ['profile'], [0.1, 1]);
  c.add([]);
  c.add([], 2);
  c.add([], -5); // ignored
  h.observe(['babybear4'], 0.05);
  h.observe(['babybear4'], 0.5);
  h.observe(['babybear4'], 9);
  assert.equal(
    r.render(),
    [
      '# HELP ballots_received_total Ballots recorded.',
      '# TYPE ballots_received_total counter',
      'ballots_received_total 3',
      '# HELP verify_seconds Verification time.',
      '# TYPE verify_seconds histogram',
      'verify_seconds_bucket{profile="babybear4",le="0.1"} 1',
      'verify_seconds_bucket{profile="babybear4",le="1"} 2',
      'verify_seconds_bucket{profile="babybear4",le="+Inf"} 3',
      'verify_seconds_sum{profile="babybear4"} 9.55',
      'verify_seconds_count{profile="babybear4"} 3',
      '',
    ].join('\n'),
  );
});

test('label values come from fixed lists', () => {
  assert.equal(profileLabel('turbo-dev'), 'turbo-dev');
  assert.equal(profileLabel('a'.repeat(64)), 'other');
  assert.equal(kindLabel('ballot-proof'), 'ballot-proof');
  assert.equal(kindLabel('ab'.repeat(32)), 'other');
});

test('the writer families start with their zero, without hex in any label', () => {
  const m = writerMetrics();
  m.items.add(['arlocal', 'ballot-proof']);
  m.winc.add(['arlocal', 'ballot-proof'], 0);
  const text = m.registry.render();
  assert.match(text, /arweave_upload_items_total\{profile="arlocal",kind="ballot-proof"\} 1/);
  assert.match(text, /process_resident_memory_bytes \d+/);
  for (const line of text.split('\n').filter((l) => l.includes('{'))) {
    const labels = line.slice(line.indexOf('{'), line.lastIndexOf('}'));
    assert.doesNotMatch(labels, /[0-9a-fA-F]{9,}/, line);
  }
});

test('the listener is loopback only and serves GET /metrics alone', async () => {
  const r = new Registry();
  r.counter('x_total', 'X.').add([]);
  await assert.rejects(serveMetrics(r, { bind: '0.0.0.0', port: 0 }), /loopback/);
  const server = await serveMetrics(r, { bind: '127.0.0.1', port: 0 });
  try {
    const { port } = server.address();
    const ok = await fetch(`http://127.0.0.1:${port}/metrics`);
    assert.equal(ok.status, 200);
    assert.match(ok.headers.get('content-type'), /^text\/plain; version=0\.0\.4/);
    assert.match(await ok.text(), /x_total 1/);
    assert.equal((await fetch(`http://127.0.0.1:${port}/`)).status, 404);
  } finally {
    server.close();
  }
});
