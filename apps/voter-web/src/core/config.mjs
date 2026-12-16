// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The settings built into the application: the two public keys it trusts and where the services are. The
// file is written when the application is built and served next to the worker (`voter-config.json`); it
// holds nothing secret. Whoever can change it can change the application itself.

import { failure } from './errors.mjs';

/** Longest random wait before a request that names the voter's values (docs/decisions.md, "Faz 9"). */
export const MAX_DELAY_MS = 10_000;

const SERVICES = ['edevlet', 'edevletAnon', 'voting', 'relay'];
const FIELDS = ['v', 'environment', 'adminKey', 'edevletKey', 'services', 'maxDelayMs', 'verifier'];

/** An origin such as `https://relay.example`; plain http only on this machine. */
function origin(value) {
  let url;
  try {
    url = new URL(value);
  } catch {
    throw failure('bad_config');
  }
  const local = url.hostname === '127.0.0.1' || url.hostname === 'localhost';
  if (url.protocol !== 'https:' && !(url.protocol === 'http:' && local)) throw failure('bad_config');
  // `origin` drops a path, a query and credentials; a value that had one is a mistake.
  if (url.origin !== String(value).replace(/\/$/, '')) throw failure('bad_config');
  return url.origin;
}

/** Checks the parsed file and returns the settings the rest of the code uses. Unknown fields are refused. */
export function parseConfig(raw) {
  if (raw === null || typeof raw !== 'object' || raw.v !== 1) throw failure('bad_config');
  if (Object.keys(raw).some((k) => !FIELDS.includes(k))) throw failure('bad_config');
  for (const k of ['adminKey', 'edevletKey']) {
    if (typeof raw[k] !== 'string' || raw[k] === '') throw failure('bad_config');
  }
  const services = Object.fromEntries(SERVICES.map((s) => [s, origin(raw.services?.[s])]));
  // The wait hides which requests belong to one device. Only a development build may shorten it.
  let maxDelayMs = MAX_DELAY_MS;
  if (raw.maxDelayMs !== undefined) {
    const ok = Number.isInteger(raw.maxDelayMs) && raw.maxDelayMs >= 0 && raw.maxDelayMs <= MAX_DELAY_MS;
    if (raw.environment !== 'dev' || !ok) throw failure('bad_config');
    maxDelayMs = raw.maxDelayMs;
  }
  // The independent verifier's site, for links only: the application never asks it anything.
  const verifier = raw.verifier === undefined ? null : origin(raw.verifier);
  return { adminKey: raw.adminKey, edevletKey: raw.edevletKey, services, maxDelayMs, verifier };
}
