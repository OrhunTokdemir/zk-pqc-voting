// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The writer end to end on a real PostgreSQL (`make db-up`) and a real ArLocal that this test starts on a
// free port. Runs with `make test-arweave` (ZKV_TEST_ARWEAVE=1); skipped otherwise, so `npm test` needs
// neither.
//
// The test works in its own schema of the voting database (every migration applied by hand, dropped at
// the end), as the voting role, with a throwaway publisher key generated in memory. It checks the acceptance
// criteria of the writer:
//   - an item uploaded and read back through GraphQL (owner + tags) and the gateway is byte-identical, and
//     the ballot whose proof it is becomes `stored`;
//   - a job run twice, or run again after a crash that happened after sending, uploads each data item once;
//   - a bit flipped in a stored payload is refused before anything is sent, and a chunk changed on the way
//     back is refused by the reader;
//   - an election whose manifest names another publisher or profile is refused;
//   - what it does is noted for the panel while it happens, and of ballot proofs only how many are through;
//   - the look before a run (preflight) also works before the first run, when the schema has no tables.

import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import bs58 from 'bs58';
import pg from 'pg';
import { ROOT, writerConfig } from '../src/config.mjs';
import { checkIndex, reassemble, sha256Hex } from '../src/format.mjs';
import { signItem } from '../src/items.mjs';
import { ownerAddress, pendingUploads } from '../src/main.mjs';
import { Notes } from '../src/progress.mjs';
import { connectionConfig } from '../src/queue.mjs';
import { publisherFromSeed } from '../src/signer.mjs';
import { indexFilter } from '../src/tags.mjs';
import { arlocalTransport } from '../src/transport.mjs';
import { ByteLimit } from '../src/funding.mjs';
import { processOne } from '../src/worker.mjs';

const ENABLED = process.env.ZKV_TEST_ARWEAVE === '1';
const MIGRATION_DIR = join(ROOT, 'crates/db/migrations/voting');
const MIGRATIONS = readdirSync(MIGRATION_DIR).sort().map((f) => readFileSync(join(MIGRATION_DIR, f), 'utf8'));

const freePort = () => new Promise((resolve, reject) => {
  const s = createServer();
  s.once('error', reject);
  s.listen(0, '127.0.0.1', () => {
    const { port } = s.address();
    s.close(() => resolve(port));
  });
});

let arlocal;
let arlocalDir;
let gateway;
let pool;
let emptyPool; // a schema that was never made: the state before the first run
let schema;
let transport;
const publisher = publisherFromSeed(randomBytes(32));
const ELECTION = randomBytes(28).toString('hex');

