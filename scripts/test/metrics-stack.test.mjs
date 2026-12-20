// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The `metrics` profile: Prometheus's list of targets (scripts/metrics-targets.mjs) stays on loopback, and the
// Grafana dashboards are valid, name the provisioned data source and use only metrics that docs/METRICS.md
// defines (so a renamed metric cannot leave a silently empty panel behind).

import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { COMPONENTS, DESKTOP_HOST, targets } from '../metrics-targets.mjs';
import { ROOT } from './helpers.mjs';

/** A settings Map like loadConfig's: every metrics port set to its .env.example default. */
function settings(extra = {}) {
  const ports = Object.fromEntries(COMPONENTS.map(([, key], i) => [key, String(9101 + i)]));
  return new Map(Object.entries({ METRICS_BIND: '127.0.0.1', ...ports, ...extra }));
}

test('targets: one group per component, on METRICS_BIND, labelled with the component', () => {
  const groups = targets(settings());
  assert.equal(groups.length, COMPONENTS.length);
  groups.forEach((g, i) => {
    assert.deepEqual(g.targets, [`127.0.0.1:${9101 + i}`]);
    assert.deepEqual(g.labels, { component: COMPONENTS[i][0] });
  });
});

test('targets: the .env.example defaults cover every component', () => {
  const example = readFileSync(join(ROOT, '.env.example'), 'utf8');
  for (const [, key] of COMPONENTS) assert.match(example, new RegExp(`^${key}=\\d+$`, 'm'), key);
});

test('targets: an empty port turns that component off', () => {
  const groups = targets(settings({ RELAY_METRICS_PORT: '' }));
  assert.equal(groups.length, COMPONENTS.length - 1);
  assert.ok(!groups.some((g) => g.labels.component === 'relay-mock'));
});

test('targets: only loopback binds; the Docker Desktop host only for 127.0.0.1', () => {
  for (const bind of ['0.0.0.0', '192.168.1.5', 'localhost', '::1']) {
    assert.throws(() => targets(settings({ METRICS_BIND: bind })), /loopback only/, bind);
  }
  assert.equal(targets(settings({ METRICS_BIND: '127.0.0.2' }))[0].targets[0], '127.0.0.2:9101');
  assert.equal(targets(settings(), DESKTOP_HOST)[0].targets[0], `${DESKTOP_HOST}:9101`);
  assert.throws(() => targets(settings({ METRICS_BIND: '127.0.0.2' }), DESKTOP_HOST), /only 127\.0\.0\.1/);
  assert.throws(() => targets(settings(), 'example.org'), /metrics host/);
});

test('targets: a port that is not a port is refused', () => {
  for (const bad of ['0', '65536', 'abc', '91.5']) {
    assert.throws(() => targets(settings({ AGGREGATOR_METRICS_PORT: bad })), /not a port/, bad);
  }
});

// --- Dashboards -------------------------------------------------------------------------------------------

const DASHBOARDS = join(ROOT, 'deploy/grafana/dashboards');
const files = readdirSync(DASHBOARDS).filter((f) => f.endsWith('.json')).sort();
const dashboards = files.map((f) => [f, JSON.parse(readFileSync(join(DASHBOARDS, f), 'utf8'))]);
const datasourceUid = readFileSync(join(ROOT, 'deploy/grafana/provisioning/datasources/prometheus.yml'), 'utf8')
  .match(/^\s*uid:\s*(\S+)\s*$/m)[1];

/** The metric names a PromQL expression reads (label matchers, grouping labels and functions removed). */
export function metricNames(expr) {
  const bare = expr
    .replace(/\{[^}]*\}/g, ' ') // label matchers
    .replace(/\[[^\]]*\]/g, ' ') // range selectors
    .replace(/\b(by|without|on|ignoring)\s*\([^)]*\)/g, ' '); // grouping labels
  const names = new Set();
  for (const m of bare.matchAll(/\b([a-z_][a-z0-9_]*)\b(\s*\()?/g)) {
    if (m[2]) continue; // a function call
    names.add(m[1].replace(/_(bucket|sum|count)$/, ''));
  }
  return names;
}

test('dashboards: the four planned dashboards, unique uids and panel ids', () => {
  assert.deepEqual(files, ['birlestirme.json', 'maliyet.json', 'oylama-canli.json', 'servis-sagligi.json']);
  const uids = dashboards.map(([, d]) => d.uid);
  assert.equal(new Set(uids).size, uids.length);
  for (const [f, d] of dashboards) {
    assert.ok(d.title && d.uid.startsWith('zkv-'), f);
    const ids = d.panels.map((p) => p.id);
    assert.equal(new Set(ids).size, ids.length, `${f}: duplicate panel id`);
  }
});

test('dashboards: every query names the provisioned Prometheus data source', () => {
  assert.equal(datasourceUid, 'zkv-prometheus');
  for (const [f, d] of dashboards) {
    for (const p of d.panels) {
      if (!p.targets) continue;
      assert.equal(p.datasource?.uid, datasourceUid, `${f}: ${p.title}`);
      for (const t of p.targets) assert.equal(t.datasource?.uid, datasourceUid, `${f}: ${p.title}`);
    }
  }
});

test('dashboards: every metric a panel reads is defined in docs/METRICS.md', () => {
  const doc = readFileSync(join(ROOT, 'docs/METRICS.md'), 'utf8');
  const defined = new Set([...doc.matchAll(/`([a-z_][a-z0-9_]*)`/g)].map((m) => m[1]));
  defined.add('up'); // Prometheus's own: is the target reachable
  let seen = 0;
  for (const [f, d] of dashboards) {
    for (const p of d.panels) {
      for (const t of p.targets ?? []) {
        for (const name of metricNames(t.expr)) {
          seen += 1;
          assert.ok(defined.has(name), `${f}: "${p.title}" reads ${name}, which docs/METRICS.md does not define`);
        }
      }
    }
  }
  assert.ok(seen > 30, 'the dashboards should read the catalogue');
});

test('metricNames: strips functions, labels and histogram suffixes', () => {
  assert.deepEqual(
    [...metricNames('histogram_quantile(0.9, sum by (le, profile, kind) (rate(chain_inclusion_seconds_bucket[30m])))')],
    ['chain_inclusion_seconds'],
  );
  assert.deepEqual([...metricNames('sum(a_total{result!="x"}) / sum(b_count)')], ['a_total', 'b']);
});
