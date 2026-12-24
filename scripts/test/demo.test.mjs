// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The page of `make demo` (scripts/demo): which programs it starts and stops, with what, and who may ask. No live
// network is ever reached: the script, the wallets and the network are stand-ins, and .env is a temporary file.

import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer, request as httpRequest } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { PassThrough } from 'node:stream';
import { after, test } from 'node:test';
import { setImmediate as turn } from 'node:timers/promises';
import { ed25519 } from '@noble/curves/ed25519.js';
import { base58 } from '@scure/base';
import { TEXTS } from '../demo/page/texts.mjs';
import { MAINNET_BYTES_PER_VOTER, MAINNET_FIXED_BYTES, MAINNET_MAX_VOTERS, mainnetBytes } from '../../services/arweave-writer/src/funding.mjs';
import { endpoints } from '../../services/arweave-writer/src/config.mjs';
import { layerOf, originsOf, PERMANENT, walletsOf } from '../demo/networks.mjs';
import { Demo, LENGTHS, options, stepsOf, uploadsOf } from '../demo/run.mjs';
import { serve } from '../demo/server.mjs';
import { DEMO_LAYERS } from '../lib/envfile.mjs';

const ASK = { voters: 8, length: 'short', signing: 'automatic', cheating: false, profile: 'babybear4', lang: 'en' };
const TOKEN = 'ab'.repeat(32);
const root = mkdtempSync(join(tmpdir(), 'zkv-demo-'));
after(() => rmSync(root, { recursive: true, force: true }));

/** A demo whose programs are stand-ins; `programs` lists them in the order they were started. */
function standIn() {
  const programs = [];
  const layers = [];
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
  const origins = (layer) => {
    layers.push(layer);
    return { voting: 'http://127.0.0.1:9', voter: 'http://127.0.0.1:3000', verifier: 'http://127.0.0.1:3002' };
  };
  return { demo: new Demo({ root, start, origins }), programs, layers };
}
const until = async (check) => {
  for (let i = 0; i < 1_000 && !check(); i++) await turn();
  assert.ok(check());
};

test('only known choices become options, and never Ethereum\'s main network', () => {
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

  // Local unless a test network is named; the page's choice leads only to the closed list of layers.
  assert.equal(layerOf(ASK), 'e2e');
  assert.ok(!args.includes('--sepolia') && !args.includes('--turbo-dev'));
  for (const [choice, layer, flags] of [
    [{ ethereum: 'sepolia', arweave: 'local' }, 'demo-sepolia', ['--sepolia']],
    [{ ethereum: 'local', arweave: 'turbo-dev' }, 'demo-turbo-dev', ['--turbo-dev']],
    [{ ethereum: 'sepolia', arweave: 'turbo-dev' }, 'demo-sepolia-turbo-dev', ['--sepolia', '--turbo-dev']],
  ]) {
    assert.equal(layerOf(choice), layer);
    assert.ok(Object.hasOwn(DEMO_LAYERS, layer));
    assert.deepEqual(options({ ...ASK, ...choice }).slice(0, flags.length + 2), ['--demo', ...flags, '--voters']);
  }
  for (const bad of [{ ethereum: 'mainnet' }, { ethereum: 'mainnet', arweave: 'arweave-mainnet' }, { arweave: 'mainnet' }, { ethereum: '' }, { ethereum: null }, { arweave: 'toString' }, { ethereum: ['sepolia'] }]) {
    assert.throws(() => options({ ...ASK, ...bad }), Error, JSON.stringify(bad));
    assert.throws(() => layerOf(bad), Error, JSON.stringify(bad));
  }
  for (const [name, settings] of Object.entries(DEMO_LAYERS)) {
    assert.ok(settings.ETH_PROFILE !== 'mainnet', name);
    // Only the one that is named for it, and only there is the network's switch on.
    const permanent = name === 'demo-sepolia-arweave-mainnet';
    assert.deepEqual([settings.ARWEAVE_PROFILE === 'arweave-mainnet', Number(settings.ARWEAVE_MAINNET_MAX_AR) > 0], [permanent, permanent], name);
  }
});

