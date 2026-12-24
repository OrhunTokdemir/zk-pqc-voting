// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Where a mock election writes its records: on this computer (Anvil and ArLocal, the default) or on live networks with
// the owner's wallets from .env: Sepolia, turbo-dev, and Arweave's main network, where they stay for good (the owner's
// decision of 2026-12-24). Ethereum's main network cannot be named: the choice becomes one of the closed list of layers
// in scripts/lib/envfile.mjs.
//
// .env and the wallets' key files are opened only after the person chose a live network on the page. What leaves this
// file is public: ports, addresses and balances, never a key or a provider's address.

import { balances, TURBO_DEV_PAYMENT } from '../../apps/setup-ui/src/balances.mjs';
import { addresses } from '../../apps/setup-ui/src/state.mjs';
import { isCI, loadConfig } from '../lib/envfile.mjs';

/** The choices of the page. */
export const ETHEREUM = ['local', 'sepolia'];
export const ARWEAVE = ['local', 'turbo-dev', 'arweave-mainnet'];

/**
 * An election on Arweave's main network: Turbo's payment service, the most voters (the person is one of them), and its
 * size. The writer has the same numbers and checks again before anything is sent (services/arweave-writer/src,
 * `planMainnet`); they are written here too because its code brings the Turbo SDK along. A test compares them.
 */
export const PERMANENT = Object.freeze({ payment: 'https://payment.ardrive.io', voters: 64, fixedBytes: 1_600_000, bytesPerVoter: 125_000 });

/**
 * The settings layer (`ZKV_CONFIG`) of a choice; without one, this computer only. An unknown choice is an `Error`, and so
 * is a permanent election whose result would vanish with the local chain.
 */
export function layerOf({ ethereum = 'local', arweave = 'local' } = {}) {
  if (!ETHEREUM.includes(ethereum)) throw new Error('ethereum');
  if (!ARWEAVE.includes(arweave)) throw new Error('arweave');
  if (arweave === 'arweave-mainnet' && ethereum !== 'sepolia') throw new Error('ethereum');
  const live = [ethereum, arweave].filter((n) => n !== 'local');
  return live.length === 0 ? 'e2e' : ['demo', ...live].join('-');
}

/** The addresses of a run's applications and of its voting server: the ports of its settings layer. */
export function originsOf(root, layer, env = process.env) {
  const { values } = loadConfig({ root, env: { ...env, ZKV_CONFIG: layer } });
  const at = (key) => `http://127.0.0.1:${values.get(key)}`;
  return { voting: at('VOTING_SERVER_PORT'), voter: at('VOTER_WEB_PORT'), verifier: at('VERIFIER_WEB_PORT') };
}

/** The bytes `address` may still upload for free, as Turbo's `payment` service says; `null` when that cannot be read. */
async function freeBytes(payment, address, fetchImpl) {
  try {
    const answer = await fetchImpl(`${payment}/v1/account/free?address=${encodeURIComponent(address)}`, { signal: AbortSignal.timeout(10_000) });
    const { bytesRemaining: n } = await answer.json();
    return answer.ok && Number.isSafeInteger(n) && n >= 0 ? n : null;
  } catch {
    return null;
  }
}

/** Whether `address` has no Turbo credits on the main network (it does not know most addresses: HTTP 404); `null`: unread. */
async function noCredits(address, fetchImpl) {
  try {
    const answer = await fetchImpl(`${PERMANENT.payment}/v1/account/balance/solana?address=${encodeURIComponent(address)}`, { signal: AbortSignal.timeout(10_000) });
    if (answer.status === 404) return true;
    const { winc } = await answer.json();
    return answer.ok && /^[0-9]{1,40}$/.test(String(winc)) ? BigInt(winc) === 0n : null;
  } catch {
    return null;
  }
}

/**
 * The publisher's account for a permanent election: what it may still upload for free, how many fake voters fit into that
 * besides the person, and whether it has nothing that Turbo could charge.
 */
async function permanentAccount(address, { env, fetchImpl }) {
  // Under CI nothing is asked.
  const [free, empty] = isCI(env) ? [null, null] : await Promise.all([freeBytes(PERMANENT.payment, address, fetchImpl), noCredits(address, fetchImpl)]);
  const fit = free === null ? null : Math.floor((free - PERMANENT.fixedBytes) / PERMANENT.bytesPerVoter);
  return { address, freeBytes: free, voters: fit === null ? null : Math.max(0, Math.min(PERMANENT.voters, fit) - 1), noCredits: empty };
}

/**
 * The wallets the chosen networks use, for the page: public address and balances. A wallet that is not set is `null`,
 * a balance that could not be read is `null` too; a network that was not chosen is left out and its key file stays
 * closed.
 */
export async function walletsOf(root, choice, { env = process.env, fetchImpl = fetch } = {}) {
  const layer = layerOf(choice);
  if (layer === 'e2e') return {};
  const permanent = choice.arweave === 'arweave-mainnet';
  const names = [...(choice.ethereum === 'sepolia' ? ['sepolia'] : []), ...(choice.arweave === 'turbo-dev' ? ['solana'] : []), ...(permanent ? ['permanent'] : [])];
  // The same Solana key signs on both Arweave networks; its devnet balances say nothing about the main one.
  const { out, values } = addresses(root, { ...env, ZKV_CONFIG: layer }, names.map((name) => (name === 'permanent' ? 'solana' : name)));
  const publisher = out.solana;
  if (permanent) delete out.solana;
  const read = await balances(out, values, { env, fetchImpl });
  if (read.solana) read.solana.freeBytes = isCI(env) ? null : await freeBytes(TURBO_DEV_PAYMENT, read.solana.address, fetchImpl);
  if (permanent && publisher) read.permanent = await permanentAccount(publisher, { env, fetchImpl });
  return Object.fromEntries(names.map((name) => [name, read[name] ?? null]));
}
