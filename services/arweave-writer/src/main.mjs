#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// arweave-writer: uploads the voting database's Arweave items, one queued job at a time, in queue order
// (ballot proofs in N_e order).
//
// Usage (from the repository root; settings from the env layers, see config.mjs):
//   node services/arweave-writer/src/main.mjs run [--once] [--free-only | --allow-paid [--max-winc N]] [--max-bytes N [--owner-confirmed]]
//       Take `arweave_upload` jobs until stopped (Ctrl+C finishes the current job first). --once stops when
//       the queue is empty. --free-only (turbo-dev): the writer stops (exit code 5) BEFORE it would send more than
//       the wallet may still upload for free, so that nothing is charged without a question. A Turbo upload that was charged credits stops the writer (exit code 3) unless
//       --allow-paid is given, which only turbo-dev accepts (devnet credits, no real money). With --max-winc
//       the writer stops (exit code 4) once this run's charges reach N winc; the job stays queued. --max-bytes
//       (arweave-mainnet only, required there): the writer stops (exit code 5) before it would send more than N
//       bytes in this run, or more than the wallet's free allowance if that is less.
//   node services/arweave-writer/src/main.mjs estimate --voters N --profile babybear4|babybear8
//       Read only, turbo-dev: the estimated bytes, credits and devnet SOL of such an election, and the
//       spending limit (1.5 × the estimate) scripts/e2e gives the writer (funding.mjs). On arweave-mainnet: the
//       estimated bytes and what the wallet may still upload for free; refused when the election does not fit.
//   node services/arweave-writer/src/main.mjs topup --sol X
//       turbo-dev only, the OWNER's own command (make turbo-dev-topup): buys Turbo credits with X devnet SOL
//       (at most 1) after showing the balances and the owner typing "topup" on a terminal.
//   node services/arweave-writer/src/main.mjs address
//       The publisher's Solana address (for the manifest) and its Arweave owner address (for GraphQL).
//   node services/arweave-writer/src/main.mjs preflight
//       Read only: profile, endpoints, publisher, Turbo credits and free tier, what is waiting to upload.
//
// arweave-mainnet (permanent) also needs ARWEAVE_MAINNET_MAX_AR > 0, a wallet without Turbo credits, and the owner
// typing the profile name on a terminal: here, or at the question of scripts/e2e, which then starts the writer in the
// background with --owner-confirmed. This writer never pays for an upload there. Only the project owner runs it
// (CLAUDE.md §2).
//
// Exit codes: 0 done, 1 runtime error, 2 configuration or usage error, 3 stopped after a paid upload, 4 stopped
// at the spending limit (--max-winc), 5 stopped at the end of the free tier (--free-only, --max-bytes, or Turbo asked for a
// payment).
// Output never contains a key, a password, an N_e or a ballot's data item id.

import { createHash } from 'node:crypto';
import { realpathSync } from 'node:fs';
import { createInterface } from 'node:readline/promises';
import { fileURLToPath } from 'node:url';
import bs58 from 'bs58';
import pg from 'pg';
import { ConfigError, writerConfig } from './config.mjs';
import { MAX_CHUNK_BYTES } from './format.mjs';
import { ByteLimit, SpendLimit, creditsText, estimate, freeTier, outOfOrder, planMainnet, refuseCredits, topup } from './funding.mjs';
import { profileLabel, serveMetrics, writerMetrics } from './metrics.mjs';
import { Notes } from './progress.mjs';
import { Waiter, connectionConfig } from './queue.mjs';
import { question, unanswered } from './retry.mjs';
import { loadPublisher } from './signer.mjs';
import { transportFor } from './transport.mjs';
import { PAYMENT_REQUIRED } from './upload.mjs';
import { processOne } from './worker.mjs';

const log = (line) => process.stderr.write(`arweave-writer: ${line}\n`);

/** Arweave-style owner address of an Ed25519 public key: base64url(SHA-256(key)), what GraphQL filters on. */
export const ownerAddress = (base58PublicKey) => createHash('sha256').update(bs58.decode(base58PublicKey)).digest('base64url');

class UsageError extends Error {}

