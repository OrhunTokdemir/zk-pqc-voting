// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Paying for turbo-dev uploads (docs/decisions.md, "turbo-dev'de kredi alma ve harcama sınırı") and staying inside
// the free tier on Arweave mainnet ("Arweave ana ağı koşusu"):
//
// - estimate(): what an election of N voters would upload and cost on turbo-dev: bytes (from the measured
//   size per voter of each proof profile), the Turbo credits (winc) Turbo's price service asks for them, and
//   the devnet SOL those credits cost. Read only, no key.
// - SpendLimit: the writer stops once the credits charged in this run reach the limit (exit code 4); the job
//   stays queued. scripts/e2e asks the owner whether to raise the limit and starts the writer again.
// - topup(): buys Turbo credits with devnet SOL (Turbo SDK `topUpWithTokens`): turbo-dev only, at most
//   TOPUP_MAX_SOL a time, after showing the amount, the balances and what it buys, and the owner typing
//   "topup" on a terminal. Only the project owner runs it (it is denied to Claude in .claude/settings.json).
// - planMainnet(): before a mainnet run, whether the whole election fits what the wallet may still upload for
//   free. Read only. ByteLimit then stops the writer BEFORE it would send more than that: nothing is ever paid
//   on mainnet, and what was sent there cannot be taken back.
//
// The writer uploads signed data items with an unauthenticated client, so Turbo charges the publisher's credit
// balance: there is no automatic payment from SOL while uploading. Nothing here prints a key; the Solana
// transaction id of a top-up is public.

import { createInterface } from 'node:readline/promises';
import { SolanaToken, TurboAuthenticatedPaymentService } from '@ardrive/turbo-sdk';
import { ConfigError } from './config.mjs';
import { question } from './retry.mjs';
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

/** The winc in an answer of Turbo's payment service (`{"winc":"10661631154", …}`). */
function wincOf(res, what) {
  if (!res.ok) throw new Error(`${what}: HTTP ${res.status}`);
  let winc;
  try {
    winc = String(JSON.parse(res.text).winc ?? '');
  } catch {
    winc = '';
  }
  if (!/^\d+$/.test(winc)) throw new Error(`${what}: unreadable answer`);
  return BigInt(winc);
}

/** What `what` costs on turbo-dev, in winc: `path` is `bytes/N` or `solana/LAMPORTS`. */
const priceOf = async (payment, path, what, options) => wincOf(await question(`${payment}/v1/price/${path}`, what, options), what);

/** The Turbo credits (winc) of a Solana address on turbo-dev; 0 for an address that Turbo does not know (HTTP 404). */
export async function creditOf(payment, address, options = {}) {
  const res = await question(`${payment}/v1/account/balance/solana?address=${encodeURIComponent(address)}`, 'Turbo balance', options);
  return res.status === 404 ? 0n : wincOf(res, 'Turbo balance');
}

/**
 * What of turbo-dev does not work now: `upload` (takes the items), `price` (what a byte costs) and `gateway` (reading the
 * items back, which the verifier needs). An empty list: everything answers. On 2026-12-24 the last two were down for a
 * while, and a run found out only after minutes of building and a question about Sepolia. No key, nothing is sent.
 * @param {{upload:string, payment:string, gateway:string}} endpoints
 */
export async function outOfOrder(endpoints, options = {}) {
  const parts = { upload: `${endpoints.upload}/info`, price: `${endpoints.payment}/v1/price/bytes/1`, gateway: `${endpoints.gateway}/info` };
  const answers = await Promise.all(
    // Fewer tries than for a real question: somebody waits for this.
    Object.entries(parts).map(([part, url]) => question(url, part, { tries: 4, ...options }).then(() => null, () => part)),
  );
  return answers.filter((part) => part !== null);
}

/**
 * What an election of `voters` voters in `profile` would cost on turbo-dev: Turbo's own prices for the
 * estimated bytes and for one SOL. The free tier (100 MiB per wallet, once) is not taken off: the real charge
 * can be lower. `limitWinc` is the run's spending limit.
 * @param {{payment:string}} endpoints
 */
