// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Stands in for `admin-cli panel` in the browser tests: serves the built panel under its real headers and
// answers the local interface from plain data that a test changes. It signs nothing and checks no content;
// the real local server has its own tests (apps/admin-cli/tests/panel.rs).

import { once } from 'node:events';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join, sep } from 'node:path';
import { OUT } from '../scripts/headers.mjs';

/** The login link's token that works (once per `world()`). */
export const TOKEN = 'ab'.repeat(32);
const COOKIE = 'zkv_panel=test';
const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8', '.svg': 'image/svg+xml' };
const hex = (byte) => byte.toString(16).padStart(2, '0').repeat(32);

/** Ids of the test elections, by what they show. */
export const IDS = { draft: hex(1), preparation: hex(2), voting: hex(3), counting: hex(4), soon: hex(5), created: hex(9) };

/** A manifest as the admin API shows it, only as far as the panel reads it. */
function manifest(id, name, schedule) {
  return {
    format_version: 3,
    election_id: id,
    name,
    candidates: [
      { number: 1, name: 'Ayşe <b>Deneme</b>', description: 'İlk satır\nİkinci satır', image: null },
      { number: 2, name: 'Can Örnek', description: '', image: null },
    ],
    blank_vote: true,
    voter_criteria: { min_age: 18, max_age: null, provinces: [6, 34] },
    schedule,
    tree_depth: 4,
    proof_profile: { babybear4: { group_size: 2 } },
    ethereum: { profile: 'anvil', chain_id: 31_337, contracts: [], institution_address: `0x${'04'.repeat(20)}` },
  };
}

/** Everything the fake answers with, at `now` (Unix seconds). Tests change it in place. */
export function world(now) {
  const at = (...minutes) => {
    const [registration_cutoff, preparation_start, preparation_end, voting_start, voting_end] = minutes.map((m) => now + m * 60);
    return { registration_cutoff, preparation_start, preparation_end, voting_start, voting_end };
  };
  const counts = (accepted, pending = 0, rejected = {}) => ({ accepted, pending, rejected });
  const election = (id, name, phase, schedule, gates, rest) => ({
    manifest: manifest(id, name, schedule),
    phase,
    preparation_end: null,
    gates: { voting_root: 'not_ready', result: 'not_ready', ...gates },
    eligible: 8,
    commitments: counts(0),
    ballots: counts(0),
    spending: null,
    publication: { v: 1, on_ethereum: false, items: [{ kind: 'manifest', sha256: hex(7), arweave_id: 'arweave-id-1' }], ballot_proofs: { total: 0, uploaded: 0 }, layer_proofs: { total: 0, uploaded: 0 } },
    ...rest,
  });
  return {
    now,
    /** Answer `unauthorized` to everything, as after a logout or a time limit. */
    over: false,
    linkUsed: false,
    keyUntil: now + 900,
    /** The panel signs with the development key. */
    trial: false,
    /** Published elections whose draft, with its pictures, is still there: what a copy is made from. */
    published: [],
    /** The audit log, newest first. */
    audit: Array.from({ length: 130 }, (_, i) => 130 - i).map((n) => ({
      id: n, at: now - (130 - n) * 60, detail: {}, election_id: null, actor: hex(3), action: n % 2 ? 'login_link' : 'login',
      ...{
        130: { action: 'sign_voting_root', election_id: IDS.voting },
        129: { action: 'voting_tree_frozen', election_id: IDS.voting, actor: null },
        128: { action: 'end_preparation', election_id: IDS.voting, detail: { ends_at: String(now - 3_600) } },
        127: { action: 'phase_change', election_id: IDS.voting, actor: null, detail: { phase: 'preparation' } },
        126: { action: 'requeue_job', election_id: IDS.counting, detail: { kind: 'chain_write', last_error: 'rpc_timeout' } },
        3: { action: 'create_draft', election_id: IDS.voting },
        1: { action: 'discard_draft', election_id: hex(8), actor: hex(6) },
      }[n],
    })),
    /** The wallets' answer: an error, or no low balance. */
    walletsFail: false,
    noLow: false,
    drafts: [{ manifest: manifest(IDS.draft, 'Taslak oylama', at(60, 60, 120, 120, 180)), images: [], created_at: now - 60 }],
    elections: [
      election(IDS.preparation, 'Hazırlanan oylama', 'preparation', at(-10, -10, 60, 60, 120), {}, { commitments: counts(5, 1, { duplicate: 2 }) }),
      election(IDS.voting, 'Süren oylama', 'voting', at(-90, -90, -60, -60, 60), { voting_root: 'signed' }, { commitments: counts(8), ballots: counts(6) }),
      election(IDS.counting, 'Sayılan oylama', 'counting', at(-200, -200, -150, -150, -60), { voting_root: 'signed', result: 'waiting' }, { commitments: counts(8), ballots: counts(7) }),
      election(IDS.soon, 'Hazırlığı bekleyen oylama', 'preparation', at(-10, 60, 120, 120, 180), {}, { eligible: null }),
    ],
    /** What the services noted about an election, by its id: `[seconds ago, step, event, done, total, item]`, the oldest first. */
    progress: { [IDS.counting]: [[3_500, 'arweave', 'uploaded', null, null, 'manifest']] },
    tally: { unofficial: [4, 2, 1], signed: null, survey: null },
    jobs: [{ id: 42, kind: 'arweave_upload', election_id: IDS.counting, attempts: 8, last_error: 'timeout' }],
    /** What the next preparations lead to: `ready`, `refused`, or a list of `working` steps first. */
    prepare: { steps: [{ step: 'checking' }], refused: null, images: [] },
    /** The answers to the next confirmations; without one, `signed`. */
    outcomes: [],
    prepared: null,
  };
}

