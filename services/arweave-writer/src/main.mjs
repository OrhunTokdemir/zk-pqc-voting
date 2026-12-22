#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// arweave-writer: uploads the voting database's Arweave items, one queued job at a time, in queue order
// (ballot proofs in N_e order).
//
// Usage (from the repository root; settings from the env layers, see config.mjs):
//   node services/arweave-writer/src/main.mjs run [--once] [--allow-paid [--max-winc N]]
//       Take `arweave_upload` jobs until stopped (Ctrl+C finishes the current job first). --once stops when
//       the queue is empty. A Turbo upload that was charged credits stops the writer (exit code 3) unless
//       --allow-paid is given, which only turbo-dev accepts (devnet credits, no real money). With --max-winc
//       the writer stops (exit code 4) once this run's charges reach N winc; the job stays queued.
//   node services/arweave-writer/src/main.mjs estimate --voters N --profile babybear4|babybear8
//       Read only, turbo-dev: the estimated bytes, credits and devnet SOL of such an election, and the
//       spending limit (1.5 × the estimate) scripts/e2e gives the writer (funding.mjs).
//   node services/arweave-writer/src/main.mjs topup --sol X
//       turbo-dev only, the OWNER's own command (make turbo-dev-topup): buys Turbo credits with X devnet SOL
//       (at most 1) after showing the balances and the owner typing "topup" on a terminal.
//   node services/arweave-writer/src/main.mjs address
//       The publisher's Solana address (for the manifest) and its Arweave owner address (for GraphQL).
//   node services/arweave-writer/src/main.mjs preflight
//       Read only: profile, endpoints, publisher, Turbo credits and free tier, what is waiting to upload.
//
// arweave-mainnet (permanent) also needs ARWEAVE_MAINNET_MAX_AR > 0 and the owner typing the profile name on a
// terminal; this writer never pays for an upload there. Only the project owner runs it (CLAUDE.md §2).
//
// Exit codes: 0 done, 1 runtime error, 2 configuration or usage error, 3 stopped after a paid upload, 4 stopped
// at the spending limit (--max-winc).
// Output never contains a key, a password, an N_e or a ballot's data item id.

import { createHash } from 'node:crypto';
import { realpathSync } from 'node:fs';
import { createInterface } from 'node:readline/promises';
import { fileURLToPath } from 'node:url';
import bs58 from 'bs58';
import pg from 'pg';
import { ConfigError, writerConfig } from './config.mjs';
import { MAX_CHUNK_BYTES } from './format.mjs';
import { SpendLimit, creditsText, estimate, topup } from './funding.mjs';
import { profileLabel, serveMetrics, writerMetrics } from './metrics.mjs';
import { Waiter, connectionConfig } from './queue.mjs';
import { loadPublisher } from './signer.mjs';
import { transportFor } from './transport.mjs';
import { processOne } from './worker.mjs';

const log = (line) => process.stderr.write(`arweave-writer: ${line}\n`);

/** Arweave-style owner address of an Ed25519 public key: base64url(SHA-256(key)), what GraphQL filters on. */
export const ownerAddress = (base58PublicKey) => createHash('sha256').update(bs58.decode(base58PublicKey)).digest('base64url');

class UsageError extends Error {}

function parseArgs(argv) {
  const [command, ...rest] = argv;
  const usage = 'usage: main.mjs run [--once] [--allow-paid [--max-winc N]] | address | preflight | estimate --voters N --profile P | topup --sol X';
  if (!['run', 'address', 'preflight', 'estimate', 'topup'].includes(command)) throw new UsageError(usage);
  // Options: flags, and options with one value.
  const takesValue = { run: ['--max-winc'], estimate: ['--voters', '--profile'], topup: ['--sol'], address: [], preflight: [] }[command];
  const flagsOf = { run: ['--once', '--allow-paid'], estimate: [], topup: [], address: [], preflight: [] }[command];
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
  const out = { command, once: flags.has('--once'), allowPaid: flags.has('--allow-paid'), maxWinc: null };
  if (values['--max-winc'] !== undefined) {
    if (!/^[1-9]\d*$/.test(values['--max-winc'])) throw new UsageError('--max-winc: a whole number of winc above zero');
    if (!out.allowPaid) throw new UsageError('--max-winc goes with --allow-paid');
    out.maxWinc = BigInt(values['--max-winc']);
  }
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

/** The guard for the permanent network: a budget switch and a typed confirmation on a terminal. */
export async function confirmMainnet(config, { input = process.stdin, output = process.stderr } = {}) {
  if (config.profile !== 'arweave-mainnet') return;
  if (!(config.mainnetMaxAr > 0)) throw new ConfigError('arweave-mainnet is off (ARWEAVE_MAINNET_MAX_AR=0)');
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

async function run(config, { once, allowPaid, maxWinc = null }) {
  if (allowPaid && config.profile !== 'turbo-dev') throw new ConfigError('--allow-paid is for turbo-dev only');
  await confirmMainnet(config);
  const publisher = loadPublisher(config);
  const stats = {};
  const transport = await transportFor(config.endpoints, stats);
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
  const ctx = { profile: config.profile, publisher, transport, metrics };
  try {
    while (!stopping) {
      const r = await processOne(pool, ctx);
      if (!r) {
        if (once) break;
        await waiter.wait();
        continue;
      }
      if (!r.ok) {
        log(`job ${r.job}: ${r.errorKind}${r.failed ? ' (failed for good; see the admin panel)' : ', will retry'}`);
        continue;
      }
      done += 1;
      // Ballot proofs: no id in the log (the log is not where a ballot's item is looked up).
      const where = r.kind === 'ballot-proof' ? '' : ` index ${r.indexId}`;
      log(`item ${r.item} (${r.kind}): ${r.already ? 'already recorded' : `${r.sent}/${r.items} data items sent`}${where}`);
      const stopCode = afterCharge(r.winc, { allowPaid, limit });
      if (stopCode !== null) {
        code = stopCode;
        break;
      }
    }
  } finally {
    await waiter.close();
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
    const info = await fetch(`${config.endpoints.upload}/info`).then((r) => (r.ok ? r.json() : null)).catch(() => null);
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

async function main(argv) {
  let args;
  try {
    args = parseArgs(argv);
  } catch (e) {
    log(e.message);
    return 2;
  }
  try {
    const config = writerConfig();
    if (args.command === 'address') {
      const p = loadPublisher(config);
      console.log(JSON.stringify({ profile: config.profile, publisher: p.address, owner: ownerAddress(p.address) }));
      return 0;
    }
    if (args.command === 'preflight') return await preflight(config);
    if (args.command === 'estimate') {
      if (config.profile !== 'turbo-dev') throw new ConfigError('estimate is for turbo-dev (ARWEAVE_PROFILE=turbo-dev)');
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
    return 1;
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