test('an election on Arweave\'s main network is the measured one, with room for the person, and never the panel\'s', () => {
  const LIVE = { ...ASK, ethereum: 'sepolia', arweave: 'arweave-mainnet' };
  assert.equal(layerOf(LIVE), 'demo-sepolia-arweave-mainnet');
  const args = options({ ...LIVE, voters: 63 });
  assert.deepEqual(args.slice(0, 5), ['--demo', '--sepolia', '--arweave-mainnet', '--voters', '63']);
  // devtool's own group size: smaller groups upload more than was measured.
  assert.ok(args.includes('--guest') && args.includes('--register') && !args.includes('--group-size') && !args.includes('--panel'));
  assert.ok(options({ ...LIVE, cheating: true }).includes('--invalid'));
  for (const [bad, why] of [[{ ethereum: 'local' }, 'ethereum'], [{ ethereum: undefined }, 'ethereum'], [{ voters: 64 }, 'voters'], [{ signing: 'panel' }, 'signing'], [{ profile: 'babybear8' }, 'profile']]) {
    assert.throws(() => options({ ...LIVE, ...bad }), { message: why }, why);
  }
  assert.deepEqual(stepsOf(LIVE), ['room', 'build', 'estimate', 'uploads', 'services']);
  // The page's copy of the writer's numbers.
  assert.deepEqual(PERMANENT, { payment: endpoints('arweave-mainnet').payment, voters: MAINNET_MAX_VOTERS, fixedBytes: MAINNET_FIXED_BYTES, bytesPerVoter: MAINNET_BYTES_PER_VOTER });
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

test('the counter and the call for a signature come from the services themselves', async () => {
  // Word for word what the two services print; a ballot counts once, and the other items do not.
  const closed = 'voting-server: election a392: closed; 3 counted ballots queued for Arweave';
  const item = (n, kind = 'ballot-proof') => `arweave-writer: item ${n} (${kind}): 6/6 data items sent`;
  const silence = 'arweave-writer: no answer from Turbo within 8 s; sending the same content at once under a new id';
  assert.equal(uploadsOf('', `${item(1, 'manifest')} index x\n`), null);
  assert.deepEqual(uploadsOf('', silence), { done: 0, total: 0, silent: true });
  assert.deepEqual(uploadsOf(`x\n${closed}\n`, [item(1, 'voting-tree'), item(4), item(4), silence, item(5), ''].join('\n')), { done: 2, total: 3, silent: false });
  assert.deepEqual(uploadsOf(closed, [item(4), silence, ''].join('\n')), { done: 1, total: 3, silent: true });
  const source = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');
  assert.ok(source('../../services/voting-server/src/scheduler.rs').includes('election {}: closed; {count} counted ballots queued for Arweave'));
  const writer = source('../../services/arweave-writer/src/main.mjs');
  for (const text of ['item ${r.item} (${r.kind}): ', 'no answer from Turbo within ']) assert.ok(writer.includes(text), text);

  // A voting server with one election, whose unsigned and signed records appear one after the other.
  const now = Math.floor(Date.now() / 1000);
  const election = { phase: 'preparation', preparation_end: null, manifest: { manifest: { election_id: 'ab', name: 'Deneme', proof_profile: 'babybear4', schedule: { preparation_end: now + 60, voting_start: now + 120 } } } };
  const there = new Set();
  const server = createServer((request, response) => {
    if (request.url === '/v1/elections') return response.end(JSON.stringify({ elections: [election] }));
    response.statusCode = there.has(request.url.replace('/v1/elections/ab/', '')) ? 200 : 409;
    return response.end('{}');
  });
  await new Promise((up) => server.listen(0, '127.0.0.1', up));
  try {
    const { demo } = standIn();
    Object.assign(demo, { state: 'running', signing: 'panel', at: { voting: `http://127.0.0.1:${server.address().port}` } });
    const due = async () => (await demo.view()).signature?.kind ?? null;
    there.add('voting-tree/draft');
    assert.equal(await due(), null, 'the preparation still runs');
    election.manifest.manifest.schedule.preparation_end = now - 1;
    assert.deepEqual((await demo.view()).signature, { kind: 'voting_root', name: 'Deneme', start: now + 120 });
    there.delete('voting-tree/draft');
    assert.equal(await due(), null, 'nothing to sign yet');
    there.add('voting-tree/draft').add('voting-tree');
    assert.equal(await due(), null, 'signed');
    election.phase = 'counting';
    assert.equal(await due(), null, 'the count still runs');
    there.add('result/draft');
    assert.equal(await due(), 'result');
    demo.signing = 'automatic';
    assert.equal(await due(), null, 'nobody has to sign');
  } finally {
    server.closeAllConnections();
    await new Promise((down) => server.close(down));
  }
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

test('the reason of a failure stays visible above the services\' logs', async () => {
  const { demo, programs } = standIn();
  demo.begin(ASK);
  programs[0].stderr.write('devtool: the reason\n');
  await until(() => demo.lines.length === 1);
  programs[0].stderr.write(`----- data/e2e/logs/a.log (last 40 lines)\n${'a line\n'.repeat(40)}----- data/e2e/logs/b.log (last 40 lines)\ne2e: the run ended with status 1\n`);
  await until(() => demo.lines.at(-1) === 'e2e: the run ended with status 1');
  programs[0].emit('close', 1);
  await demo.ended;
  const { lines } = await demo.view();
  assert.equal(lines[0], 'devtool: the reason');
  assert.equal(lines.length, 31);
});

test('on a test network the script asks, and only the answer to its open question reaches it', async () => {
  const { demo, programs, layers } = standIn();
  demo.begin({ ...ASK, ethereum: 'sepolia', arweave: 'turbo-dev' });
  const [script] = programs;
  assert.deepEqual([layers, script.opts.env.ZKV_CONFIG], [['demo-sepolia-turbo-dev'], 'demo-sepolia-turbo-dev']);
  const sent = () => String(script.stdin.read() ?? '');
  assert.throws(() => demo.answer({ id: 1, word: 'sepolia' }), /question/, 'nothing was asked yet');

  // Before the election the page shows what the script is busy with.
  script.stdout.write('e2e: step build\n');
  script.stderr.write('   Compiling zk-pqc-voting-chain v0.1.0\n\n');
  await until(() => demo.step !== null && demo.lines.length === 2);
  const { progress } = await demo.view();
  assert.deepEqual([progress.steps, progress.at, progress.line], [['network', 'build', 'estimate', 'uploads', 'services'], 'build', 'Compiling zk-pqc-voting-chain v0.1.0']);
  assert.ok(Number.isInteger(progress.seconds) && progress.stepSeconds <= progress.seconds + 1);

  script.stdout.write('e2e: question 1 sepolia sepolia 600 {"costWei":"5","stepWei":"9"}\n');
  await until(() => demo.question !== null);
  const { question, networks } = await demo.view();
  assert.deepEqual([question.id, question.kind, question.word, question.shown], [1, 'sepolia', 'sepolia', { costWei: '5', stepWei: '9' }]);
  assert.ok(question.until > Date.now() + 590_000);
  assert.deepEqual(networks, { ethereum: 'sepolia', arweave: 'turbo-dev' });
  for (const bad of [{}, { id: 1 }, { id: 2, word: 'sepolia' }, { id: '1', word: 'sepolia' }, { id: 1, word: 'turbo-dev' }, { id: 1, word: 'sepolia\n2 turbo-dev' }]) {
    assert.throws(() => demo.answer(bad), Error, JSON.stringify(bad));
  }
  assert.equal(sent(), '');
  demo.answer({ id: 1, word: 'sepolia' });
  assert.equal(sent(), '1 sepolia\n');
  assert.throws(() => demo.answer({ id: 1, word: 'sepolia' }), /question/, 'answered once');
  script.stdout.write('e2e: answer 1 yes\n');

  script.stdout.write('e2e: the mock election runs\n');
  await until(() => programs.length === 2);
  assert.equal(programs[1].opts.env.ZKV_CONFIG, 'demo-sepolia-turbo-dev', 'the panel reads the same settings');
  script.stdout.write('e2e: the Sepolia limit is reached; the write waits for the panel\n');
  await until(() => demo.atLimit);
  assert.deepEqual([(await demo.view()).atLimit, (await demo.view()).progress], [true, null]);

  // Paid uploads: no answer in time ends the run, and the page says why.
  script.stdout.write('e2e: question 2 paid turbo-dev 600 {"bytes":1}\n');
  await until(() => demo.question !== null);
  script.stdout.write('e2e: answer 2 timeout\n');
  await until(() => demo.question === null);
  assert.throws(() => demo.answer({ id: 2, word: 'turbo-dev' }), /question/, 'too late');
  script.emit('close', 1);
  await demo.ended;
  const ended = await demo.view();
  assert.deepEqual([ended.state, ended.declined], ['failed', 'timeout']);
});

test('.env and the wallets are opened only for a chosen test network, and only addresses and balances leave', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'zkv-demo-wallets-'));
  after(() => rmSync(dir, { recursive: true, force: true }));
  const example = 'ETH_PROFILE=anvil\nARWEAVE_PROFILE=arlocal\nVOTING_SERVER_PORT=8080\nVOTER_WEB_PORT=3000\nVERIFIER_WEB_PORT=3002\nSEPOLIA_RPC_URL=\nSOLANA_RPC_URL=\nSEPOLIA_PRIVATE_KEY_FILE=\nSOLANA_PRIVATE_KEY_FILE=\nARWEAVE_JWK_FILE=\n';
  writeFileSync(join(dir, '.env.example'), example);
  writeFileSync(join(dir, '.env.e2e'), 'VOTING_SERVER_PORT=18080\n');
  const env = { ...process.env, CI: '', GITHUB_ACTIONS: '' };

  // Not an env file at all: opening it would throw.
  writeFileSync(join(dir, '.env'), 'broken', { mode: 0o600 });
  assert.equal(originsOf(dir, 'e2e', env).voting, 'http://127.0.0.1:18080');
  assert.deepEqual(await walletsOf(dir, { ethereum: 'local', arweave: 'local' }, { env }), {});
  await assert.rejects(walletsOf(dir, { ethereum: 'sepolia' }, { env }), /\.env:1/);

  // Anvil's public test key; the provider's address holds a made-up access key.
  const key = '0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80';
  writeFileSync(join(dir, 'eth-key'), `${key}\n`, { mode: 0o600 });
  writeFileSync(join(dir, '.env'), 'ETH_PROFILE=mainnet\nVOTING_SERVER_PORT=8090\nSEPOLIA_RPC_URL=https://node.example/ACCESS-KEY\nSEPOLIA_PRIVATE_KEY_FILE=eth-key\nSOLANA_PRIVATE_KEY_FILE=closed\n');
  chmodSync(join(dir, '.env'), 0o600);
  assert.equal(originsOf(dir, 'demo-sepolia', env).voting, 'http://127.0.0.1:8090');
  const asked = [];
  const fetchImpl = async (url) => {
    asked.push(String(url));
    return new Response(JSON.stringify({ jsonrpc: '2.0', id: 1, result: '0x16345785d8a0000' }));
  };
  const sepolia = await walletsOf(dir, { ethereum: 'sepolia', arweave: 'local' }, { env, fetchImpl });
  assert.deepEqual(sepolia, { sepolia: { address: '0xf39fd6e51aad88f6f4ce6ab8827279cfffb92266', eth: '0.1' } });
  assert.deepEqual(asked, ['https://node.example/ACCESS-KEY']);
  // A wallet that cannot be used is `null`: the page says so and does not start.
  const both = await walletsOf(dir, { ethereum: 'sepolia', arweave: 'turbo-dev' }, { env, fetchImpl });
  assert.equal(both.solana, null);
  assert.ok(!/ACCESS-KEY|ac0974be/.test(JSON.stringify(both)));
});

test('the publisher\'s account on Arweave\'s main network says how many fake voters fit, and names credits', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'zkv-demo-permanent-'));
  after(() => rmSync(dir, { recursive: true, force: true }));
  // A key made up for this test, as a wallet exports it: base58 of 64 bytes.
  const seed = new Uint8Array(32).fill(7);
  const address = ed25519.getPublicKey(seed);
  writeFileSync(join(dir, 'sol-key'), `${base58.encode(new Uint8Array([...seed, ...address]))}\n`, { mode: 0o600 });
  writeFileSync(join(dir, '.env.example'), 'ETH_PROFILE=anvil\nARWEAVE_PROFILE=arlocal\nARWEAVE_MAINNET_MAX_AR=0\nSEPOLIA_RPC_URL=\nSOLANA_RPC_URL=\nSEPOLIA_PRIVATE_KEY_FILE=\nSOLANA_PRIVATE_KEY_FILE=\nARWEAVE_JWK_FILE=\n');
  writeFileSync(join(dir, '.env'), 'SOLANA_PRIVATE_KEY_FILE=sol-key\n', { mode: 0o600 });
  const env = { ...process.env, CI: '', GITHUB_ACTIONS: '' };
  const choice = { ethereum: 'sepolia', arweave: 'arweave-mainnet' };
  const asked = [];
  const read = async (free, credit) => (await walletsOf(dir, choice, {
    env,
    fetchImpl: async (url) => {
      asked.push(String(url));
      return url.includes('/free') ? free() : credit();
    },
  })).permanent;
  const bytesLeft = (n) => () => new Response(JSON.stringify({ bytesRemaining: n }));
  const unknown = () => new Response('User Not Found', { status: 404 });
  const full = await read(bytesLeft(10_485_760), unknown);
  assert.equal(full.address, base58.encode(address));
  assert.deepEqual([full.freeBytes, full.voters, full.noCredits], [10_485_760, 63, true]);
  // Only the main network's service is asked: neither devnet's balance nor turbo-dev's credits matter here.
  assert.ok(asked.length === 2 && asked.every((url) => url.startsWith(`${PERMANENT.payment}/`)));
  // As many as the writer's own check allows with the person as one more voter, and not one more.
  const part = (await read(bytesLeft(3_000_000), unknown)).voters;
  assert.ok(mainnetBytes(part + 1, 'babybear4') <= 3_000_000 && mainnetBytes(part + 2, 'babybear4') > 3_000_000);
  assert.equal((await read(bytesLeft(1_000_000), unknown)).voters, 0);
  const credits = (winc) => () => new Response(JSON.stringify({ winc }));
  assert.equal((await read(bytesLeft(10_485_760), credits('7'))).noCredits, false);
  assert.equal((await read(bytesLeft(10_485_760), credits('0'))).noCredits, true);
  // What cannot be read is not guessed.
  const unread = await read(() => new Response('', { status: 503 }), () => { throw new Error('offline'); });
  assert.deepEqual([unread.freeBytes, unread.voters, unread.noCredits], [null, null, null]);
  // Under CI nothing is asked: the layer itself is refused there.
  await assert.rejects(walletsOf(dir, choice, { env: { ...env, CI: 'true' } }), /never used in CI/);
});