async function startArlocal() {
  const port = await freePort();
  arlocalDir = mkdtempSync(join(tmpdir(), 'zkv-arlocal-'));
  const bin = join(ROOT, 'tools/arlocal/node_modules/arlocal/bin/index.js');
  arlocal = spawn(process.execPath, ['--require', join(ROOT, 'tools/arlocal/bind-localhost.cjs'), bin, String(port), '--dbpath', 'db', '--hidelogs'], {
    cwd: arlocalDir,
    stdio: 'ignore',
  });
  gateway = `http://127.0.0.1:${port}`;
  for (let i = 0; i < 100; i++) {
    if (await fetch(`${gateway}/info`).then((r) => r.ok).catch(() => false)) return;
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error('ArLocal did not start (installed? npm --prefix tools/arlocal ci --allow-git=all)');
}

before(async () => {
  if (!ENABLED) return;
  await startArlocal();
  transport = await arlocalTransport({ upload: gateway, gateway });
  // The configured voting database (POSTGRES_PORT, VOTING_DB_NAME, the voting role's password file).
  const config = writerConfig();
  const password = config.secretFile('VOTING_DB_PASSWORD_FILE').toString('utf8').replace(/[\r\n]+$/, '');
  schema = `writer_test_${process.pid}_${randomBytes(3).toString('hex')}`;
  const admin = new pg.Client(connectionConfig({ ...config.db, schema: 'public' }, password));
  await admin.connect();
  await admin.query(`CREATE SCHEMA "${schema}"`);
  await admin.end();
  pool = new pg.Pool({ ...connectionConfig({ ...config.db, schema }, password), max: 4 });
  emptyPool = new pg.Pool({ ...connectionConfig({ ...config.db, schema: `${schema}_never_made` }, password), max: 1 });
  for (const sql of MIGRATIONS) await pool.query(sql);
  await pool.query(
    `INSERT INTO elections (election_id, manifest, registration_cutoff, preparation_start, preparation_end,
                            voting_start, voting_end, arweave_profile, arweave_publisher)
     VALUES (decode($1, 'hex'), '\\x00', 1, 2, 3, 4, 5, 'arlocal', $2)`,
    [ELECTION, publisher.address],
  );
});

after(async () => {
  if (!ENABLED) return;
  if (pool) {
    await pool.query(`DROP SCHEMA "${schema}" CASCADE`).catch(() => {});
    await pool.end();
  }
  await emptyPool?.end();
  arlocal?.kill('SIGTERM');
  if (arlocalDir) rmSync(arlocalDir, { recursive: true, force: true });
});

/** Inserts an item and its upload job, as the voting server does; returns the row id. */
async function queueItem(kind, bytes, proofId = null, election = ELECTION, layer = null) {
  const { rows } = await pool.query(
    `INSERT INTO arweave_items (election_id, kind, proof_id, layer, payload, sha256)
     VALUES (decode($1, 'hex'), $2, decode($3, 'hex'), $4, $5, decode($6, 'hex')) RETURNING id`,
    [election, kind, proofId, layer, bytes, sha256Hex(bytes)],
  );
  await requeue(rows[0].id);
  return Number(rows[0].id);
}
const requeue = (item) => pool.query("INSERT INTO jobs (kind, payload) VALUES ('arweave_upload', $1)", [{ item: Number(item) }]);
const ctx = () => ({ profile: 'arlocal', publisher, transport });

test('before the first run nothing waits and the answer says why; afterwards waiting items are counted', { skip: !ENABLED }, async () => {
  assert.deepEqual(await pendingUploads(emptyPool), { pendingItems: 0, pendingDataItems: 0, pendingBytesApprox: 0, database: 'no tables yet' });
  assert.deepEqual(await pendingUploads(pool), { pendingItems: 0, pendingDataItems: 0, pendingBytesApprox: 0 });
  const id = await queueItem('manifest', randomBytes(1000));
  // One data item for the payload and one for its index document.
  assert.deepEqual(await pendingUploads(pool), { pendingItems: 1, pendingDataItems: 2, pendingBytesApprox: 1000 + 2 * 1500 });
  // Removed again: the tests below count their own items.
  await pool.query("DELETE FROM jobs WHERE payload->>'item' = $1", [String(id)]);
  await pool.query('DELETE FROM arweave_items WHERE id = $1', [id]);
});

/** Everything a reader does: find the index by owner + tags, check it, fetch and check the chunks. */
async function readBack({ kind, proofId, layer, sha256 }) {
  const res = await fetch(`${gateway}/graphql`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({
      query: 'query($o:[String!],$t:[TagFilter!]){transactions(owners:$o,tags:$t){edges{node{id}}}}',
      variables: { o: [ownerAddress(publisher.address)], t: indexFilter({ kind, electionId: ELECTION, proofId, layer, sha256 }) },
    }),
  });
  const edges = (await res.json()).data.transactions.edges;
  assert.equal(edges.length, 1, 'exactly one index');
  const index = checkIndex(JSON.parse((await transport.fetch(edges[0].node.id)).toString('utf8')));
  const chunks = [];
  for (const c of index.chunks) chunks.push(await transport.fetch(c.id));
  return { indexId: edges[0].node.id, index, chunks };
}

test('an item goes up in chunks, comes back byte-identical, and its ballot becomes stored', { skip: !ENABLED }, async () => {
  const ne = randomBytes(32).toString('hex');
  await pool.query(
    `INSERT INTO ballots (election_id, nullifier, vote, proof, state, proof_valid, receipt)
     VALUES (decode($1, 'hex'), decode($2, 'hex'), 1, '\\x01', 'verified', true, '\\x02')`,
    [ELECTION, ne],
  );
  const bytes = randomBytes(230_000);
  const item = await queueItem('ballot-proof', bytes, ne);
  const r = await processOne(pool, ctx());
  assert.equal(r.ok, true, r.errorKind);
  assert.deepEqual([r.items, r.sent], [4, 4]);

  const back = await readBack({ kind: 'ballot-proof', proofId: ne, sha256: sha256Hex(bytes) });
  assert.ok(reassemble(back.index, back.chunks).equals(bytes), 'byte-identical');
  const { rows } = await pool.query(
    'SELECT index_id, chunk_ids, uploaded_bytes, credits_winc::text FROM arweave_items WHERE id = $1',
    [item],
  );
  assert.equal(rows[0].index_id, back.indexId);
  assert.deepEqual(rows[0].chunk_ids, back.index.chunks.map((c) => c.id));
  // Its cost is recorded with it: every data item it sent (payload, signatures, tags), and no credit on ArLocal.
  assert.ok(Number(rows[0].uploaded_bytes) > bytes.length, `uploaded_bytes ${rows[0].uploaded_bytes}`);
  assert.equal(rows[0].credits_winc, '0');
  const state = await pool.query("SELECT state FROM ballots WHERE nullifier = decode($1, 'hex')", [ne]);
  assert.equal(state.rows[0].state, 'stored');

  // A chunk changed on the way back (a lying gateway): the reader refuses it.
  const bad = back.chunks.map((c) => Buffer.from(c));
  bad[2][0] ^= 0x80;
  assert.throws(() => reassemble(back.index, bad), /chunk 2/);
});

