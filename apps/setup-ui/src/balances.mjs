// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The balances of the configured wallets, read by their PUBLIC addresses (task.md Faz 13): the Sepolia balance,
// the Solana devnet balance and the Turbo test credit (turbo-dev's payment service). Nothing secret is sent: the
// questions carry addresses only. An RPC URL from the configuration can hold an API key: it is used, never
// answered, and a failed question is reported as "unread" without the error's text (which could echo the URL).
// Under CI nothing is asked.

import { isCI } from '../../../scripts/lib/envfile.mjs';
import { PUBLIC_RPC } from '../../../scripts/doctor.mjs';

/** Turbo's development payment service (the same one the Arweave writer's turbo-dev profile uses). */
export const TURBO_DEV_PAYMENT = 'https://payment.services.ar-io.dev';
const TIMEOUT_MS = 10_000;

/** `amount` (an integer string of the smallest unit) as a decimal string with `decimals` places. */
export function formatUnits(amount, decimals) {
  const s = String(amount).padStart(decimals + 1, '0');
  const frac = s.slice(-decimals).replace(/0+$/, '');
  return frac ? `${s.slice(0, -decimals)}.${frac}` : s.slice(0, -decimals);
}

async function rpc(fetchImpl, url, method, params) {
  const res = await fetchImpl(url, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }),
    signal: AbortSignal.timeout(TIMEOUT_MS),
  });
  if (!res.ok) throw new Error('rpc');
  const j = await res.json();
  if (!j || j.error || j.result === undefined) throw new Error('rpc');
  return j.result;
}

/** Runs `read`; any failure becomes `null` (shown as "unread"), with no message passed on. */
async function quietly(read) {
  try {
    return await read();
  } catch {
    return null;
  }
}

/**
 * @param {Record<string,string>} addresses wallet name → public address (state.mjs `addresses`)
 * @param {Map<string,string>} values the configuration (for the RPC URLs)
 * @returns {Promise<object>} per wallet: the address and each balance as text, or null when unread
 */
export async function balances(addresses, values, { env = process.env, fetchImpl = fetch } = {}) {
  const out = {};
  const offline = isCI(env);
  if (addresses.sepolia) {
    const url = values.get('SEPOLIA_RPC_URL') || PUBLIC_RPC.sepolia;
    const wei = offline ? null : await quietly(async () => BigInt(await rpc(fetchImpl, url, 'eth_getBalance', [addresses.sepolia, 'latest'])));
    out.sepolia = { address: addresses.sepolia, eth: wei === null ? null : formatUnits(wei.toString(), 18) };
  }
  if (addresses.solana) {
    const url = values.get('SOLANA_RPC_URL') || PUBLIC_RPC.solanaDevnet;
    const lamports = offline ? null : await quietly(async () => {
      const r = await rpc(fetchImpl, url, 'getBalance', [addresses.solana]);
      if (!Number.isSafeInteger(r?.value) || r.value < 0) throw new Error('shape');
      return BigInt(r.value);
    });
    const winc = offline ? null : await quietly(async () => {
      const res = await fetchImpl(`${TURBO_DEV_PAYMENT}/v1/account/balance/solana?address=${encodeURIComponent(addresses.solana)}`, {
        signal: AbortSignal.timeout(TIMEOUT_MS),
      });
      if (res.status === 404) return 0n; // an account that never paid has no balance entry
      if (!res.ok) throw new Error('turbo');
      const j = await res.json();
      if (!/^[0-9]{1,40}$/.test(String(j?.winc ?? ''))) throw new Error('shape');
      return BigInt(j.winc);
    });
    out.solana = {
      address: addresses.solana,
      sol: lamports === null ? null : formatUnits(lamports.toString(), 9),
      turboWinc: winc === null ? null : winc.toString(),
    };
  }
  if (addresses.arweave) out.arweave = { address: addresses.arweave };
  return out;
}
