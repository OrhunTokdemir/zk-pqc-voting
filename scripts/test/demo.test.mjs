// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The page of `make demo` (scripts/demo): which programs it starts and stops, with what, and who may ask.

import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { request as httpRequest } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { PassThrough } from 'node:stream';
import { after, test } from 'node:test';
import { setImmediate as turn } from 'node:timers/promises';
import { TEXTS } from '../demo/page/texts.mjs';
import { Demo, LENGTHS, options } from '../demo/run.mjs';
import { serve } from '../demo/server.mjs';

const ASK = { voters: 8, length: 'short', signing: 'automatic', cheating: false, profile: 'babybear4', lang: 'en' };
const TOKEN = 'ab'.repeat(32);
const root = mkdtempSync(join(tmpdir(), 'zkv-demo-'));
after(() => rmSync(root, { recursive: true, force: true }));

/** A demo whose programs are stand-ins; `programs` lists them in the order they were started. */
function standIn() {
  const programs = [];
  const start = (command, args, opts) => {
    const child = Object.assign(new EventEmitter(), { command, args, opts, stdin: new PassThrough(), stdout: new PassThrough(), stderr: new PassThrough(), killed: [] });
    child.kill = (signal) => {
      child.killed.push(signal);
      child.emit('close', 0);
    };
    programs.push(child);
    return child;
  };
  // Nobody listens on port 9, so there is no election to show.
  return { demo: new Demo({ root, votingServer: 'http://127.0.0.1:9', start }), programs };
}
const until = async (check) => {
  for (let i = 0; i < 1_000 && !check(); i++) await turn();
  assert.ok(check());
};

test('only known choices become options, and never another network', () => {
  const args = options(ASK);
  assert.deepEqual(args.slice(0, 3), ['--demo', '--voters', '8']);
  assert.equal(args[args.indexOf('--register') + 1], String(LENGTHS.short.register));
  assert.ok(!args.includes('--panel') && !args.includes('--invalid'));
  const byHand = options({ ...ASK, signing: 'panel', length: undefined, cheating: true });
  assert.ok(byHand.includes('--panel') && byHand.includes('--invalid') && !byHand.includes('--register'));
  // The fake voters prove in the profile asked for; a BabyBear⁸ election has no group size.
  const profileOf = (a) => a[a.indexOf('--profile') + 1];
  assert.equal(profileOf(args), 'babybear4');
  assert.ok(args.includes('--group-size'));
  const wide = options({ ...ASK, profile: 'babybear8' });
  assert.equal(profileOf(wide), 'babybear8');
  assert.ok(!wide.includes('--group-size'));
  assert.equal(profileOf(options({ ...ASK, signing: 'panel', profile: 'babybear8' })), 'babybear8');
  for (const bad of [{ voters: 1 }, { voters: 65 }, { voters: '8' }, { voters: 8.5 }, { signing: '--eth' }, { length: 'toString' }, { length: '' }, { cheating: 'x' }, { voters: 7, cheating: true }, { profile: undefined }, { profile: '--eth' }, { profile: 'toString' }]) {
    assert.throws(() => options({ ...ASK, ...bad }), Error, JSON.stringify(bad));
  }
  assert.throws(() => options(), Error);
});

test('a run starts the services, then the panel, and gives a new login link each time', async () => {
  const { demo, programs } = standIn();
  demo.begin(ASK);
  assert.equal(demo.state, 'starting');
  assert.throws(() => demo.begin(ASK), /busy/);
  assert.equal(await demo.link(), null);
  assert.ok(programs[0].command.endsWith('scripts/e2e'));
  assert.equal(programs[0].opts.env.ZKV_CONFIG, 'e2e');

  programs[0].stdout.write('e2e: the mock election runs\n');
  await until(() => programs.length === 2);
  assert.deepEqual(programs[1].args, ['--dev-seed', '--yes', '--lang', 'en', 'panel']);
  const asked = demo.link();
  assert.equal(String(programs[1].stdin.read()), '\n');
  programs[1].stdout.write(`  http://127.0.0.1:3001/#login=${TOKEN}\n`);
  assert.equal(await asked, `http://127.0.0.1:3001/#login=${TOKEN}`);

  // The account and the checks of an earlier run in the same folder are not shown.
  const run = join(root, 'data/e2e/run');
  mkdirSync(run, { recursive: true });
  writeFileSync(join(run, 'guest.json'), JSON.stringify({ election: '00', identity: 'TEST-x-guest', password: 'pw' }));
  demo.startedAt = Date.now() + 60_000;
  assert.equal((await demo.view()).voter, null);
  demo.startedAt = 0;
  assert.deepEqual((await demo.view()).voter, { identity: 'TEST-x-guest', password: 'pw' });

  // devtool refuses an election from the panel, then takes the next one: the page shows the reason only meanwhile.
  programs[0].stderr.write('devtool: sahte seçmenler bu oylamaya katılamaz: ispat profili BabyBear⁸ (bu koşu --profile babybear4 ile başladı). Yeni bir oylama hazırlayın.\n');
  await until(() => demo.refused !== null);
  assert.match((await demo.view()).refused, /^ispat profili BabyBear⁸/);
  programs[0].stderr.write('devtool: sahte seçmenler bu oylamaya katılıyor: Deneme\n');
  await until(() => demo.refused === null);
  assert.equal((await demo.view()).refused, null);

  programs[0].stdout.write('e2e: the mock election is finished\n');
  await until(() => demo.state === 'finished');
  writeFileSync(join(run, 'summary.json'), JSON.stringify({ checks: [{ name: 'a', ok: true, detail: 'b' }] }));
  assert.deepEqual((await demo.view()).checks, [{ name: 'a', ok: true, detail: 'b' }]);
});