test('a permanent election: its own question, what stays after an early end, and the kept report', async () => {
  const { demo, programs, layers } = standIn();
  const start = () => {
    demo.begin({ ...ASK, ethereum: 'sepolia', arweave: 'arweave-mainnet' });
    return programs.at(-1);
  };
  let script = start();
  assert.deepEqual(layers, ['demo-sepolia-arweave-mainnet']);
  script.stdout.write('e2e: question 1 arweave-mainnet arweave-mainnet 600 {"bytes":2725000,"freeBytes":10485760}\n');
  await until(() => demo.question !== null);
  assert.throws(() => demo.answer({ id: 1, word: 'sepolia' }), /word/, 'a yes to another network');
  assert.deepEqual((await demo.view()).question.shown, { bytes: 2725000, freeBytes: 10485760 });
  // Nothing was sent before the election ran.
  script.emit('close', 1);
  await demo.ended;
  assert.equal((await demo.view()).partial, false);

  script = start();
  script.stdout.write('e2e: the mock election runs\n');
  await until(() => demo.state === 'running');
  script.emit('close', 1);
  await demo.ended;
  assert.deepEqual([demo.state, (await demo.view()).partial], ['failed', true]);

  script = start();
  const id = '0c'.repeat(28);
  script.stdout.write(`e2e: the mock election runs\ne2e: kept ${id} reports/2026-12-24-arweave-mainnet-0c0c0c0c\ne2e: the mock election is finished\n`);
  await until(() => demo.state === 'finished');
  assert.deepEqual((await demo.view()).kept, { id, folder: 'reports/2026-12-24-arweave-mainnet-0c0c0c0c' });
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
    at: { voter: 'http://127.0.0.1:3000', verifier: 'http://127.0.0.1:3002' },
    busy: true,
    begin: (asked) => calls.push(asked),
    stop: async () => calls.push('stop'),
    answer: (given) => calls.push(given),
    link: async () => `http://127.0.0.1:3001/#login=${TOKEN}`,
    finished: async () => null,
    view: async () => ({ state: 'idle' }),
  };
  const { origin, close } = await serve({ demo, wallets: async (choice) => (calls.push(choice), { sepolia: null }) });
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
    for (const path of ['/start', '/stop', '/answer', '/wallets']) assert.equal((await post(path, headers)).status, 403);
  }
  assert.deepEqual(JSON.parse((await post('/wallets', { ...json, Origin: origin }, '{"ethereum":"sepolia"}')).text), { sepolia: null });
  assert.equal((await post('/answer', { ...json, Origin: origin }, '{"id":1,"word":"no"}')).status, 200);
  assert.deepEqual(calls.splice(0), [{ ethereum: 'sepolia' }, { id: 1, word: 'no' }]);
  for (const path of ['/wallets', '/answer']) assert.equal((await ask(path)).status, 404, 'never with a plain link');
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
  for (const state of ['starting', 'starting_live', 'running', 'finished', 'stopping', 'failed', 'question', 'declined', 'no_answer']) assert.ok(TEXTS.tr[`state_${state}`]);
  for (const kind of ['sepolia', 'turbo-dev', 'arweave-mainnet', 'paid', 'limit']) assert.ok(TEXTS.tr[`question_${kind}`] && TEXTS.tr[`question_${kind}_text`]);
  for (const step of ['network', 'room', 'build', 'estimate', 'uploads', 'services']) assert.ok(TEXTS.tr[`step_${step}`]);
  // A permanent election has its own wording where the network matters.
  for (const key of ['voters_hint', 'banner_live', 'wallets_test', 'verifier_text_live', 'question_allow']) assert.ok(TEXTS.tr[key] && TEXTS.tr[`${key}_permanent`], key);
  for (const phase of ['registration', 'preparation', 'voting', 'counting', 'final']) assert.ok(TEXTS.tr[`phase_${phase}`]);
});
