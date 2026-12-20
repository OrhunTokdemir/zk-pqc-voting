// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The election report's arithmetic and export, without a browser: USD from exact amounts and the report's own
// rates; the same report gives the same CSV; an estimate is recognised.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { costs, estimated, fileName, toCsv, toJson, usd, wholeUnits } from '../src/core/report.mjs';

const ID = 'ab12cd34'.repeat(7);
/** A report as the server sends it (services/admin-api, elections::report). */
const REPORT = {
  v: 1,
  election_id: ID,
  phase: 'final',
  eligible: 8,
  commitments: { pending: 0, accepted: 8, rejected: {} },
  ballots: { pending: 0, accepted: 7, rejected: { duplicate: 1 } },
  transactions: [
    { profile: 'sepolia', kind: 'sstore2_write', hash: `0x${'11'.repeat(32)}`, gas_used: 3_000_000, gas_price_wei: '2000000000', fee_wei: '6000000000000000' },
    { profile: 'sepolia', kind: 'register', hash: `0x${'22'.repeat(32)}`, gas_used: 150_000, gas_price_wei: '2000000000', fee_wei: '300000000000000' },
  ],
  uploads: [
    { kind: 'ballot-proof', items: 7, uploaded: 7, unrecorded: 0, bytes: '850000', winc: '2000000000000' },
    { kind: 'manifest', items: 1, uploaded: 1, unrecorded: 0, bytes: '3000', winc: '0' },
  ],
  totals: { transactions: 2, gas: '3150000', fee_wei: '6300000000000000', upload_bytes: '853000', winc: '2000000000000' },
  rates: { eth_usd: 1560, eth_source: 'live', credit_usd: 3.31, credit_source: 'local', read_at: 1_800_000_000, local_date: '2026-12-20' },
};

test('amounts become whole units exactly enough, beyond 2^53 too', () => {
  assert.equal(wholeUnits('1000000000000000000', 'ethereum'), 1);
  assert.equal(wholeUnits('1500000000000', 'credit'), 1.5);
  // 123,456 ETH in wei is far beyond 2^53.
  assert.equal(wholeUnits('123456000000000000000000', 'ethereum'), 123_456);
  assert.throws(() => wholeUnits('-1', 'ethereum'), /not an amount/);
  assert.throws(() => wholeUnits('1.5', 'credit'), /not an amount/);
});

test('USD comes from the report’s own rates', () => {
  assert.ok(Math.abs(usd('6300000000000000', 'ethereum', REPORT.rates) - 9.828) < 1e-9);
  assert.ok(Math.abs(usd('2000000000000', 'credit', REPORT.rates) - 6.62) < 1e-9);
  const c = costs(REPORT);
  assert.ok(Math.abs(c.total - (c.eth + c.arweave)) < 1e-12);
  assert.ok(Math.abs(c.total - 16.448) < 1e-9);
});

test('a local rate makes the report an estimate', () => {
  assert.equal(estimated(REPORT.rates), true);
  assert.equal(estimated({ ...REPORT.rates, credit_source: 'live' }), false);
});

test('the CSV has a fixed shape and is the same for the same report', () => {
  const csv = toCsv(REPORT);
  assert.equal(csv, toCsv(structuredClone(REPORT)));
  const lines = csv.trimEnd().split('\n');
  assert.equal(lines[0], 'row,kind,profile,hash,gas_used,gas_price_wei,fee_wei,items,uploaded,unrecorded,bytes,winc,usd');
  // Two transactions, two upload kinds, three totals, two rates.
  assert.equal(lines.length, 1 + 2 + 2 + 3 + 2);
  for (const line of lines) assert.equal(line.split(',').length, 13, line);
  assert.ok(lines.includes(`transaction,register,sepolia,0x${'22'.repeat(32)},150000,2000000000,300000000000000,,,,,,0.468000`));
  assert.ok(lines.includes('total,,,,,,,,,,,,16.448000'));
  assert.ok(lines.includes('rate_credit_usd,local,,,,,,,,,,,3.31'));
  // Exact amounts stay exact.
  assert.ok(lines.includes('total_ethereum,,,,3150000,,6300000000000000,2,,,,,9.828000'));
  // No free text (no candidate or election name) goes into it: no cell can start a spreadsheet formula.
  for (const cell of lines.flatMap((l) => l.split(','))) assert.ok(!/^[=+\-@]/.test(cell), cell);
});

test('the exports keep the rates and name the election', () => {
  assert.deepEqual(JSON.parse(toJson(REPORT)), REPORT);
  assert.equal(fileName(REPORT, 'csv'), 'rapor-ab12cd34ab12cd34.csv');
});