test('a run that ends by itself before the election does has failed, and says why', async () => {
  const { demo, programs } = standIn();
  demo.begin(ASK);
  programs[0].stderr.write('e2e: port 18080 (VOTING_SERVER_PORT) is already in use\n');
  await until(() => demo.lines.length === 1);
  programs[0].emit('close', 1);
  await demo.ended;
  const { state, lines } = await demo.view();
  assert.deepEqual([state, demo.busy], ['failed', false]);
  assert.match(lines[0], /already in use/);
  await demo.stop();
  assert.equal(demo.state, 'idle');
});

test('stopping ends the panel and the services', async () => {
  const { demo, programs } = standIn();
  demo.begin(ASK);
  programs[0].stdout.write('e2e: the mock election runs\n');
  await until(() => programs.length === 2);
  programs[0].stdin.resume();
  programs[0].stdin.once('end', () => programs[0].emit('close', 143));
  // No such process group: the signal goes nowhere, the closed input ends the stand-in.
  programs[0].pid = 2 ** 30;
  await demo.stop();
  assert.deepEqual([programs[1].killed, demo.state, demo.busy], [['SIGINT'], 'idle', false]);
});

test('only the page itself can start, stop and open something', async () => {
  const calls = [];
  const demo = {
    busy: true,
    begin: (asked) => calls.push(asked),
    stop: async () => calls.push('stop'),
    link: async () => `http://127.0.0.1:3001/#login=${TOKEN}`,
    finished: async () => null,
    view: async () => ({ state: 'idle' }),
  };
  const { origin, close } = await serve({ demo, voterApp: 'http://127.0.0.1:3000', verifierApp: 'http://127.0.0.1:3002' });
  const ask = (path, { method = 'GET', headers = {}, body } = {}) =>
    new Promise((done, failed) => {
      const r = httpRequest(`${origin}${path}`, { method, headers }, (answer) => {
        let text = '';
        answer.on('data', (part) => (text += part)).on('end', () => done({ status: answer.statusCode, headers: answer.headers, text }));
      });
      r.on('error', failed);
      r.end(body);
    });
  const json = { 'Content-Type': 'application/json' };
  const post = (path, headers, body = '{"voters":8}') => ask(path, { method: 'POST', headers, body });

  assert.equal((await post('/start', { ...json, Origin: origin })).status, 200);
  assert.deepEqual(calls.splice(0), [{ voters: 8 }]);
  for (const headers of [json, { ...json, Origin: 'http://127.0.0.1:3000' }, { ...json, Origin: 'null' }, { Origin: origin, 'Content-Type': 'text/plain' }]) {
    for (const path of ['/start', '/stop']) assert.equal((await post(path, headers)).status, 403);
  }
  assert.equal((await post('/start', { ...json, Origin: origin }, 'x'.repeat(2_000))).status, 400);
  assert.equal((await post('/start', { ...json, Origin: origin }, '{')).status, 400);
  // A name that was pointed at this computer.
  for (const path of ['/', '/state', '/open/admin']) assert.equal((await ask(path, { headers: { Host: 'evil.example', 'Sec-Fetch-Site': 'same-origin' } })).status, 403);

  const click = { headers: { 'Sec-Fetch-Site': 'same-origin' } };
  assert.equal((await ask('/open/admin', click)).headers.location, `http://127.0.0.1:3001/#login=${TOKEN}`);
  assert.equal((await ask('/open/voter', click)).headers.location, 'http://127.0.0.1:3000/new');
  // The verifier: its first page until a result is announced, then that election.
  assert.equal((await ask('/open/verifier', click)).headers.location, 'http://127.0.0.1:3002/');
  demo.finished = async () => 'ab'.repeat(28);
  assert.equal((await ask('/open/verifier', click)).headers.location, `http://127.0.0.1:3002/verify#e=${'ab'.repeat(28)}`);
  assert.equal((await ask('/open/verifier', { headers: { 'Sec-Fetch-Site': 'cross-site' } })).status, 403);
  for (const site of ['cross-site', 'same-site', 'none']) assert.equal((await ask('/open/admin', { headers: { 'Sec-Fetch-Site': site } })).status, 403);
  assert.equal((await ask('/open/admin')).status, 403);
  demo.busy = false;
  demo.link = async () => null;
  for (const door of ['admin', 'voter', 'verifier']) assert.equal((await ask(`/open/${door}`, click)).status, 404);

  assert.match((await ask('/')).headers['content-security-policy'], /default-src 'none'/);
  for (const path of ['/server.mjs', '/../server.mjs', '/page/page.mjs']) assert.equal((await ask(path)).status, 404);
  assert.deepEqual(calls, []);
  close();
});

test('both languages have every text of the page', () => {
  assert.deepEqual(Object.keys(TEXTS.tr), Object.keys(TEXTS.en));
  const page = readFileSync(new URL('../demo/page/index.html', import.meta.url), 'utf8');
  const used = [...page.matchAll(/data-text="(\w+)"/g)].map((found) => found[1]);
  assert.ok(used.length > 20);
  for (const key of used) assert.ok(Object.hasOwn(TEXTS.tr, key), key);
  for (const state of ['starting', 'running', 'finished', 'stopping', 'failed']) assert.ok(TEXTS.tr[`state_${state}`]);
  for (const phase of ['registration', 'preparation', 'voting', 'counting', 'final']) assert.ok(TEXTS.tr[`phase_${phase}`]);
});