function parseArgs(argv) {
  const [command, ...rest] = argv;
  const usage = 'usage: main.mjs run [--once] [--free-only | --allow-paid [--max-winc N]] [--max-bytes N [--owner-confirmed]] | address | reachable | preflight | estimate --voters N --profile P | topup --sol X';
  if (!['run', 'address', 'reachable', 'preflight', 'estimate', 'topup'].includes(command)) throw new UsageError(usage);
  // Options: flags, and options with one value.
  const takesValue = { run: ['--max-winc', '--max-bytes'], estimate: ['--voters', '--profile'], topup: ['--sol'], address: [], reachable: [], preflight: [] }[command];
  const flagsOf = { run: ['--once', '--allow-paid', '--free-only', '--owner-confirmed'], estimate: [], topup: [], address: [], reachable: [], preflight: [] }[command];
  const flags = new Set();
  const values = {};
  for (let i = 0; i < rest.length; i += 1) {
    const a = rest[i];
    if (flagsOf.includes(a)) {
      flags.add(a);
    } else if (takesValue.includes(a)) {
      if (rest[i + 1] === undefined || rest[i + 1].startsWith('--')) throw new UsageError(`${a} needs a value`);
      values[a] = rest[i + 1];
      i += 1;
    } else {
      throw new UsageError(`${command}: unknown option ${a}`);
    }
  }
  const out = { command, once: flags.has('--once'), allowPaid: flags.has('--allow-paid'), maxWinc: null, maxBytes: null, ownerConfirmed: flags.has('--owner-confirmed'), freeOnly: flags.has('--free-only') };
  if (out.freeOnly && out.allowPaid) throw new UsageError('--free-only and --allow-paid exclude each other');
  if (values['--max-winc'] !== undefined) {
    if (!/^[1-9]\d*$/.test(values['--max-winc'])) throw new UsageError('--max-winc: a whole number of winc above zero');
    if (!out.allowPaid) throw new UsageError('--max-winc goes with --allow-paid');
    out.maxWinc = BigInt(values['--max-winc']);
  }
  if (values['--max-bytes'] !== undefined) {
    if (!/^[1-9]\d{0,14}$/.test(values['--max-bytes'])) throw new UsageError('--max-bytes: a whole number of bytes above zero');
    if (out.allowPaid || out.freeOnly) throw new UsageError('--max-bytes is for arweave-mainnet, --allow-paid and --free-only for turbo-dev');
    out.maxBytes = Number(values['--max-bytes']);
  }
  if (out.ownerConfirmed && out.maxBytes === null) throw new UsageError('--owner-confirmed goes with --max-bytes');
  if (command === 'estimate') {
    if (!/^[1-9]\d*$/.test(values['--voters'] ?? '')) throw new UsageError('estimate: --voters N (a whole number above zero)');
    if (!['babybear4', 'babybear8'].includes(values['--profile'])) throw new UsageError('estimate: --profile babybear4 or babybear8');
    out.voters = Number(values['--voters']);
    out.profile = values['--profile'];
  }
  if (command === 'topup') {
    if (values['--sol'] === undefined) throw new UsageError('topup: --sol X (devnet SOL, at most 1)');
    out.sol = values['--sol'];
  }
  return out;
}

/**
 * The guard for the permanent network: a switch in the settings, a byte limit, and the profile's name typed on a
 * terminal. `ownerConfirmed`: scripts/e2e asked that question itself, because the writer it starts runs in the
 * background and has no terminal.
 */
export async function confirmMainnet(config, { maxBytes = null, ownerConfirmed = false } = {}, { input = process.stdin, output = process.stderr } = {}) {
  if (config.profile !== 'arweave-mainnet') {
    if (maxBytes !== null || ownerConfirmed) throw new ConfigError('--max-bytes and --owner-confirmed are for arweave-mainnet only');
    return;
  }
  if (!(config.mainnetMaxAr > 0)) throw new ConfigError('arweave-mainnet is off (ARWEAVE_MAINNET_MAX_AR=0)');
  if (maxBytes === null) throw new ConfigError('arweave-mainnet needs --max-bytes: the most this run may send');
  if (ownerConfirmed) return;
  if (!input.isTTY || !output.isTTY) throw new ConfigError('arweave-mainnet needs a terminal to confirm');
  const rl = createInterface({ input, output });
  try {
    const a = await rl.question('Uploads to arweave-mainnet are PERMANENT. Type arweave-mainnet to continue: ');
    if (a.trim() !== 'arweave-mainnet') throw new ConfigError('not confirmed');
  } finally {
    rl.close();
  }
}

