// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The writer's metrics, in the Prometheus text format, on a loopback-only `GET /metrics` listener
// (docs/METRICS.md, "Canlı metrikler"; the Rust services use crates/metrics with the same rules).
//
// Privacy rules, as in crates/metrics: label values come from fixed lists (profile names, item kinds,
// job kinds), never from a request or a row's data; a value that is not in its list is written as `other`.
// No per-item record is kept: only counters, a gauge and histograms with fixed buckets.

import { createServer } from 'node:http';
import { KINDS } from './format.mjs';

/** Upper bounds (seconds) of the duration histograms; the same as crates/metrics `SECONDS`. */
export const SECONDS = [
  0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1, 2.5, 5, 10, 30, 60, 120, 300, 600, 1800, 3600,
];

const PROFILES = new Set(['arlocal', 'turbo-dev', 'arweave-mainnet']);
const ITEM_KINDS = new Set(KINDS);
const NAME = /^[a-z_][a-z0-9_]*$/;

/** A profile as a label value (fixed list). */
export const profileLabel = (p) => (PROFILES.has(p) ? p : 'other');
/** An item kind as a label value (fixed list, format.mjs). */
export const kindLabel = (k) => (ITEM_KINDS.has(k) ? k : 'other');

const number = (x) => (Number.isNaN(x) ? 'NaN' : x === Infinity ? '+Inf' : x === -Infinity ? '-Inf' : String(x));
const escape = (v) => v.replaceAll('\\', '\\\\').replaceAll('"', '\\"').replaceAll('\n', '\\n');

/** A registry of families; `render()` writes them sorted by name. */
export class Registry {
  constructor() {
    /** @type {Map<string, {help:string, type:string, labels:string[], buckets?:number[], series:Map<string, any>}>} */
    this.families = new Map();
    /** Values read at scrape time: functions returning [{name, help, type, samples:[[labelsObj, value]]}]. */
    this.collectors = [];
  }

