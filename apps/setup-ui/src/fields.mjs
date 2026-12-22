// SPDX-License-Identifier: MIT OR Apache-2.0
//
// What the setup UI can set, group by group (task.md Faz 13), and how each value is checked and stored.
//
// Three kinds of field:
// - `wallet`: a real-network wallet key. Written to a 0600 file of its own under secrets/wallets/
//   (scripts/lib/wallets.mjs); .env gets only the path (docs/decisions.md "Faz 13", "Cüzdan anahtarlarının yeri").
// - `env`: one KEY= line of .env (scripts/lib/envfile.mjs `updateEnvFile`). `secret: true` values (RPC URLs that
//   carry API keys, the Etherscan key) are never sent back; the others (budgets, the signer, the keystore PATH) are.
//   `optional` fields may be emptied (an empty RPC URL means the public endpoint); the others need a value.
// - `devkey`: a development key file made by `make keys-dev` (one button per group; an existing file is kept).
//
// A mainnet private key is never taken: there is no field for one, the server refuses every key not listed
// here, and the keystore path field refuses a value shaped like a private key.
//
// Every check returns {ok:true} or {ok:false, reason}; a reason never contains the value.

import { checkUrl, ethAddress, solanaAddress, arweaveAddress } from '../../../scripts/doctor.mjs';
import { arweaveShape, solanaShape } from '../../../scripts/lib/wallets.mjs';
import { readKey, REASONS } from '../public/key-check.js';

const ok = { ok: true };
const no = (reason, code) => ({ ok: false, reason, ...(code ? { code } : {}) });

/** A decimal amount (budgets, caps): digits with an optional fraction, at most 30 characters. */
const decimal = (v) => (/^[0-9]{1,18}(\.[0-9]{1,18})?$/.test(v) ? ok : no('expected a decimal number, such as 0.05'));
/** An RPC or provider URL: https, or http to this computer. */
const url = (v) => checkUrl(v);
/** An Etherscan API key: letters and digits. */
const apiKey = (v) => (/^[A-Za-z0-9]{16,64}$/.test(v) ? ok : no('expected 16–64 letters and digits'));
const HEX_KEY = /^(0x)?[0-9a-fA-F]{64}$/;
/** A file path for the mainnet keystore; never something shaped like a private key. */
function keystorePath(v) {
  if (HEX_KEY.test(v.trim())) return no('this looks like a private key; mainnet keys are never entered here, only the keystore file path');
  if (/[\r\n\0]/.test(v) || v.length > 1024) return no('not a file path');
  return ok;
}

/**
 * Checks a wallet key and derives its PUBLIC address. Returns {ok, address} or {ok:false, reason}.
 * @param {'sepolia'|'solana'|'arweave'} name
 * @param {string} text the key as the person pasted or imported it
 */
export function checkWallet(name, text) {
  if (name === 'sepolia') {
    const r = ethAddress(text);
    return r.ok ? { ok: true, address: r.value } : r;
  }
  if (name === 'solana') {
    const shape = solanaShape(text);
    if (!shape.ok) return shape;
    const r = solanaAddress(text);
    return r.ok ? { ok: true, address: r.value } : r;
  }
  if (name === 'arweave') {
    const shape = arweaveShape(text);
    if (!shape.ok) return shape;
    const r = arweaveAddress(shape.jwk.n);
    return r.ok ? { ok: true, address: r.value } : r;
  }
  return no('unknown wallet');
}

/**
 * The groups, in the order the page shows them. `devkeys`: config keys made by `make keys-dev`.
 * Field labels and help texts are in the page's message files (public/messages.js), by group id and key.
 */