function dbPassword(config) {
  const text = config.secretFile('VOTING_DB_PASSWORD_FILE').toString('utf8').replace(/[\r\n]+$/, '');
  if (!text) throw new ConfigError('VOTING_DB_PASSWORD_FILE: empty');
  return text;
}

function newPool(config) {
  const pool = new pg.Pool({ ...connectionConfig(config.db, dbPassword(config)), max: 2 });
  pool.on('error', () => {}); // an idle client's error; the next query reports it
  return pool;
}

/** Whether the configured schema has the writer's tables (the voting server's migrations make them). */
async function hasTables(pool) {
  const { rows } = await pool.query("SELECT to_regclass('jobs') IS NOT NULL AS ok, to_regclass('arweave_items') IS NOT NULL AS items");
  return rows[0].ok && rows[0].items;
}

async function openPool(config) {
  const pool = newPool(config);
  if (!(await hasTables(pool))) {
    await pool.end();
    throw new ConfigError('the voting database is not migrated (start the voting server once)');
  }
  return pool;
}

/** Reports the publisher's address and Turbo credits to the admin panel's `wallets` table (public data). */
async function reportWallet(pool, config, publisher, transport, metrics) {
  let credit = null;
  try {
    credit = await transport.balance(publisher.address);
  } catch {
    log('could not read the Turbo balance (the panel shows none)');
  }
  if (credit !== null) metrics.balance.set([profileLabel(config.profile)], Number(credit));
  await pool.query(
    `INSERT INTO wallets (role, chain, profile, address, credit) VALUES ('arweave_writer', 'solana', $1, $2, $3)
     ON CONFLICT (role, chain, profile) DO UPDATE SET address = EXCLUDED.address, credit = EXCLUDED.credit, updated_at = now()`,
    [config.profile, publisher.address, credit === null ? null : credit.toString()],
  );
}

/**
 * After a finished job charged `winc`: null to go on, or the exit code to stop with: 3 for a paid upload
 * without --allow-paid, 4 once the run's charges reach its limit (--max-winc). The job itself is done either
 * way; the next one stays queued.
 */
export function afterCharge(winc, { allowPaid, limit }) {
  if (winc > 0n && !allowPaid) {
    log(`the upload was charged ${winc} winc (free tier used up?); stopping. Run with --allow-paid on turbo-dev to go on.`);
    return 3;
  }
  limit.add(winc);
  if (limit.reached) {
    // scripts/e2e reads this line (spent and limit, winc) to ask the owner whether to go on.
    log(`spending limit reached: spent ${limit.spent} of ${limit.max} winc; stopping (the next job stays queued)`);
    return 4;
  }
  return null;
}

/**
 * After a job that was not done: null to go on (it is tried again later), or exit code 5 when the free tier has no
 * room for it: the byte limit stopped it before anything was sent, or Turbo asked for a payment.
 */
export function afterFailure(r) {
  if (r.overLimit) {
    log(`job ${r.job}: not sent (${r.overLimit}); stopping, the job stays queued`);
    return 5;
  }
  log(`job ${r.job}: ${r.errorKind}${r.failed ? ' (failed for good; see the admin panel)' : ', will retry'}`);
  if (r.errorKind !== PAYMENT_REQUIRED) return null;
  log('Turbo asks for a payment and the wallet has no credits for it (free tier used up?); stopping');
  return 5;
}

/** An upload that got lost at turbo-dev, as a log line (scripts/demo/run.mjs reads its first words). */
export function troubleText({ kind, waitMs, again }) {
  const what = kind === 'no_answer' ? `no answer from Turbo within ${waitMs / 1000} s` : 'Turbo confirmed a data item that it did not store';
  return `${what}; ${again ? 'sending the same content at once under a new id' : 'the job is tried again'}`;
}