  #family(name, help, type, labels, buckets) {
    if (!NAME.test(name) || labels.some((l) => !NAME.test(l) || l === 'le')) throw new Error(`metric name ${name}`);
    const known = this.families.get(name);
    if (known) {
      if (known.type !== type || known.labels.join() !== labels.join()) throw new Error(`metric ${name} registered twice with different shapes`);
      return known;
    }
    const f = { help, type, labels, buckets, series: new Map() };
    this.families.set(name, f);
    return f;
  }

  #series(f, values, init) {
    if (values.length !== f.labels.length) throw new Error('wrong number of label values');
    const key = JSON.stringify(values);
    if (!f.series.has(key)) f.series.set(key, { values, ...init() });
    return f.series.get(key);
  }

  counter(name, help, labels = []) {
    const f = this.#family(name, help, 'counter', labels);
    return {
      add: (values, by = 1) => {
        if (!(by >= 0)) return; // a counter never goes down
        this.#series(f, values, () => ({ n: 0 })).n += Number(by);
      },
    };
  }

  gauge(name, help, labels = []) {
    const f = this.#family(name, help, 'gauge', labels);
    return { set: (values, to) => { this.#series(f, values, () => ({ n: 0 })).n = Number(to); } };
  }

  histogram(name, help, labels = [], buckets = SECONDS) {
    const f = this.#family(name, help, 'histogram', labels, buckets);
    return {
      observe: (values, x) => {
        if (Number.isNaN(x)) return;
        const s = this.#series(f, values, () => ({ counts: buckets.map(() => 0), sum: 0, count: 0 }));
        const i = buckets.findIndex((b) => x <= b);
        if (i >= 0) s.counts[i] += 1;
        s.sum += x;
        s.count += 1;
      },
    };
  }

  /** Adds a function run at every scrape (see `collectors`). */
  collect(fn) {
    this.collectors.push(fn);
  }

  render() {
    const out = [];
    const line = (name, pairs, value) => {
      const l = pairs.length ? `{${pairs.map(([k, v]) => `${k}="${escape(v)}"`).join(',')}}` : '';
      out.push(`${name}${l} ${number(value)}`);
    };
    const header = (name, help, type) => {
      out.push(`# HELP ${name} ${help.replaceAll('\\', '\\\\').replaceAll('\n', '\\n')}`);
      out.push(`# TYPE ${name} ${type}`);
    };
    for (const name of [...this.families.keys()].sort()) {
      const f = this.families.get(name);
      if (f.series.size === 0 && f.labels.length) continue;
      header(name, f.help, f.type);
      const series = f.series.size ? [...f.series.values()] : [{ values: [], n: 0, counts: (f.buckets ?? []).map(() => 0), sum: 0, count: 0 }];
      series.sort((a, b) => JSON.stringify(a.values).localeCompare(JSON.stringify(b.values)));
      for (const s of series) {
        const pairs = f.labels.map((l, i) => [l, s.values[i]]);
        if (f.type !== 'histogram') {
          line(name, pairs, s.n);
          continue;
        }
        let cumulative = 0;
        f.buckets.forEach((b, i) => {
          cumulative += s.counts[i];
          line(`${name}_bucket`, [...pairs, ['le', number(b)]], cumulative);
        });
        line(`${name}_bucket`, [...pairs, ['le', '+Inf']], s.count);
        line(`${name}_sum`, pairs, s.sum);
        line(`${name}_count`, pairs, s.count);
      }
    }
    for (const fn of this.collectors) {
      for (const { name, help, type, samples } of fn()) {
        header(name, help, type);
        for (const [labels, value] of samples) line(name, Object.entries(labels), value);
      }
    }
    return `${out.join('\n')}\n`;
  }
}

/** The writer's families, in `registry`. */
export function writerMetrics(registry = new Registry()) {
  const started = Math.floor(Date.now() / 1000);
  registry.collect(() => [
    { name: 'process_start_time_seconds', help: 'Start time of the process since the Unix epoch, in seconds.', type: 'gauge', samples: [[{}, started]] },
    { name: 'process_resident_memory_bytes', help: 'Resident memory of the process, in bytes.', type: 'gauge', samples: [[{}, process.memoryUsage().rss]] },
  ]);
  return {
    registry,
    items: registry.counter('arweave_upload_items_total', 'Logical items uploaded (chunks and their index), by profile and item kind.', ['profile', 'kind']),
    dataItems: registry.counter('arweave_upload_data_items_total', 'Signed data items sent (chunks and indexes), by profile and item kind.', ['profile', 'kind']),
    bytes: registry.counter('arweave_upload_bytes_total', 'Bytes of the data items sent, headers included, by profile and item kind.', ['profile', 'kind']),
    seconds: registry.histogram('arweave_upload_seconds', 'Time to sign and send one logical item, by profile and item kind, in seconds.', ['profile', 'kind']),
    winc: registry.counter('arweave_credits_spent_winc_total', 'Turbo credits charged for the uploads, in winc, by profile and item kind (0 on ArLocal and in the free tier).', ['profile', 'kind']),
    balance: registry.gauge('turbo_credits_winc', "The publisher's Turbo credits when the writer started, in winc, by profile.", ['profile']),
    jobSeconds: registry.histogram('job_duration_seconds', 'Time from taking a job to finishing it (work, database, commit), by job kind, in seconds.', ['job']),
    retries: registry.counter('job_retries_total', 'Jobs put back into the queue after a failed attempt, by job kind.', ['job']),
  };
}

/**
 * Serves `GET /metrics` of `registry` on `bind:port`. Refuses any address but a loopback one: the
 * metrics never leave the machine. Resolves with the server once it listens.
 */
export function serveMetrics(registry, { bind, port }) {
  if (!/^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(bind) && bind !== '::1') {
    return Promise.reject(new Error('METRICS_BIND: the metrics listener binds only to a loopback address'));
  }
  const server = createServer((req, res) => {
    if (req.method === 'GET' && req.url === '/metrics') {
      res.writeHead(200, { 'content-type': 'text/plain; version=0.0.4; charset=utf-8' });
      res.end(registry.render());
    } else {
      res.writeHead(404).end();
    }
  });
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, bind, () => resolve(server));
  });
}
