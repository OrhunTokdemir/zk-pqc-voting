// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Paying for turbo-dev uploads (docs/decisions.md, "turbo-dev'de kredi alma ve harcama sınırı"):
//
// - estimate(): what an election of N voters would upload and cost on turbo-dev: bytes (from the measured
//   size per voter of each proof profile), the Turbo credits (winc) Turbo's price service asks for them, and
//   the devnet SOL those credits cost. Read only, no key.
// - SpendLimit: the writer stops once the credits charged in this run reach the limit (exit code 4); the job
//   stays queued. scripts/e2e asks the owner whether to raise the limit and starts the writer again.
// - topup(): buys Turbo credits with devnet SOL (Turbo SDK `topUpWithTokens`): turbo-dev only, at most
//   TOPUP_MAX_SOL a time, after showing the amount, the balances and what it buys, and the owner typing
//   "topup" on a terminal. Only the project owner runs it (it is denied to Claude in .claude/settings.json).
//
// The writer uploads signed data items with an unauthenticated client, so Turbo charges the publisher's credit
// balance: there is no automatic payment from SOL while uploading. Nothing here prints a key; the Solana
// transaction id of a top-up is public.

import { createInterface } from 'node:readline/promises';
import { SolanaToken, TurboAuthenticatedPaymentService } from '@ardrive/turbo-sdk';
import { ConfigError } from './config.mjs';
import { loadTransactionSigner } from './signer.mjs';

/** At most this much devnet SOL per top-up. */
export const TOPUP_MAX_SOL = 1;
/** The public Solana devnet RPC, used when SOLANA_RPC_URL is empty. */
export const SOLANA_DEVNET_RPC = 'https://api.devnet.solana.com';
/** Solana devnet's genesis hash: a top-up refuses any other network. */
export const SOLANA_DEVNET_GENESIS = 'EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG';
/** Lamports in one SOL. */
const LAMPORTS_PER_SOL = 1_000_000_000n;
/** winc in one Turbo credit. */
const WINC_PER_CREDIT = 1e12;

/**
 * Bytes uploaded per voter of each proof profile, measured in phase 12's 1,024-voter runs (all items: ballot
 * proofs, layer proofs, trees, list, manifest, aggregate; data-item headers included), rounded up, and a fixed
 * part for a small election's trees and proofs. BabyBear⁴ ~152 MB, BabyBear⁸ ~411 MB for 1,024 voters.
 */
export const BYTES_PER_VOTER = Object.freeze({ babybear4: 150_000, babybear8: 405_000 });
export const FIXED_BYTES = 4_000_000;

/** The limit is this many times the estimate (the owner's decision). */
export const LIMIT_FACTOR = 1.5;

/** Estimated upload bytes of an election of `voters` voters in `profile`. */
export function estimateBytes(voters, profile) {
  const per = BYTES_PER_VOTER[profile];
  if (per === undefined) throw new ConfigError('profile: babybear4 or babybear8');
  if (!Number.isInteger(voters) || voters < 1) throw new ConfigError('voters: a positive whole number');
  return FIXED_BYTES + voters * per;
}

/** A decimal SOL amount ("0.15") as lamports; refuses anything else, zero and more than `max` SOL. */
export function parseSol(text, max = TOPUP_MAX_SOL) {
  if (typeof text !== 'string' || !/^\d+(\.\d{1,9})?$/.test(text)) throw new ConfigError('--sol: a decimal amount of SOL, such as 0.15');
  const [whole, frac = ''] = text.split('.');
  const lamports = BigInt(whole) * LAMPORTS_PER_SOL + BigInt(frac.padEnd(9, '0'));
  if (lamports <= 0n) throw new ConfigError('--sol: more than zero');
  if (lamports > BigInt(max) * LAMPORTS_PER_SOL) throw new ConfigError(`--sol: at most ${max} SOL a time`);
  return lamports;
}

/** Lamports as SOL text, without trailing zeros. */
export function solText(lamports) {
  const whole = lamports / LAMPORTS_PER_SOL;
  const frac = (lamports % LAMPORTS_PER_SOL).toString().padStart(9, '0').replace(/0+$/, '');
  return frac ? `${whole}.${frac}` : `${whole}`;
}

/** winc as Turbo credits, four decimals. */
export const creditsText = (winc) => (Number(winc) / WINC_PER_CREDIT).toFixed(4);

/** The winc in a Turbo price answer (`{"winc":"10661631154", …}`). */
async function wincOf(res, what) {
  if (!res.ok) throw new Error(`${what}: HTTP ${res.status}`);
  const body = await res.json();
  const w = String(body?.winc ?? '');
  if (!/^\d+$/.test(w)) throw new Error(`${what}: unreadable answer`);
  return BigInt(w);
}

/**
 * What an election of `voters` voters in `profile` would cost on turbo-dev: Turbo's own prices for the
 * estimated bytes and for one SOL. The free tier (100 MiB per wallet, once) is not taken off: the real charge
 * can be lower. `limitWinc` is the run's spending limit.
 * @param {{payment:string}} endpoints
 */