async function run(config, { once, allowPaid, maxWinc = null, maxBytes = null, ownerConfirmed = false, freeOnly = false }) {
  if (allowPaid && config.profile !== 'turbo-dev') throw new ConfigError('--allow-paid is for turbo-dev only');
  if (freeOnly && config.profile !== 'turbo-dev') throw new ConfigError('--free-only is for turbo-dev only');
  await confirmMainnet(config, { maxBytes, ownerConfirmed });
  const publisher = loadPublisher(config);
  const stats = {};
  const transport = await transportFor(config.endpoints, stats);
  // Asked again here, not only by `estimate`: a wallet with credits or a used-up allowance stops before any upload.
  let byteLimit = null;
  if (config.profile === 'arweave-mainnet') {
    refuseCredits(await transport.balance(publisher.address));
    const free = await freeTier(config.endpoints, publisher.address);
    byteLimit = new ByteLimit(Math.min(maxBytes, free.freeBytes), free.maxItemBytes);
    log(`arweave-mainnet: at most ${byteLimit.max} bytes in this run, all inside the free tier`);
  } else if (freeOnly) {
    // An allowance that cannot be read is an error: without it the next upload could spend credits.
    const free = await freeTier(config.endpoints, publisher.address);
    byteLimit = new ByteLimit(free.freeBytes, free.maxItemBytes);
    log(`free uploads only: at most ${byteLimit.max} bytes in this run`);
  }
  const pool = await openPool(config);
  const metrics = writerMetrics();
  let metricsServer = null;
  if (config.metrics.port !== null) {
    metricsServer = await serveMetrics(metrics.registry, config.metrics);
    log(`metrics on http://${config.metrics.bind}:${config.metrics.port}/metrics`);
  }
  await reportWallet(pool, config, publisher, transport, metrics);
  const waiter = await new Waiter(connectionConfig(config.db, dbPassword(config))).start();
  log(`${config.profile} via ${config.endpoints.upload}; publisher ${publisher.address}; config ${config.source}`);

  let stopping = false;
  const stop = () => {
    stopping = true;
    waiter.close();
  };
  process.once('SIGINT', stop);
  process.once('SIGTERM', stop);

  let code = 0;
  let done = 0;
  const limit = new SpendLimit(maxWinc);
  if (maxWinc !== null) log(`spending limit for this run: ${maxWinc} winc (${creditsText(maxWinc)} credits)`);
  const notes = new Notes(pool);
  const ctx = { profile: config.profile, publisher, transport, metrics, notes, byteLimit, onTrouble: (what) => log(troubleText(what)) };
  try {
    while (!stopping) {
      const r = await processOne(pool, ctx);
      if (!r) {
        if (once) break;
        await waiter.wait();
        continue;
      }
      if (!r.ok) {
        const stopCode = afterFailure(r);
        if (stopCode === null) continue;
        // Turbo asked for a payment: it waits for the owner like an item over the limit.
        if (!r.overLimit) notes.atLimit(r.item);
        code = stopCode;
        break;
      }
      done += 1;
      // Ballot proofs: no id in the log (the log is not where a ballot's item is looked up).
      const where = r.kind === 'ballot-proof' ? '' : ` index ${r.indexId}`;
      log(`item ${r.item} (${r.kind}): ${r.already ? 'already recorded' : `${r.sent}/${r.items} data items sent`}${where}`);
      const stopCode = afterCharge(r.winc, { allowPaid, limit });
      if (stopCode !== null) {
        notes.atLimit(r.item);
        code = stopCode;
        break;
      }
    }
  } finally {
    await waiter.close();
    await notes.settled();
    await pool.end();
    metricsServer?.close();
  }
  log(`stopped after ${done} job(s)${stats.retries ? `, ${stats.retries} network retries` : ''}`);
  return code;
}

/**
 * What waits to be uploaded. Before the first run the schema has no tables yet: nothing waits, and the answer says so
 * (a run makes the tables after the owner's confirmation, which comes after this).
 */