/** A refused request as the services answer it. */
const refusal = (status, code, message = code) => [status, { v: 1, code, message }];

/** Every path of the local interface that the panel may use. Returns `[status, body]`. */
function answer(w, method, path, body, query) {
  const elections = w.elections.map((e) => ({
    election_id: e.manifest.election_id, name: e.manifest.name, phase: e.phase, schedule: e.manifest.schedule, preparation_end: e.preparation_end, gates: e.gates,
  }));
  const election = (id) => w.elections.find((e) => e.manifest.election_id === id);
  const draft = (id) => [...w.drafts, ...w.published].find((d) => d.manifest.election_id === id);
  const ok = (value = {}) => [200, { v: 1, ...value }];
  const missing = refusal(404, 'not_found');
  const [, , , area, , ...rest] = path.split('/');
  if (path === '/v1/local/session') return ok({ admin_key: hex(3), expires_at: w.now + 43_200, idle_seconds: 1_800, key_until: w.keyUntil, trial: w.trial });
  if (path === '/v1/local/logout') {
    w.over = true;
    return ok();
  }
  if (path === '/v1/local/sign/confirm') {
    const expected = w.prepared?.confirmation;
    if (!expected || body.confirmation !== expected) return ok({ state: 'gone' });
    const outcome = w.outcomes.shift() ?? { state: 'signed' };
    if (outcome.state !== 'locked') w.prepared = null;
    if (outcome.state === 'signed') w.onSigned?.();
    return ok(outcome);
  }
  const started = /^\/v1\/local\/sign\/([a-z-]+)\/([0-9a-f]{64})\/prepare$/.exec(path);
  if (started && method === 'POST') {
    const [, kind, id] = started;
    const number = `${w.requests.length}`;
    const title = election(id)?.manifest.name ?? draft(id)?.manifest.name;
    w.prepared = { number, steps: [...w.prepare.steps], confirmation: hex(w.requests.length % 256), kind, id, title, body };
    return ok({ number });
  }
  if (area === 'sign') {
    const p = w.prepared;
    if (!p || !path.endsWith(`/${p.number}`)) return missing;
    if (p.steps.length > 0) return ok({ state: 'working', progress: p.steps.shift() });
    if (w.prepare.refused) return ok({ state: 'refused', message: w.prepare.refused });
    const line = (kind, level, label, text) => ({ kind, level, label, text });
    return ok({
      state: 'ready', kind: p.kind, election_id: p.id, name: p.title, images: w.prepare.images, confirmation: p.confirmation, until: w.now + 300,
      lines: [line('text', 0, 'Oylama', p.title), line('heading', 0, null, 'Adaylar'), line('text', 1, null, '1. <img src=x onerror=alert(1)>'), line('check', 0, null, 'İmzalar geçerli'), line('warning', 0, null, 'Bu karar geri alınamaz')],
      command: `admin-cli sign ${p.kind} ${p.id}`,
    });
  }
  if (path === '/v1/admin/elections') return ok({ elections });
  if (path === '/v1/admin/drafts' && method === 'GET') {
    return ok({ drafts: w.drafts.map((d) => ({ election_id: d.manifest.election_id, name: d.manifest.name, schedule: d.manifest.schedule, created_at: d.created_at })) });
  }
  if (path === '/v1/admin/drafts') {
    // As the server: the profile's name becomes the manifest's profile, BabyBear⁴ with the server's group size.
    const proof_profile = body.proof_profile === 'babybear8' ? 'babybear8' : { babybear4: { group_size: 2 } };
    const made = { ...manifest(IDS.created, body.name, body.schedule), ...body, proof_profile, candidates: body.candidates.map((c, i) => ({ ...c, number: i + 1, image: null })) };
    w.drafts.push({ manifest: made, images: body.candidates.flatMap((c, i) => (c.image ? [{ number: i + 1, data: c.image }] : [])), created_at: w.now });
    return ok({ election_id: IDS.created });
  }
  const id = path.split('/')[4];
  if (area === 'drafts' && rest[0] === 'discard') {
    w.drafts = w.drafts.filter((d) => d.manifest.election_id !== id);
    return ok();
  }
  if (area === 'drafts') return draft(id) ? ok({ manifest: draft(id).manifest, images: draft(id).images }) : missing;
  if (area === 'elections' && rest[0] === 'tally') {
    return ['counting', 'final'].includes(election(id)?.phase) ? ok(w.tally) : refusal(403, 'forbidden');
  }
  if (area === 'elections' && rest[0] === 'report') {
    const e = election(id);
    if (!e) return missing;
    return ok({
      election_id: id, phase: e.phase, eligible: e.eligible, commitments: e.commitments, ballots: e.ballots,
      transactions: [{ profile: 'anvil', kind: 'register', hash: `0x${'0b'.repeat(32)}`, gas_used: 21_000, gas_price_wei: '1000000000', fee_wei: '21000000000000' }],
      uploads: [{ kind: 'manifest', items: 1, uploaded: 1, unrecorded: 0, bytes: '4096', winc: '0' }],
      totals: { transactions: 1, gas: '21000', fee_wei: '21000000000000', upload_bytes: '4096', winc: '0' },
      rates: { eth_usd: 2_000, eth_source: 'local', credit_usd: 5, credit_source: 'local', read_at: null, local_date: '2026-12-20' },
    });
  }
  if (area === 'elections' && rest[0] === 'progress') {
    if (!election(id)) return missing;
    const entries = (w.progress[id] ?? []).map(([ago, step, event, done = null, total = null, item = null], n) => ({ id: n + 1, at: w.now - ago, step, event, item, done, total }));
    return ok({ now: w.now, entries: entries.reverse() });
  }
  if (area === 'elections' && rest[0] === 'allow-spending') {
    // As the server: one step more for exactly the limit that was shown, and only while a write waits.
    const s = election(id)?.spending;
    if (!s || s.needed_wei === null || body.limit_wei !== s.limit_wei) return refusal(409, 'conflict');
    Object.assign(s, { limit_wei: String(BigInt(s.limit_wei) + BigInt(s.step_wei)), needed_wei: null });
    w.jobs = w.jobs.filter((j) => j.last_error !== 'spending_limit');
    return ok();
  }
  if (area === 'elections') return election(id) ? ok(election(id)) : missing;
  if (path === '/v1/admin/jobs/failed') return ok({ jobs: w.jobs });
  if (area === 'jobs' && rest[0] === 'requeue') {
    w.jobs = w.jobs.filter((j) => String(j.id) !== id);
    return ok();
  }
  if (path === '/v1/admin/audit') {
    const [before, about, action] = ['before', 'election_id', 'action'].map((key) => query.get(key));
    const found = w.audit.filter((e) => (!before || e.id < Number(before)) && (!about || e.election_id === about) && (!action || e.action === action));
    return ok({ entries: found.slice(0, 100), more: found.length > 100 });
  }
  if (path === '/v1/admin/keys') return ok({ admin: hex(3), e_devlet: hex(4), server: hex(5), ohttp: null });
  if (path === '/v1/admin/wallets') {
    if (w.walletsFail) return refusal(503, 'unavailable');
    return ok({
      eth_profile: 'anvil', arweave_profile: 'arlocal', contracts: [{ name: 'proof-registry', address: `0x${'02'.repeat(20)}` }], gas_price: '1000000007', read_at: w.now,
      wallets: [
        { role: 'chain_writer', chain: 'ethereum', profile: 'anvil', address: `0x${'04'.repeat(20)}`, balance: '9999900000000000000000', credit: null, nonce: 12, low: false, reported_at: w.now - 60 },
        { role: 'arweave_writer', chain: 'solana', profile: 'arlocal', address: 'SoLaNaAddress', balance: null, credit: '2500000000000', nonce: null, low: !w.noLow, reported_at: w.now - 60 },
      ],
      transactions: [{ hash: `0x${'0a'.repeat(32)}`, block: 1_234, election_id: IDS.counting, fee: '21000000000000' }],
    });
  }
  return missing;
}