export async function estimate(endpoints, voters, profile, fetchImpl = fetch) {
  const bytes = estimateBytes(voters, profile);
  const [winc, wincPerSol] = await Promise.all([
    fetchImpl(`${endpoints.payment}/v1/price/bytes/${bytes}`).then((r) => wincOf(r, 'Turbo byte price')),
    fetchImpl(`${endpoints.payment}/v1/price/solana/${LAMPORTS_PER_SOL}`).then((r) => wincOf(r, 'Turbo SOL price')),
  ]);
  if (wincPerSol === 0n) throw new Error('Turbo SOL price: zero');
  const lamports = (winc * LAMPORTS_PER_SOL + wincPerSol - 1n) / wincPerSol;
  const limitWinc = BigInt(Math.ceil(Number(winc) * LIMIT_FACTOR));
  return {
    voters,
    profile,
    bytes,
    winc: winc.toString(),
    credits: creditsText(winc),
    wincPerSol: wincPerSol.toString(),
    sol: solText(lamports),
    limitWinc: limitWinc.toString(),
    limitCredits: creditsText(limitWinc),
  };
}

/** The credits charged in one writer run, against a limit (`null`: no limit). */
export class SpendLimit {
  constructor(maxWinc = null) {
    if (maxWinc !== null && (typeof maxWinc !== 'bigint' || maxWinc <= 0n)) throw new ConfigError('--max-winc: more than zero');
    this.max = maxWinc;
    this.spent = 0n;
  }

  add(winc) {
    this.spent += winc;
  }

  /** True once the charges reach the limit: the writer stops after the job it finished. */
  get reached() {
    return this.max !== null && this.spent >= this.max;
  }
}

/** A Solana JSON-RPC call by fetch (two read methods only: the genesis hash and a balance). */
async function solanaRpc(url, method, params, fetchImpl) {
  const res = await fetchImpl(url, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }),
  });
  if (!res.ok) throw new Error(`Solana RPC ${method}: HTTP ${res.status}`);
  const body = await res.json();
  if (body?.error || body?.result === undefined) throw new Error(`Solana RPC ${method}: no result`);
  return body.result;
}

/**
 * `topup --sol X`: buys Turbo credits on turbo-dev with X devnet SOL from the publisher's wallet.
 *
 * Refuses another profile, a missing terminal, more than TOPUP_MAX_SOL, a Solana RPC that is not devnet and
 * an amount above the wallet's SOL. Shows the publisher's address, its SOL and credits, and what the amount
 * buys; sends only after the owner types "topup".
 * @param {ReturnType<import('./config.mjs').writerConfig>} config
 * @param {{sol:string}} args
 */
export async function topup(config, { sol }, { input = process.stdin, output = process.stderr, fetchImpl = fetch, makePayment = defaultPayment, print = (l) => output.write(`${l}\n`) } = {}) {
  if (config.profile !== 'turbo-dev') throw new ConfigError('topup is for turbo-dev only (devnet SOL); it never runs on arweave-mainnet');
  const lamports = parseSol(sol);
  if (!input.isTTY || !output.isTTY) throw new ConfigError('topup needs a terminal to confirm');
  const signer = loadTransactionSigner(config);
  const rpc = config.secret('SOLANA_RPC_URL') || SOLANA_DEVNET_RPC;
  const genesis = await solanaRpc(rpc, 'getGenesisHash', [], fetchImpl);
  if (genesis !== SOLANA_DEVNET_GENESIS) throw new ConfigError('SOLANA_RPC_URL: not Solana devnet');
  const balance = BigInt((await solanaRpc(rpc, 'getBalance', [signer.address, { commitment: 'confirmed' }], fetchImpl))?.value ?? 0);
  const payment = config.endpoints.payment;
  const buys = await fetchImpl(`${payment}/v1/price/solana/${lamports}`).then((r) => wincOf(r, 'Turbo SOL price'));
  const credit = await fetchImpl(`${payment}/v1/account/balance/solana?address=${encodeURIComponent(signer.address)}`)
    .then(async (r) => (r.ok ? BigInt(String((await r.json())?.winc ?? '0')) : 0n))
    .catch(() => 0n);
  print(`turbo-dev top-up from ${signer.address}`);
  print(`  devnet SOL now:     ${solText(balance)}`);
  print(`  Turbo credits now:  ${creditsText(credit)}`);
  print(`  send:               ${solText(lamports)} devnet SOL (test money, not real) → about ${creditsText(buys)} credits`);
  // Leave room for the transfer fee (5,000 lamports a signature; 0.001 SOL is generous).
  if (balance < lamports + 1_000_000n) throw new ConfigError('the wallet has too little devnet SOL for this amount and its fee');
  const rl = createInterface({ input, output });
  try {
    const a = await rl.question('Type topup to send it: ');
    if (a.trim() !== 'topup') throw new ConfigError('not confirmed');
  } finally {
    rl.close();
  }
  const res = await makePayment({ payment, rpc, signer }).topUpWithTokens({ tokenAmount: lamports.toString() });
  print(`  sent: Solana transaction ${res?.id ?? '(id unknown)'}; credited ${creditsText(res?.winc ?? 0)} credits`);
  return 0;
}

/** The Turbo SDK's payment client with our transaction signer and a Solana devnet connection. */
function defaultPayment({ payment, rpc, signer }) {
  return new TurboAuthenticatedPaymentService({
    url: payment,
    token: 'solana',
    signer,
    tokenTools: new SolanaToken({ gatewayUrl: rpc }),
  });
}