export async function estimate(endpoints, voters, profile, options = {}) {
  const bytes = estimateBytes(voters, profile);
  const [winc, wincPerSol] = await Promise.all([
    priceOf(endpoints.payment, `bytes/${bytes}`, 'Turbo byte price', options),
    priceOf(endpoints.payment, `solana/${LAMPORTS_PER_SOL}`, 'Turbo SOL price', options),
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

/**
 * Sizes of a mainnet run. One 64-voter BabyBear⁴ election is what the free tier has room for, and what was measured:
 * 9,206,125 and 9,235,372 bytes (reports/2026-12-22-sepolia-turbo-dev-64oy-bb4 and …-slots; 63 ballot proofs of about
 * 122,900 bytes, everything else about 1.5 MB). Both numbers are rounded up, so that the estimate, 9.6 MB, is above
 * the real size: an election that stops halfway would stay on Arweave unfinished.
 */
export const MAINNET_MAX_VOTERS = 64;
export const MAINNET_BYTES_PER_VOTER = 125_000;
export const MAINNET_FIXED_BYTES = 1_600_000;

/** Estimated upload bytes of a mainnet run (an upper estimate); refuses an election that was not measured. */
export function mainnetBytes(voters, profile) {
  if (profile !== 'babybear4') throw new ConfigError('arweave-mainnet: babybear4 only (a BabyBear⁸ election does not fit the free tier)');
  if (!Number.isInteger(voters) || voters < 1 || voters > MAINNET_MAX_VOTERS) throw new ConfigError(`arweave-mainnet: 1 to ${MAINNET_MAX_VOTERS} voters`);
  return MAINNET_FIXED_BYTES + voters * MAINNET_BYTES_PER_VOTER;
}

/** A JSON answer that must be there: any failure is an error, never "nothing known, go on". */
async function getJson(url, what, fetchImpl) {
  const res = await fetchImpl(url);
  if (!res.ok) throw new Error(`${what}: HTTP ${res.status}`);
  return res.json();
}

const byteCount = (n) => Number.isSafeInteger(n) && n >= 0;

/**
 * What `address` may still upload for free, as Turbo answers it: `freeBytes` in total and `maxItemBytes` for one data
 * item. The SDK's getFreeStatus is not used: it turns a missing answer into `null`, which also means "no limit".
 * Turbo has a second limit of the same size for the network (IP range) the upload comes from; it cannot be asked for.
 * @param {{upload:string, payment:string}} endpoints
 */
export async function freeTier(endpoints, address, fetchImpl = fetch) {
  const [status, info] = await Promise.all([
    getJson(`${endpoints.payment}/v1/account/free?address=${encodeURIComponent(address)}`, 'Turbo free allowance', fetchImpl),
    getJson(`${endpoints.upload}/info`, 'Turbo info', fetchImpl),
  ]);
  const freeBytes = status?.bytesRemaining;
  const maxItemBytes = info?.freeTier?.maxItemBytes;
  if (!byteCount(freeBytes) || !byteCount(maxItemBytes)) throw new Error('Turbo free allowance: unreadable answer');
  return { freeBytes, maxItemBytes };
}

/**
 * The check before a mainnet run: the estimated size against the free allowance, and a wallet without Turbo credits,
 * so that there is nothing Turbo could charge. Throws a ConfigError when the run must not start.
 * @param {{upload:string, payment:string}} endpoints
 */
export async function planMainnet(endpoints, { address, credit, voters, profile }, fetchImpl = fetch) {
  const bytes = mainnetBytes(voters, profile);
  const { freeBytes, maxItemBytes } = await freeTier(endpoints, address, fetchImpl);
  refuseCredits(credit);
  if (bytes > freeBytes) {
    throw new ConfigError(`arweave-mainnet: the election needs about ${bytes} bytes, this wallet may upload ${freeBytes} more for free; nothing was sent`);
  }
  return { voters, profile, publisher: address, bytes, freeBytes, maxItemBytes };
}

/** A mainnet run needs a wallet without Turbo credits: then an upload outside the free tier is refused, not charged. */
export function refuseCredits(credit) {
  if (credit !== 0n) throw new ConfigError('arweave-mainnet: this wallet has Turbo credits, which an upload could spend; use a wallet without credits');
}

/** Thrown before an upload that does not fit the free tier. */
export class ByteLimitError extends Error {
  name = 'ByteLimitError';
}

/** The bytes one writer run may send, in total and for one data item (`null`: no limit). */
export class ByteLimit {
  constructor(maxBytes = null, maxItemBytes = null) {
    this.max = maxBytes;
    this.maxItem = maxItemBytes;
    this.sent = 0;
  }

  /** Called with the sizes of all data items an upload would send, before the first of them goes out. */
  admit(sizes) {
    if (this.maxItem !== null && sizes.some((s) => s > this.maxItem)) throw new ByteLimitError(`a data item is larger than the free ${this.maxItem} bytes`);
    const total = sizes.reduce((a, s) => a + s, 0);
    if (this.max !== null && this.sent + total > this.max) throw new ByteLimitError(`${this.sent} bytes sent, the next item needs ${total}, the limit is ${this.max}`);
  }

  /** Counts one upload before it is sent: one whose answer is lost may have used the allowance too. It must still fit. */
  take(bytes) {
    this.admit([bytes]);
    this.sent += bytes;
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
  const buys = await priceOf(payment, `solana/${lamports}`, 'Turbo SOL price', { fetchImpl });
  // Only shown: without an answer the owner still sees what the amount buys.
  const credit = await creditOf(payment, signer.address, { fetchImpl }).catch(() => 0n);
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