/** Starts the fake on a free loopback port: `{ origin, reset(now), world, close }`. */
export async function serveFake(out = OUT) {
  if (!existsSync(join(out, 'headers.json'))) throw new Error(`${out} is missing: make admin-web`);
  const headers = JSON.parse(readFileSync(join(out, 'headers.json'), 'utf8'));
  const files = new Map(
    readdirSync(out, { recursive: true, withFileTypes: true })
      .filter((f) => f.isFile())
      .map((f) => join(f.parentPath, f.name))
      .map((f) => [f.slice(out.length).split(sep).join('/'), readFileSync(f)]),
  );
  const fake = { world: null, reset: (now) => Object.assign((fake.world = world(now)), { requests: [] }) };
  const server = createServer(async (request, response) => {
    const { pathname: path, searchParams: query } = new URL(request.url, 'http://localhost');
    if (!path.startsWith('/v1/')) {
      const name = path === '/' ? '/index.html' : path;
      const body = files.get(name);
      response.writeHead(body ? 200 : 404, { ...headers, 'Content-Type': TYPES[extname(name)] ?? 'application/octet-stream' }).end(body);
      return;
    }
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const w = fake.world;
    const text = Buffer.concat(chunks).toString();
    const body = text ? JSON.parse(text) : null;
    w.requests.push({ method: request.method, path, query: String(query), body, background: 'x-zkv-background' in request.headers });
    const extra = {};
    let reply;
    if (request.method === 'POST' && (request.headers['content-type'] !== 'application/json' || body?.v !== 1)) reply = refusal(400, 'bad_request');
    else if (path === '/v1/local/session' && request.method === 'POST') {
      const good = body.token === TOKEN && !w.linkUsed;
      w.linkUsed = true;
      w.over = !good;
      if (good) extra['Set-Cookie'] = `${COOKIE}; HttpOnly; SameSite=Strict; Path=/v1`;
      reply = good ? answer(w, 'GET', path, null) : refusal(401, 'unauthorized');
    } else if (w.over || request.headers.cookie !== COOKIE) reply = refusal(401, 'unauthorized');
    else reply = answer(w, request.method, path, body, query);
    const [status, json] = reply;
    response.writeHead(status, { ...headers, ...extra, 'Content-Type': 'application/json', 'Cache-Control': 'no-store' }).end(JSON.stringify(json));
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  return Object.assign(fake, {
    origin: `http://127.0.0.1:${server.address().port}`,
    close() {
      server.closeAllConnections();
      server.close();
    },
  });
}
