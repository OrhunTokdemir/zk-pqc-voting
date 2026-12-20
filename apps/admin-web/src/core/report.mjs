// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The election report's arithmetic and export (GET /v1/admin/elections/{id}/report; docs/decisions.md,
// "Faz 12"). Amounts arrive as decimal strings in the smallest unit (wei, winc); USD comes from them and the
// report's own rates, so an exported report gives the same tables again. USD figures are floats: for reading
// only, never for paying.

/** Decimal places of each unit. */
const PLACES = { ethereum: 18, credit: 12 };

/** `text` (smallest unit, decimal) in whole units, as a float. */
export function wholeUnits(text, unit) {
  if (!/^\d+$/.test(text)) throw new Error(`not an amount: ${text}`);
  const scale = 10n ** BigInt(PLACES[unit]);
  const big = BigInt(text);
  return Number(big / scale) + Number(big % scale) / Number(scale);
}

/** USD of `text` (wei or winc) at the report's rates. */
export function usd(text, unit, rates) {
  return wholeUnits(text, unit) * (unit === 'ethereum' ? rates.eth_usd : rates.credit_usd);
}

/** What publishing cost in USD: Ethereum, Arweave and both. */
export function costs(report) {
  const eth = usd(report.totals.fee_wei, 'ethereum', report.rates);
  const arweave = usd(report.totals.winc, 'credit', report.rates);
  return { eth, arweave, total: eth + arweave };
}

/** Whether any USD figure of the report rests on a local (estimated) rate. */
export function estimated(rates) {
  return rates.eth_source === 'local' || rates.credit_source === 'local';
}

/** File name of an export: the election id's first 16 hex digits. */
export function fileName(report, extension) {
  return `rapor-${report.election_id.slice(0, 16)}.${extension}`;
}

/** USD with a fixed number of places, so the export does not depend on the browser's language. */
const fixed = (x) => x.toFixed(6);

/** One CSV field (RFC 4180). */
function field(value) {
  const text = String(value ?? '');
  return /[",\n]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text;
}

/**
 * The report as CSV: one row per transaction, per upload kind and per total, and the rates used. Columns
 * are fixed; a cell that does not apply is empty. Amounts stay in the smallest unit (exact); USD has six
 * places.
 */
export function toCsv(report) {
  const { rates } = report;
  const header = ['row', 'kind', 'profile', 'hash', 'gas_used', 'gas_price_wei', 'fee_wei', 'items', 'uploaded', 'unrecorded', 'bytes', 'winc', 'usd'];
  const rows = [header];
  for (const t of report.transactions) {
    rows.push(['transaction', t.kind, t.profile, t.hash, t.gas_used, t.gas_price_wei, t.fee_wei, '', '', '', '', '', fixed(usd(t.fee_wei, 'ethereum', rates))]);
  }
  for (const u of report.uploads) {
    rows.push(['upload', u.kind, '', '', '', '', '', u.items, u.uploaded, u.unrecorded, u.bytes, u.winc, fixed(usd(u.winc, 'credit', rates))]);
  }
  const c = costs(report);
  const t = report.totals;
  rows.push(['total_ethereum', '', '', '', t.gas, '', t.fee_wei, t.transactions, '', '', '', '', fixed(c.eth)]);
  rows.push(['total_arweave', '', '', '', '', '', '', '', '', '', t.upload_bytes, t.winc, fixed(c.arweave)]);
  rows.push(['total', '', '', '', '', '', '', '', '', '', '', '', fixed(c.total)]);
  rows.push(['rate_eth_usd', rates.eth_source, '', '', '', '', '', '', '', '', '', '', rates.eth_usd]);
  rows.push(['rate_credit_usd', rates.credit_source, '', '', '', '', '', '', '', '', '', '', rates.credit_usd]);
  return `${rows.map((r) => r.map(field).join(',')).join('\n')}\n`;
}

/** The report as JSON, as the server sent it (rates included). */
export function toJson(report) {
  return `${JSON.stringify(report, null, 2)}\n`;
}