test('a job run twice, or again after a crash that followed the upload, sends each data item once', { skip: !ENABLED }, async () => {
  const bytes = randomBytes(120_000);
  const item = await queueItem('voting-tree', bytes);
  // "Crash": a previous attempt signed and sent every data item, then died before recording them.
  const signed = await signItem({ kind: 'voting-tree', electionId: ELECTION, proofId: null, bytes }, publisher);
  for (const d of [...signed.chunks, signed.index]) await transport.send(d);
  const r = await processOne(pool, ctx());
  assert.equal(r.ok, true);
  assert.deepEqual([r.items, r.sent], [3, 0], 'nothing sent again');
  assert.equal(r.indexId, signed.index.id);
  // Nothing was sent by this upload, so it cost nothing (the crashed attempt's cost is not known).
  const cost = await pool.query('SELECT uploaded_bytes, credits_winc::text FROM arweave_items WHERE id = $1', [item]);
  assert.deepEqual([Number(cost.rows[0].uploaded_bytes), cost.rows[0].credits_winc], [0, '0']);

  // The same job queued again (e.g. by hand): already recorded, nothing sent.
  await requeue(item);
  const again = await processOne(pool, ctx());
  assert.equal(again.already, true);
  const back = await readBack({ kind: 'voting-tree', proofId: null, sha256: sha256Hex(bytes) });
  assert.ok(reassemble(back.index, back.chunks).equals(bytes));
  assert.equal(await processOne(pool, ctx()), null, 'queue empty');
});

test('two layer proofs go up apart, each found by its place', { skip: !ENABLED }, async () => {
  const proofs = { '0-1': randomBytes(110_000), '1-0': randomBytes(3_000) };
  for (const [layer, bytes] of Object.entries(proofs)) {
    await queueItem('layer-proof', bytes, null, ELECTION, layer);
    const r = await processOne(pool, ctx());
    assert.equal(r.ok, true, r.errorKind);
  }
  for (const [layer, bytes] of Object.entries(proofs)) {
    const back = await readBack({ kind: 'layer-proof', layer, sha256: sha256Hex(bytes) });
    assert.equal(back.index.layer, layer);
    assert.ok(reassemble(back.index, back.chunks).equals(bytes));
  }
});

test('an item over the byte limit goes back to the queue unchanged, and goes up once it fits', { skip: !ENABLED }, async () => {
  const item = await queueItem('layer-proof', randomBytes(2_000), null, ELECTION, '0-0');
  const stopped = await processOne(pool, { ...ctx(), byteLimit: new ByteLimit(1_000) });
  assert.deepEqual([stopped.ok, stopped.errorKind, typeof stopped.overLimit], [false, 'byte_limit', 'string']);
  const jobs = await pool.query("SELECT payload->>'item' AS item, attempts, last_error, failed FROM jobs WHERE kind = 'arweave_upload'");
  assert.deepEqual(jobs.rows, [{ item: String(item), attempts: 0, last_error: null, failed: false }], 'no attempt is counted');
  assert.equal((await processOne(pool, { ...ctx(), byteLimit: new ByteLimit(10_000) })).ok, true);
});

