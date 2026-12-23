// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Where a mock election writes its records: on this computer (Anvil and ArLocal, the default) or on the live TEST
// networks, Sepolia and turbo-dev, with the owner's test wallets from .env. A main network cannot be named: the
// choice becomes one of the closed list of layers in scripts/lib/envfile.mjs.
//
// .env and the wallets' key files are opened only after the person chose a test network on the page. What leaves this
// file is public: ports, addresses and balances, never a key or a provider's address.

import { balances, TURBO_DEV_PAYMENT } from '../../apps/setup-ui/src/balances.mjs';
import { addresses } from '../../apps/setup-ui/src/state.mjs';
import { isCI, loadConfig } from '../lib/envfile.mjs';

/** The choices of the page. */
export const ETHEREUM = ['local', 'sepolia'];
export const ARWEAVE = ['local', 'turbo-dev'];

/** The settings layer (`ZKV_CONFIG`) of a choice; without one, this computer only. An unknown choice is an `Error`. */
export function layerOf({ ethereum = 'local', arweave = 'local' } = {}) {
  if (!ETHEREUM.includes(ethereum)) throw new Error('ethereum');
  if (!ARWEAVE.includes(arweave)) throw new Error('arweave');
  const live = [ethereum, arweave].filter((n) => n !== 'local');
  return live.length === 0 ? 'e2e' : ['demo', ...live].join('-');
}

/** The addresses of a run's applications and of its voting server: the ports of its settings layer. */
export function originsOf(root, layer, env = process.env) {
  const { values } = loadConfig({ root, env: { ...env, ZKV_CONFIG: layer } });
  const at = (key) => `http://127.0.0.1:${values.get(key)}`;
  return { voting: at('VOTING_SERVER_PORT'), voter: at('VOTER_WEB_PORT'), verifier: at('VERIFIER_WEB_PORT') };
}

/** The bytes `address` may still upload to turbo-dev for free; `null` when that cannot be read. */
async function freeBytes(address, fetchImpl) {
  try {
    const answer = await fetchImpl(`${TURBO_DEV_PAYMENT}/v1/account/free?address=${encodeURIComponent(address)}`, { signal: AbortSignal.timeout(10_000) });
    const { bytesRemaining: n } = await answer.json();
    return answer.ok && Number.isSafeInteger(n) && n >= 0 ? n : null;
  } catch {
    return null;
  }
}

/**
 * The wallets the chosen networks use, for the page: public address and balances. A wallet that is not set is `null`,
 * a balance that could not be read is `null` too; a network that was not chosen is left out and its key file stays
 * closed.
 */
export async function walletsOf(root, choice, { env = process.env, fetchImpl = fetch } = {}) {
  const layer = layerOf(choice);
  if (layer === 'e2e') return {};
  const names = [...(choice.ethereum === 'sepolia' ? ['sepolia'] : []), ...(choice.arweave === 'turbo-dev' ? ['solana'] : [])];
  const { out, values } = addresses(root, { ...env, ZKV_CONFIG: layer }, names);
  const read = await balances(out, values, { env, fetchImpl });
  if (read.solana) read.solana.freeBytes = isCI(env) ? null : await freeBytes(read.solana.address, fetchImpl);
  return Object.fromEntries(names.map((name) => [name, read[name] ?? null]));
}
