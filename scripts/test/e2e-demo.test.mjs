// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The real scripts/e2e as the demo's page starts it for the test networks, in a temporary copy of the repository
// where every program is a stand-in that writes down how it was called: nothing is sent and the real .env is never
// opened. What is checked is the order (nothing starts before the person said yes) and what the programs are allowed
// to spend: free uploads until the page allows paid ones, and no second Sepolia step without the panel.

import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { after, test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { originsOf } from '../demo/networks.mjs';
import { Demo, stepsOf } from '../demo/run.mjs';
import { ROOT } from './helpers.mjs';

const PORTS = ['VOTING_SERVER_PORT', 'EDEVLET_MOCK_PORT', 'EDEVLET_ANON_PORT', 'RELAY_PORT', 'OHTTP_GATEWAY_PORT', 'ANVIL_PORT', 'ARLOCAL_PORT', 'VOTER_WEB_PORT', 'VERIFIER_WEB_PORT', 'ADMIN_API_PORT'];
const PERMANENT = { voters: 8, length: 'short', signing: 'automatic', cheating: false, profile: 'babybear4', lang: 'en', ethereum: 'sepolia', arweave: 'arweave-mainnet' };
const ASK = { voters: 8, length: 'short', signing: 'automatic', cheating: false, profile: 'babybear8', lang: 'en', ethereum: 'sepolia', arweave: 'turbo-dev' };

/** Free ports, all held at once so that they differ. */
async function freePorts(count) {
  const held = await Promise.all(Array.from({ length: count }, () => new Promise((done) => {
    const s = createServer().listen(0, '127.0.0.1', () => done(s));
  })));
  const ports = held.map((s) => s.address().port);
  await Promise.all(held.map((s) => new Promise((done) => s.close(done))));
  return ports;
}

/**
 * The stand-in for every program, by the name it is called with. Each call is a line of calls.log. A service listens
 * on its ports until it is stopped.
 */
const STAND_IN = `
import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer as createHttp } from 'node:http';
import { createServer } from 'node:net';
const [name, ...args] = process.argv.slice(2);
appendFileSync('calls.log', [name, ...args].join(' ') + '\\n');
const ports = JSON.parse(process.env.STAND_IN_PORTS);
const value = (flag) => args[args.indexOf(flag) + 1];
const stay = () => setInterval(() => {}, 1000);
const listen = (...keys) => keys.forEach((k) => createServer().listen(ports[k], '127.0.0.1'));
// Like the real ones, which have no job before the election: a stop at a limit comes only while it runs.
const leave = (code) => setInterval(() => readFileSync('calls.log', 'utf8').includes('devtool scenario') && process.exit(code), 50);
const services = {
  'edevlet-mock': ['EDEVLET_MOCK_PORT', 'EDEVLET_ANON_PORT'], 'voting-server': ['VOTING_SERVER_PORT'], 'ohttp-gateway': ['OHTTP_GATEWAY_PORT'],
  'relay-mock': ['RELAY_PORT'], 'admin-api': ['ADMIN_API_PORT'], 'verifier-worker': [], 'admin-cli': [],
};
if (services[name]) { listen(...services[name]); stay(); }
if (name === 'anvil') createHttp((_, answer) => answer.end('{}')).listen(ports.ANVIL_PORT, '127.0.0.1');
if (name === 'serve') { createServer().listen(Number(value('--port')), '127.0.0.1'); }
if (name === 'devtool' && args[0] === 'estimate') writeFileSync(value('--json'), JSON.stringify({ step_wei: '100000000000000000', cases: [{ cost_wei: '70000000000000000' }] }));
if (name === 'devtool' && args[1] === 'full') setInterval(() => {
  if (!existsSync('election-over')) return;
  mkdirSync(value('--out'), { recursive: true });
  writeFileSync(value('--out') + '/summary.json', JSON.stringify({ election_id: '0c'.repeat(28), checks: [] }));
  writeFileSync(value('--out') + '/admin.pub', 'public key');
  process.exit(0);
}, 50);
if (name === 'aggregator' && args[0] === 'run') (args.includes('--allow-sepolia') ? leave(4) : stay());
// Exit code 6: turbo-dev does not work now; the file names the question that finds out.
if (name === 'writer' && existsSync('turbo-down') && readFileSync('turbo-down', 'utf8') === args[0]) process.exit(6);
if (name === 'writer' && args[0] === 'estimate' && process.env.ZKV_CONFIG === 'demo-sepolia-arweave-mainnet') {
  // The writer's own refusal, once the free allowance has no room: at the first or at the second question.
  const asked = readFileSync('calls.log', 'utf8').split('writer estimate').length - 1;
  if (existsSync('no-room') && asked === Number(readFileSync('no-room', 'utf8'))) { console.error('arweave-writer: does not fit'); process.exit(2); }
  console.log(JSON.stringify({ voters: 9, profile: 'babybear4', publisher: 'P', bytes: 2725000, freeBytes: 10485760, maxItemBytes: 107520 }));
  process.exit(0);
}
if (name === 'devtool' && args[0] === 'report') { mkdirSync(value('--out'), { recursive: true }); writeFileSync(value('--out') + '/summary.md', ''); }
if (name === 'writer' && args[0] === 'estimate') console.log(JSON.stringify({ bytes: 7240000, credits: '0.0800', sol: '0.004', limitWinc: '120000000000', limitCredits: '0.1200' }));
if (name === 'writer' && args[0] === 'run') {
  const before = readFileSync('calls.log', 'utf8').split('writer run --allow-paid').length - 1; // this call included
  if (args.includes('--free-only') || existsSync('network-limit')) leave(5);
  else if (args.includes('--owner-confirmed')) stay();
  else if (before === 1) { console.error('arweave-writer: spending limit reached: spent 9 of 8 winc; stopping'); leave(4); } else stay();
}
`;

/** A temporary repository with the real runner and stand-ins for everything it starts. `wait`: PAGE_WAIT. */
async function standInRepo(wait) {
  const dir = mkdtempSync(join(tmpdir(), 'zkv-e2e-demo-'));
  const put = (path, text, mode) => {
    mkdirSync(dirname(join(dir, path)), { recursive: true });
    writeFileSync(join(dir, path), text);
    if (mode) chmodSync(join(dir, path), mode);
  };
  for (const file of ['scripts/e2e', 'scripts/lib/envfile.mjs', 'scripts/config-shell.mjs', 'scripts/tool-versions', '.env.example']) {
    mkdirSync(dirname(join(dir, file)), { recursive: true });
    cpSync(join(ROOT, file), join(dir, file));
  }
  put('scripts/lib/confirm.sh', readFileSync(join(ROOT, 'scripts/lib/confirm.sh'), 'utf8').replace('PAGE_WAIT=600', `PAGE_WAIT=${wait}`));
  const numbers = await freePorts(PORTS.length);
  const ports = Object.fromEntries(PORTS.map((k, i) => [k, numbers[i]]));
  // The networks in the file are main networks: the demo's layer must win.
  put('.env', `ETH_PROFILE=mainnet\nARWEAVE_PROFILE=arweave-mainnet\n${PORTS.map((k) => `${k}=${ports[k]}`).join('\n')}\n`, 0o600);
  put('stand-in.mjs', STAND_IN);
  const shell = (name) => `#!/usr/bin/env bash\nexec "${process.execPath}" "${dir}/stand-in.mjs" ${name} "$@"\n`;
  for (const name of ['devtool', 'zkv-db', 'edevlet-mock', 'voting-server', 'verifier-worker', 'ohttp-gateway', 'relay-mock', 'aggregator', 'admin-api', 'admin-cli']) put(`target/release/${name}`, shell(name), 0o755);
  for (const name of ['cargo', 'forge', 'anvil']) put(`bin/${name}`, shell(name), 0o755);
  put('scripts/dev', shell('dev'), 0o755);
  const script = (name) => `process.argv.splice(2, 0, '${name}'); await import('${join(dir, 'stand-in.mjs')}');\n`;
  put('scripts/keys-dev.mjs', script('keys-dev'));
  put('scripts/deploy-contracts.mjs', script('deploy-contracts'));
  put('services/arweave-writer/src/main.mjs', script('writer'));
  for (const app of ['voter-web', 'verifier-web']) {
    put(`apps/${app}/out/index.html`, '');
    put(`apps/${app}/scripts/build-core.mjs`, script('build-core'));
    put(`apps/${app}/scripts/serve.mjs`, script('serve'));
  }
  put('apps/admin-web/out/headers.json', '{}');
  put('target/wasm-pkg/web/zk_pqc_voting_wasm_bg.wasm', '');
  put('target/wasm-pkg/verify/zk_pqc_voting_verify_wasm_bg.wasm', '');
  for (const d of ['node_modules/pg', 'node_modules/@ardrive/turbo-sdk', 'contracts']) mkdirSync(join(dir, d), { recursive: true });

  const env = { ...process.env, CI: '', GITHUB_ACTIONS: '', E2E_PROFILE: '', PATH: `${join(dir, 'bin')}:${process.env.PATH}`, STAND_IN_PORTS: JSON.stringify(ports) };
  const start = (command, args, options) => spawn(command, args, { ...options, env: { ...env, ZKV_CONFIG: options.env.ZKV_CONFIG } });
  // In CI the demo's layers are refused (the last test); here everything runs against stand-ins, so without CI's marks.
  const demo = new Demo({ root: dir, start, origins: (layer) => originsOf(dir, layer, env) });
  const steps = [];
  const heard = demo.heard.bind(demo);
  demo.heard = (line) => {
    if (line.startsWith('e2e: step ')) steps.push(line.slice('e2e: step '.length));
    heard(line);
  };
  after(async () => {
    await demo.stop();
    rmSync(dir, { recursive: true, force: true });
  });
  const calls = () => (existsSync(join(dir, 'calls.log')) ? readFileSync(join(dir, 'calls.log'), 'utf8').trim().split('\n') : []);
  const until = async (what, check) => {
    for (let i = 0; i < 600; i++) {
      if (check()) return;
      assert.notEqual(demo.state, 'failed', `${what}: ${demo.lines.join('\n')}`);
      await sleep(50);
    }
    assert.fail(`${what}: ${demo.lines.join('\n')}`);
  };
  return { dir, demo, calls, until, steps };
}
const started = (calls) => calls.filter((c) => /^(zkv-db|voting-server|aggregator run|writer run|devtool scenario)/.test(c));

test('both test networks: nothing starts before two yes, paid uploads wait for a third, the Sepolia limit for the panel', { timeout: 60_000 }, async () => {
  const { dir, demo, calls, until, steps } = await standInRepo(30);
  demo.begin(ASK);
  await until('the Sepolia question', () => demo.question?.kind === 'sepolia');
  assert.deepEqual(demo.question.shown, { costWei: '70000000000000000', stepWei: '100000000000000000' });
  assert.ok(calls().some((c) => c.startsWith('devtool estimate --voters 8 --profile babybear8 ')), 'the estimate is of the chosen profile');
  assert.ok(calls().includes('aggregator preflight 70000000000000000'));
  assert.deepEqual(started(calls()), []);
  demo.answer({ id: demo.question.id, word: 'sepolia' });

  await until('the turbo-dev question', () => demo.question?.kind === 'turbo-dev');
  assert.equal(demo.question.shown.bytes, 7240000);
  assert.ok(calls().includes('writer estimate --voters 8 --profile babybear8'));
  assert.deepEqual(started(calls()), []);
  demo.answer({ id: demo.question.id, word: 'turbo-dev' });

  await until('the paid question', () => demo.question?.kind === 'paid');
  const runs = (name) => calls().filter((c) => c.startsWith(`${name} run`));
  assert.deepEqual(runs('writer'), ['writer run --free-only'], 'nothing paid without a question');
  assert.ok(calls().some((c) => /^devtool scenario full .*--profile babybear8 .*--eth sepolia$/.test(c)));
  demo.answer({ id: demo.question.id, word: 'turbo-dev' });
  await until('the question at the limit', () => demo.question?.kind === 'limit');
  assert.equal(runs('writer').length, 2);
  demo.answer({ id: demo.question.id, word: 'turbo-dev' });
  await until('the third writer', () => runs('writer').length === 3);
  assert.deepEqual(runs('writer').slice(1), Array(2).fill('writer run --allow-paid --max-winc 120000000000'));

  await until('the Sepolia limit', () => demo.atLimit);
  await until('the second aggregator', () => runs('aggregator').length === 2);
  assert.deepEqual(runs('aggregator'), ['aggregator run --allow-sepolia --nullifiers batch', 'aggregator run --nullifiers batch']);

  writeFileSync(join(dir, 'election-over'), '');
  await until('the end', () => demo.state === 'finished');
  // The page's list of steps is the script's own order.
  assert.deepEqual(steps, stepsOf(ASK));
  await demo.stop();
  assert.equal(demo.state, 'idle');
  // Anvil and ArLocal have no part in this election.
  assert.ok(!calls().some((c) => /^(anvil|deploy-contracts)/.test(c)));
});

test('a no and no answer start nothing', { timeout: 60_000 }, async () => {
  const no = await standInRepo(30);
  no.demo.begin(ASK);
  await no.until('the question', () => no.demo.question);
  no.demo.answer({ id: no.demo.question.id, word: 'no' });
  await no.demo.ended;
  assert.deepEqual([no.demo.state, no.demo.declined, started(no.calls())], ['failed', 'no', []]);

  const silent = await standInRepo(1);
  silent.demo.begin({ ...ASK, ethereum: 'local' });
  await silent.demo.ended;
  assert.deepEqual([silent.demo.state, silent.demo.declined, started(silent.calls())], ['failed', 'timeout', []]);
});

test('when turbo-dev is out of order the run ends before the build and says so', { timeout: 60_000 }, async () => {
  const down = await standInRepo(30);
  writeFileSync(join(down.dir, 'turbo-down'), 'reachable');
  down.demo.begin(ASK);
  await down.demo.ended;
  assert.deepEqual([down.demo.state, (await down.demo.view()).outage, down.steps], ['failed', true, ['network']]);
  assert.deepEqual(down.calls(), ['writer reachable'], 'nothing built, nothing asked, nothing sent');

  // It may also stop answering later, at the price.
  const later = await standInRepo(30);
  writeFileSync(join(later.dir, 'turbo-down'), 'estimate');
  later.demo.begin({ ...ASK, ethereum: 'local' });
  await later.demo.ended;
  assert.deepEqual([later.demo.state, (await later.demo.view()).outage, started(later.calls())], ['failed', true, []]);
});

test('Arweave\'s main network: the size first, then two yes, never a paid upload, and the report is kept', { timeout: 60_000 }, async () => {
  const { dir, demo, calls, until, steps } = await standInRepo(30);
  demo.begin(PERMANENT);
  await until('the Sepolia question', () => demo.question?.kind === 'sepolia');
  // The person is the ninth voter, and the size is looked at before the build.
  assert.equal(calls()[0], 'writer estimate --voters 9 --profile babybear4');
  demo.answer({ id: demo.question.id, word: 'sepolia' });
  await until('the question about the main network', () => demo.question?.kind === 'arweave-mainnet');
  assert.deepEqual([demo.question.shown.bytes, demo.question.shown.freeBytes], [2725000, 10485760]);
  assert.equal(calls().filter((c) => c.startsWith('writer estimate')).length, 2, 'looked at again before the question');
  assert.deepEqual(started(calls()), []);
  demo.answer({ id: demo.question.id, word: 'arweave-mainnet' });
  await until('the election', () => demo.state === 'running' && calls().some((c) => c.startsWith('devtool scenario')) && calls().some((c) => c.startsWith('writer run')));
  const runs = calls().filter((c) => c.startsWith('writer run'));
  assert.deepEqual(runs, ['writer run --owner-confirmed --max-bytes 10485760']);
  const scenario = calls().find((c) => c.startsWith('devtool scenario'));
  assert.match(scenario, /--guest .*--eth sepolia --arweave arweave-mainnet$/);
  assert.ok(!scenario.includes('--group-size'));
  assert.ok(!calls().some((c) => /^(anvil|deploy-contracts)/.test(c)));
  writeFileSync(join(dir, 'election-over'), '');
  await until('the end', () => demo.state === 'finished');
  assert.deepEqual(steps, stepsOf(PERMANENT));
  const { kept } = await demo.view();
  assert.equal(kept.id, '0c'.repeat(28));
  assert.match(kept.folder, /^reports\/\d{4}-\d\d-\d\d-arweave-mainnet-0c0c0c0c$/);
  assert.equal(readFileSync(join(dir, kept.folder, 'admin.pub'), 'utf8'), 'public key');
});

test('Arweave\'s main network: no room and a no send nothing; a full network limit ends the run without a question about money', { timeout: 90_000 }, async () => {
  for (const [at, steps] of [[1, ['room']], [2, ['room', 'build', 'estimate', 'uploads']]]) {
    const full = await standInRepo(30);
    writeFileSync(join(full.dir, 'no-room'), String(at));
    full.demo.begin(PERMANENT);
    if (at === 2) {
      await full.until('the Sepolia question', () => full.demo.question);
      full.demo.answer({ id: full.demo.question.id, word: 'sepolia' });
    }
    await full.demo.ended;
    assert.deepEqual([full.demo.state, (await full.demo.view()).partial, full.steps, started(full.calls())], ['failed', false, steps, []]);
  }

  const no = await standInRepo(30);
  no.demo.begin(PERMANENT);
  await no.until('the Sepolia question', () => no.demo.question?.kind === 'sepolia');
  no.demo.answer({ id: no.demo.question.id, word: 'sepolia' });
  await no.until('the question about the main network', () => no.demo.question?.kind === 'arweave-mainnet');
  no.demo.answer({ id: no.demo.question.id, word: 'no' });
  await no.demo.ended;
  assert.deepEqual([no.demo.declined, (await no.demo.view()).partial, started(no.calls())], ['no', false, []]);

  // The free limit of the network (IP) cannot be looked up: the writer finds it, and nothing is paid instead.
  const limit = await standInRepo(30);
  writeFileSync(join(limit.dir, 'network-limit'), '');
  limit.demo.begin(PERMANENT);
  for (const kind of ['sepolia', 'arweave-mainnet']) {
    await limit.until(kind, () => limit.demo.question?.kind === kind);
    limit.demo.answer({ id: limit.demo.question.id, word: kind });
  }
  await limit.demo.ended;
  const view = await limit.demo.view();
  assert.deepEqual([view.state, view.partial, limit.demo.question], ['failed', true, null]);
  assert.equal(limit.calls().filter((c) => c.startsWith('writer run')).length, 1);
});

test('no answer to the paid question ends the running election', { timeout: 60_000 }, async () => {
  const { demo, calls, until, steps } = await standInRepo(2);
  demo.begin({ ...ASK, ethereum: 'local' });
  await until('the turbo-dev question', () => demo.question?.kind === 'turbo-dev');
  demo.answer({ id: demo.question.id, word: 'turbo-dev' });
  await until('the paid question', () => demo.question?.kind === 'paid');
  await demo.ended;
  assert.deepEqual([demo.state, demo.declined], ['failed', 'timeout']);
  assert.deepEqual(steps, stepsOf({ ethereum: 'local', arweave: 'turbo-dev' }));
  assert.deepEqual(calls().filter((c) => c.startsWith('writer run')), ['writer run --free-only']);
});

test('the runner takes a live network only from the demo\'s own layer, and never in CI', () => {
  // Refused before any setting is read: the e2e layer and CI have no test network even if this check were gone.
  const run = (args, env) => spawnSync('scripts/e2e', [...args, '--voters', '2'], { cwd: ROOT, encoding: 'utf8', env: { ...process.env, CI: '', GITHUB_ACTIONS: '', ...env } });
  for (const [args, env, why] of [
    [['--demo', '--sepolia'], { ZKV_CONFIG: 'e2e' }, /the demo's page starts this run/],
    [['--demo', '--turbo-dev'], { ZKV_CONFIG: 'e2e' }, /the demo's page starts this run/],
    [['--demo', '--sepolia'], { ZKV_CONFIG: 'demo-sepolia', CI: 'true' }, /never used in CI/],
    [['--demo', '--sepolia', '--arweave-mainnet'], { ZKV_CONFIG: 'demo-sepolia' }, /the demo's page starts this run/],
    [['--demo', '--sepolia', '--arweave-mainnet'], { ZKV_CONFIG: 'demo-sepolia-arweave-mainnet', CI: 'true' }, /never used in CI/],
    [['--demo', '--arweave-mainnet'], { ZKV_CONFIG: 'demo-sepolia-arweave-mainnet' }, /goes with --sepolia/],
  ]) {
    const r = run(args, env);
    assert.equal(r.status, 1);
    assert.match(r.stderr, why);
  }
});