export const GROUPS = Object.freeze([
  {
    id: 'ethereum',
    fields: [
      { key: 'SEPOLIA_PRIVATE_KEY_FILE', kind: 'wallet', wallet: 'sepolia', secret: true },
      { key: 'SEPOLIA_RPC_URL', kind: 'env', secret: true, optional: true, check: url },
      { key: 'ETHERSCAN_API_KEY', kind: 'env', secret: true, optional: true, check: apiKey },
      { key: 'SEPOLIA_BUDGET_ETH', kind: 'env', secret: false, check: decimal },
      { key: 'SEPOLIA_MAX_GAS_GWEI', kind: 'env', secret: false, check: decimal },
    ],
  },
  {
    id: 'solana',
    fields: [
      { key: 'SOLANA_PRIVATE_KEY_FILE', kind: 'wallet', wallet: 'solana', secret: true },
      { key: 'SOLANA_RPC_URL', kind: 'env', secret: true, optional: true, check: url },
    ],
  },
  {
    id: 'mainnet',
    fields: [
      { key: 'MAINNET_SIGNER', kind: 'env', secret: false, choices: ['keystore', 'ledger'] },
      { key: 'MAINNET_KEYSTORE_PATH', kind: 'env', secret: false, optional: true, check: keystorePath },
      { key: 'MAINNET_RPC_URL', kind: 'env', secret: true, optional: true, check: url },
      { key: 'MAINNET_BUDGET_ETH', kind: 'env', secret: false, check: decimal },
      { key: 'MAINNET_MAX_GAS_GWEI', kind: 'env', secret: false, check: decimal },
      { key: 'ARWEAVE_MAINNET_MAX_AR', kind: 'env', secret: false, check: decimal },
    ],
  },
  {
    id: 'arweave',
    fields: [{ key: 'ARWEAVE_JWK_FILE', kind: 'wallet', wallet: 'arweave', secret: true, file: true }],
  },
  { id: 'mldsa', fields: [], devkeys: ['EDEVLET_MLDSA_SEED_FILE', 'SERVER_MLDSA_SEED_FILE', 'DEV_ADMIN_MLDSA_SEED_FILE'] },
  { id: 'ohttp', fields: [], devkeys: ['OHTTP_GATEWAY_KEY_FILE'] },
  { id: 'grafana', fields: [], devkeys: ['GRAFANA_ADMIN_PASSWORD_FILE'] },
  { id: 'database', fields: [], devkeys: ['POSTGRES_PASSWORD_FILE', 'VOTING_DB_PASSWORD_FILE', 'EDEVLET_DB_PASSWORD_FILE'] },
].map((g) => Object.freeze({ devkeys: [], ...g })));

/** Every settable field by key. */
export const FIELDS = new Map(GROUPS.flatMap((g) => g.fields.map((f) => [f.key, { ...f, group: g.id }])));

/**
 * The two network choices of the page, as .env lines. `test`: the owner's own runs (make e2e-sepolia TURBO=1); the
 * databases get a schema of their own, since a run empties its schema and never touches `public`. Mainnet is not a
 * choice here.
 */
export const NETWORKS = Object.freeze({
  local: Object.freeze({ ETH_PROFILE: 'anvil', ARWEAVE_PROFILE: 'arlocal', VOTING_DB_SCHEMA: 'public', EDEVLET_DB_SCHEMA: 'public' }),
  test: Object.freeze({ ETH_PROFILE: 'sepolia', ARWEAVE_PROFILE: 'turbo-dev', VOTING_DB_SCHEMA: 'sepolia', EDEVLET_DB_SCHEMA: 'sepolia' }),
});

/** Which choice the settings are, or 'custom' when they are neither. */
export function networksOf(values) {
  const same = (lines) => Object.entries(lines).every(([k, v]) => values.get(k) === v);
  return Object.keys(NETWORKS).find((name) => same(NETWORKS[name])) ?? 'custom';
}

/**
 * Checks one submitted value for `key`. Returns {ok:true, value?, address?} or {ok:false, reason, code?}. `value` is
 * what to store when it differs from what was pasted (a Sepolia key without its `0x`). Unknown keys are refused: the
 * server writes nothing that is not listed above.
 */
export function checkField(key, value) {
  const f = FIELDS.get(key);
  if (!f) return no('not a setting of the setup UI');
  if (typeof value !== 'string') return no('expected text');
  if (value.length > 16_384) return no('too long');
  if (f.kind === 'wallet') {
    if (f.file) return checkWallet(f.wallet, value.trim());
    const read = readKey(f.wallet, value);
    return read.ok ? { ...checkWallet(f.wallet, read.key), value: read.key } : no(REASONS[read.code], read.code);
  }
  // An empty line in .env overrides the .env.example default, so only optional settings may be emptied.
  if (value === '') return f.optional ? ok : no('a value is required');
  if (f.choices) return f.choices.includes(value) ? ok : no(`expected one of: ${f.choices.join(', ')}`);
  return f.check(value);
}