async function pendingUploads(pool) {
  if (!(await hasTables(pool))) return { pendingItems: 0, pendingDataItems: 0, pendingBytesApprox: 0, database: 'no tables yet' };
  const { rows } = await pool.query('SELECT octet_length(payload) AS size FROM arweave_items WHERE index_id IS NULL');
  const sizes = rows.map((r) => Number(r.size));
  const pendingDataItems = sizes.reduce((a, s) => a + Math.ceil(s / MAX_CHUNK_BYTES) + 1, 0);
  // Payload plus about 1.5 KB of headers per data item (signature, owner, tags) and the index documents.
  return { pendingItems: sizes.length, pendingDataItems, pendingBytesApprox: sizes.reduce((a, s) => a + s, 0) + pendingDataItems * 1500 };
}

async function preflight(config) {
  const publisher = loadPublisher(config);
  const transport = await transportFor(config.endpoints, {});
  const out = { profile: config.profile, permanent: config.endpoints.permanent, upload: config.endpoints.upload, gateway: config.endpoints.gateway, publisher: publisher.address, owner: ownerAddress(publisher.address) };
  if (!config.endpoints.local) {
    out.creditWinc = (await transport.balance(publisher.address)).toString();
    const patience = config.endpoints.permanent ? { waitMs: null } : {};
    const info = await question(`${config.endpoints.upload}/info`, 'Turbo info', patience).then((r) => JSON.parse(r.text)).catch(() => null);
    out.freeItemBytes = info?.freeUploadLimitBytes ?? info?.freeTier?.maxItemBytes ?? null;
  }
  const pool = newPool(config);
  try {
    Object.assign(out, await pendingUploads(pool));
  } finally {
    await pool.end();
  }
  console.log(JSON.stringify(out, null, 2));
  return 0;
}

/** The exit code when turbo-dev does not work now: scripts/e2e tells the person so. */
const OUT_OF_ORDER = 6;

async function main(argv) {
  let args;
  let profile = null;
  try {
    args = parseArgs(argv);
  } catch (e) {
    log(e.message);
    return 2;
  }
  try {
    const config = writerConfig();
    profile = config.profile;
    if (args.command === 'reachable') {
      if (profile !== 'turbo-dev') throw new ConfigError('reachable is for turbo-dev only');
      const parts = await outOfOrder(config.endpoints);
      if (parts.length === 0) return 0;
      log(`turbo-dev is out of order: no answer from its ${parts.join(', ')}`);
      return OUT_OF_ORDER;
    }
    if (args.command === 'address') {
      const p = loadPublisher(config);
      console.log(JSON.stringify({ profile: config.profile, publisher: p.address, owner: ownerAddress(p.address) }));
      return 0;
    }
    if (args.command === 'preflight') return await preflight(config);
    if (args.command === 'estimate') {
      if (config.profile === 'arweave-mainnet') {
        const { address } = loadPublisher(config);
        const credit = await (await transportFor(config.endpoints, {})).balance(address);
        console.log(JSON.stringify(await planMainnet(config.endpoints, { address, credit, voters: args.voters, profile: args.profile })));
        return 0;
      }
      if (config.profile !== 'turbo-dev') throw new ConfigError('estimate is for turbo-dev and arweave-mainnet (ARWEAVE_PROFILE)');
      console.log(JSON.stringify(await estimate(config.endpoints, args.voters, args.profile)));
      return 0;
    }
    if (args.command === 'topup') return await topup(config, args);
    return await run(config, args);
  } catch (e) {
    if (e instanceof ConfigError || e instanceof UsageError) {
      log(e.message);
      return 2;
    }
    // Messages from our modules carry no values; a library's may, so only its kind is shown by default.
    log(`error: ${e?.name ?? 'Error'}${e?.code ? ` (${e.code})` : ''}: ${String(e?.message ?? '').slice(0, 200)}`);
    // Only for commands that just ask: after a top-up was sent, an error must not read as "nothing was sent".
    return profile === 'turbo-dev' && ['preflight', 'estimate'].includes(args.command) && unanswered(e) ? OUT_OF_ORDER : 1;
  }
}

const isEntryPoint = () => {
  try {
    return realpathSync(fileURLToPath(import.meta.url)) === realpathSync(process.argv[1] ?? '');
  } catch {
    return false;
  }
};

if (isEntryPoint()) {
  process.exitCode = await main(process.argv.slice(2));
}

export { main, parseArgs, pendingUploads };