test('a flipped bit in the stored payload, another publisher or profile: refused, nothing sent', { skip: !ENABLED }, async () => {
  const bytes = randomBytes(5_000);
  const item = await queueItem('manifest', bytes);
  await pool.query("UPDATE arweave_items SET payload = set_byte(payload, 10, get_byte(payload, 10) # 1) WHERE id = $1", [item]);
  const r = await processOne(pool, ctx());
  assert.deepEqual([r.ok, r.errorKind, r.failed], [false, 'payload_digest', false]);
  const job = await pool.query("SELECT attempts, last_error FROM jobs WHERE kind = 'arweave_upload'");
  assert.deepEqual(job.rows, [{ attempts: 1, last_error: 'payload_digest' }]);
  const signed = await signItem({ kind: 'manifest', electionId: ELECTION, proofId: null, bytes }, publisher);
  assert.equal(await transport.has(signed.index.id), false, 'not on ArLocal');
  await pool.query("DELETE FROM jobs WHERE kind = 'arweave_upload'");

  // Another election whose manifest names another publisher, then another profile.
  const other = randomBytes(28).toString('hex');
  await pool.query(
    `INSERT INTO elections (election_id, manifest, registration_cutoff, preparation_start, preparation_end,
                            voting_start, voting_end, arweave_profile, arweave_publisher)
     VALUES (decode($1, 'hex'), '\\x00', 1, 2, 3, 4, 5, 'arlocal', $2)`,
    [other, bs58.encode(randomBytes(32))],
  );
  await queueItem('manifest', randomBytes(100), null, other);
  assert.equal((await processOne(pool, ctx())).errorKind, 'wrong_publisher');
  await pool.query("UPDATE elections SET arweave_profile = 'turbo-dev', arweave_publisher = $2 WHERE election_id = decode($1, 'hex')", [other, publisher.address]);
  assert.equal((await processOne(pool, ctx())).errorKind, 'wrong_profile');
  // After five attempts the job is failed and no longer taken.
  for (let i = 0; i < 3; i++) await processOne(pool, ctx());
  const failed = await pool.query("SELECT attempts, failed FROM jobs WHERE kind = 'arweave_upload'");
  assert.deepEqual(failed.rows, [{ attempts: 5, failed: true }]);
  assert.equal(await processOne(pool, ctx()), null);
});

test('the panel can see what is uploaded, a silence while it lasts, and a failure; no row names a ballot', { skip: !ENABLED }, async () => {
  const election = randomBytes(28).toString('hex');
  await pool.query(
    `INSERT INTO elections (election_id, manifest, registration_cutoff, preparation_start, preparation_end,
                            voting_start, voting_end, arweave_profile, arweave_publisher)
     VALUES (decode($1, 'hex'), '\\x00', 1, 2, 3, 4, 5, 'arlocal', $2)`,
    [election, publisher.address],
  );
  const notes = new Notes(pool);
  /** The notes written since the last look. */
  let seen = 0;
  const noted = async () => {
    await notes.settled();
    const { rows } = await pool.query(
      "SELECT step, event, item, done, total FROM progress WHERE election_id = decode($1, 'hex') ORDER BY id OFFSET $2",
      [election, seen],
    );
    seen += rows.length;
    return rows.map((r) => [r.step, r.event, r.item, ...(r.total === null ? [] : [r.done, r.total])]);
  };
  const run = async (via = transport) => {
    let r;
    while ((r = await processOne(pool, { ...ctx(), notes, transport: via }))) if (!r.ok) return r.errorKind;
    return null;
  };

  await queueItem('manifest', randomBytes(100), null, election);
  for (let n = 0; n < 11; n++) await queueItem('ballot-proof', randomBytes(100), randomBytes(32).toString('hex'), election);
  assert.equal(await run(), null);
  assert.deepEqual(await noted(), [['arweave', 'uploaded', 'manifest'], ...[2, 4, 6, 8, 10, 11].map((n) => ['arweave', 'uploaded', 'ballot-proof', n, 11])]);

  // An upload that is lost twice: seen by others while the job's transaction is still open.
  await queueItem('voting-tree', randomBytes(100), null, election);
  let during = null;
  const deaf = {
    ...transport,
    async send(item, on) {
      if (during === null) {
        for (let tries = 0; tries < 2; tries++) on.trouble({ kind: 'no_answer', waitMs: 1, again: true });
        during = await noted();
      }
      return transport.send(item, on);
    },
  };
  assert.equal(await run(deaf), null);
  assert.deepEqual(during, [['arweave', 'silent', 'voting-tree']]);
  assert.deepEqual(await noted(), [['arweave', 'uploaded', 'voting-tree']]);

  const bad = await queueItem('ballot-list', randomBytes(100), null, election);
  await pool.query('UPDATE arweave_items SET payload = set_byte(payload, 0, get_byte(payload, 0) # 1) WHERE id = $1', [bad]);
  for (let attempts = 0; attempts < 5; attempts++) assert.equal(await run(), 'payload_digest');
  assert.deepEqual(await noted(), ['retry', 'retry', 'retry', 'retry', 'failed'].map((event) => ['arweave', event, 'ballot-list']));
});
