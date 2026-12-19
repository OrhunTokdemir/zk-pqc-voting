// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The settings built into the page: the administration's public key, which everything is checked against,
// and where the public records are read. The file (`verifier-config.json`) is served to every visitor, so it
// must hold nothing secret: for `node`, use an address without an access key.

import { failure } from './errors.mjs';

/** A recount up to this many bytes starts by itself; a larger one waits for the reader's click. */
export const RECOUNT_BYTES = 10_000_000;
/**
 * What a recount of `report`'s election downloads, roughly: its ballots times the weight of one ballot's
 * published proof in its profile (`ballot_bytes`, from `crates/verify`; ~123 KB in BabyBear⁴, ~405 KB in
 * BabyBear⁸, measured).
 */
export function recountBytes(report) {
  return (report?.ballots ?? 0) * (report?.election?.ballot_bytes ?? 0);
}

const FIELDS = ['v', 'adminKey', 'gateway', 'node', 'recountBytes'];

/** `https` anywhere, plain `http` on this machine only; no credentials, query or fragment. */
function address(value) {
  let url;
  try {
    url = new URL(value);
  } catch {
    throw failure('bad_config');
  }
  const local = url.hostname === '127.0.0.1' || url.hostname === 'localhost';
  if (url.protocol !== 'https:' && !(url.protocol === 'http:' && local)) throw failure('bad_config');
  if (url.username || url.password || url.search || url.hash) throw failure('bad_config');
  return url;
}

/** Checks the parsed file and returns the settings the rest of the code uses. Unknown fields are refused. */
export function parseConfig(raw) {
  if (raw === null || typeof raw !== 'object' || raw.v !== 1) throw failure('bad_config');
  if (Object.keys(raw).some((k) => !FIELDS.includes(k))) throw failure('bad_config');
  if (typeof raw.adminKey !== 'string' || raw.adminKey === '') throw failure('bad_config');
  const gateway = address(raw.gateway);
  // Items are asked at `<gateway>/<id>`: a path would be lost.
  if (gateway.pathname !== '/') throw failure('bad_config');
  const recountBytes = raw.recountBytes ?? RECOUNT_BYTES;
  if (!Number.isInteger(recountBytes) || recountBytes < 0) throw failure('bad_config');
  return {
    adminKey: raw.adminKey,
    gateway: gateway.origin,
    // Without a node, what is on Ethereum stays unchecked, and the page says so.
    node: raw.node === undefined ? null : address(raw.node).href,
    recountBytes,
  };
}

/**
 * The only addresses the page may ask, for its Content-Security-Policy. A gateway such as arweave.net hands
 * each item out from a subdomain of its own, so an `https` gateway's subdomains are allowed too.
 */
export function allowedOrigins({ gateway, node }) {
  const { protocol, host } = new URL(gateway);
  return [
    ...new Set([gateway, ...(protocol === 'https:' ? [`https://*.${host}`] : []), ...(node ? [new URL(node).origin] : [])]),
  ];
}
