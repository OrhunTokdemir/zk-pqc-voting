// SPDX-License-Identifier: MIT OR Apache-2.0
//
// scripts/deploy-contracts.mjs: mainnet never runs without its caps, flags, a terminal and the typed word;
// budgets and price caps stop a deployment before anything is sent; secrets reach forge only through the
// environment, never as arguments. Foundry is replaced by fake `forge` and `cast` programs that record how they
// were called, so no chain and no network is involved.

import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { chmodSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import {
  DeployError, PUBLIC_SEPOLIA_RPC, checkCost, confirmOrRefuse, highestFee, main, parseArgs, parseEstimate, plan,
} from '../deploy-contracts.mjs';
import { NO_CI, WITH_CI, assertNoLeak, tempRoot } from './helpers.mjs';

const ANVIL_KEY = '0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80'; // Anvil's public key #0

/** Values as loadConfig returns them, with overrides. */
function values(over = {}) {
  return new Map(Object.entries({
    ETH_PROFILE: 'anvil',
    ANVIL_RPC_URL: 'http://127.0.0.1:8545',
    ANVIL_PRIVATE_KEY: ANVIL_KEY,
    SEPOLIA_RPC_URL: '',
    SEPOLIA_PRIVATE_KEY_FILE: '',
    SEPOLIA_BUDGET_ETH: '0.1',
    SEPOLIA_MAX_GAS_GWEI: '10',
    MAINNET_RPC_URL: '',
    MAINNET_KEYSTORE_PATH: '',
    MAINNET_SIGNER: 'keystore',
    MAINNET_BUDGET_ETH: '0',
    MAINNET_MAX_GAS_GWEI: '0',
    ETHERSCAN_API_KEY: '',
    ...over,
  }));
}

const args = (a = []) => parseArgs(a);

/** Writes `key` to a fresh 0600 file (the SEPOLIA_PRIVATE_KEY_FILE of a test) and returns its path. */
function keyFile(t, key, mode = 0o600) {
  const r = tempRoot([]);
  t.after(r.cleanup);
  const path = join(r.dir, 'sepolia-key');
  writeFileSync(path, `${key}\n`, { mode });
  chmodSync(path, mode);
  return path;
}
const secret = () => `0x${randomBytes(32).toString('hex')}`;

test('anvil: the public test key goes to the environment; only a loopback RPC is accepted', () => {
  const p = plan(values(), args());
  assert.equal(p.network, 'anvil');
  assert.equal(p.chainId, 31337);
  assert.equal(p.env.DEPLOYER_PRIVATE_KEY, ANVIL_KEY);
  assert.equal(p.confirm, 'none');
  assert.deepEqual(p.signerArgs, []);
  assert.throws(() => plan(values({ ANVIL_RPC_URL: 'http://10.0.0.5:8545' }), args()), DeployError);
  assert.throws(() => plan(values({ ANVIL_RPC_URL: 'https://127.0.0.1:8545' }), args()), DeployError);
});

test('sepolia: needs the key, uses the public RPC when none is set, flags only lower the limits', (t) => {
  assert.throws(() => plan(values(), args(['--network', 'sepolia'])), /SEPOLIA_PRIVATE_KEY_FILE is not set/);
  // The old .env line is refused, not used; a loose or malformed file too; no message carries the key.
  const old = secret();
  assert.throws(() => plan(values({ SEPOLIA_PRIVATE_KEY: old }), args(['--network', 'sepolia'])), (e) => /wallets-migrate/.test(e.message) && !e.message.includes(old.slice(2, 14)));
  assert.throws(() => plan(values({ SEPOLIA_PRIVATE_KEY_FILE: keyFile(t, old, 0o644) }), args(['--network', 'sepolia'])), /chmod 600/);
  assert.throws(() => plan(values({ SEPOLIA_PRIVATE_KEY_FILE: keyFile(t, old.slice(2)) }), args(['--network', 'sepolia'])), (e) => /invalid format/.test(e.message) && !e.message.includes(old.slice(2, 14)));
  const key = secret();
  const file = keyFile(t, key);
  const p = plan(values({ SEPOLIA_PRIVATE_KEY_FILE: file }), args(['--network', 'sepolia']));
  assert.equal(p.env.DEPLOY_RPC_URL, PUBLIC_SEPOLIA_RPC);
  assert.equal(p.env.DEPLOYER_PRIVATE_KEY, key);
  assert.equal(p.budgetEth, 0.1);
  assert.equal(p.maxGwei, 10);
  assert.equal(p.confirm, 'yes');
  assert.equal(p.verify, false); // no Etherscan key, no verification
  const lowered = plan(values({ SEPOLIA_PRIVATE_KEY_FILE: file }), args(['--network', 'sepolia', '--budget', '0.01', '--max-gas-price', '2']));
  assert.equal(lowered.budgetEth, 0.01);
  assert.equal(lowered.maxGwei, 2);
  const raised = plan(values({ SEPOLIA_PRIVATE_KEY_FILE: file }), args(['--network', 'sepolia', '--budget', '5', '--max-gas-price', '500']));
  assert.equal(raised.budgetEth, 0.1);
  assert.equal(raised.maxGwei, 10);
});

test('mainnet: off at 0, needs both flags within the caps, a signer, and asks for the typed word', () => {
  const m = ['--network', 'mainnet'];
  assert.throws(() => plan(values(), args(m)), /mainnet is off/);
  const on = { MAINNET_BUDGET_ETH: '0.5', MAINNET_MAX_GAS_GWEI: '20', MAINNET_RPC_URL: 'https://rpc.invalid/k', MAINNET_KEYSTORE_PATH: '/k/s' };
  assert.throws(() => plan(values(on), args(m)), /--budget/);
  assert.throws(() => plan(values(on), args([...m, '--budget', '0.1'])), /--max-gas-price/);
  assert.throws(() => plan(values(on), args([...m, '--budget', '0.6', '--max-gas-price', '5'])), /above MAINNET_BUDGET_ETH/);
  assert.throws(() => plan(values(on), args([...m, '--budget', '0.1', '--max-gas-price', '21'])), /above MAINNET_MAX_GAS_GWEI/);
  assert.throws(() => plan(values({ ...on, MAINNET_SIGNER: 'private-key' }), args([...m, '--budget', '0.1', '--max-gas-price', '5'])), /MAINNET_SIGNER/);
  const p = plan(values(on), args([...m, '--budget', '0.1', '--max-gas-price', '5']));
  assert.equal(p.confirm, 'mainnet');
  assert.equal(p.env.ETH_KEYSTORE, '/k/s'); // a path, through the environment
  assert.equal(p.env.DEPLOYER_PRIVATE_KEY, undefined); // never a raw key on mainnet
  const ledger = plan(values({ ...on, MAINNET_SIGNER: 'ledger' }), args([...m, '--budget', '0.1', '--max-gas-price', '5']));
  assert.deepEqual(ledger.signerArgs, ['--ledger']);
});

test('CI: a --network flag cannot leave anvil', () => {
  assert.throws(() => plan(values({ SEPOLIA_PRIVATE_KEY_FILE: '/nonexistent' }), args(['--network', 'sepolia']), { ci: true }), /CI/);
  assert.equal(plan(values(), args(), { ci: true }).network, 'anvil');
});

test('confirmation: mainnet needs a terminal and the exact word; --yes only works for sepolia', async () => {
  const mainnet = { network: 'mainnet', confirm: 'mainnet' };
  await assert.rejects(confirmOrRefuse(mainnet, args(['--yes']), { isTTY: false }), /terminal/);
  await assert.rejects(confirmOrRefuse(mainnet, args(), { isTTY: true, prompt: async () => 'yes' }), /not confirmed/);
  await assert.rejects(confirmOrRefuse(mainnet, args(), { isTTY: true, prompt: async () => 'Mainnet' }), /not confirmed/);
  await confirmOrRefuse(mainnet, args(), { isTTY: true, prompt: async () => 'mainnet' });
  const sepolia = { network: 'sepolia', confirm: 'yes' };
  await assert.rejects(confirmOrRefuse(sepolia, args(), { isTTY: false }), /--yes/);
  await confirmOrRefuse(sepolia, args(['--yes']), { isTTY: false });
});

test('budget and price cap stop the deployment before anything is sent', () => {
  const p = { budgetEth: 0.01, maxGwei: 10 };
  // 5 M gas at 1 gwei, +20 % = 0.006 ETH: fits.
  assert.ok(Math.abs(checkCost(p, 5_000_000, 1e9) - 0.006) < 1e-12);
  assert.throws(() => checkCost(p, 5_000_000, 11e9), /above the cap/);
  assert.throws(() => checkCost(p, 10_000_000, 1e9), /above the budget/);
  // The fee forge may offer: the cap, or less when the whole deployment at the cap would pass the budget.
  assert.equal(highestFee({ budgetEth: 1, maxGwei: 10 }, 1_000_000), 10e9);
  const fee = highestFee({ budgetEth: 0.1, maxGwei: 10 }, 9_425_623);
  assert.ok(fee < 10e9 && fee * 9_425_623 * 1.3 <= 0.1 * 1e18, String(fee));
  assert.equal(highestFee({ budgetEth: null, maxGwei: null }, 1_000_000), null);
  assert.equal(parseEstimate('...\nEstimated total gas used for script: 1234567\n...'), 1234567);
  assert.throws(() => parseEstimate('no estimate here'), DeployError);
  assert.throws(() => parseArgs(['--budgte', '1']), /unknown argument/);
  assert.throws(() => parseArgs(['--budget', '-1']), /positive/);
});

/** A temporary repo copy with fake `forge` and `cast` that log their arguments and a hash of the key. */
function fakeFoundry(t, envFile) {
  const r = tempRoot();
  t.after(r.cleanup);
  mkdirSync(join(r.dir, 'contracts'), { recursive: true });
  if (envFile) writeFileSync(join(r.dir, '.env'), envFile, { mode: 0o600 });
  const bin = join(r.dir, 'bin');
  mkdirSync(bin);
  const logFile = join(r.dir, 'calls.jsonl');
  const fake = `#!/usr/bin/env node
const fs = require('node:fs');
const tool = require('node:path').basename(process.argv[1]);
const argv = process.argv.slice(2);
fs.appendFileSync(process.env.FAKE_LOG, JSON.stringify({ tool, argv, env: Object.keys(process.env).filter((k) => /^(DEPLOY|ETH_|ETHERSCAN)/.test(k)).sort() }) + '\\n');
if (tool === 'cast' && argv[0] === 'chain-id') console.log(process.env.FAKE_CHAIN_ID);
else if (tool === 'cast' && argv[0] === 'gas-price') console.log(process.env.FAKE_GAS_PRICE);
else if (tool === 'forge' && !argv.includes('--broadcast')) console.log('Estimated total gas used for script: 3000000');
`;
  for (const tool of ['forge', 'cast']) {
    writeFileSync(join(bin, tool), fake.replace('#!/usr/bin/env node', `#!${process.execPath}`));
    chmodSync(join(bin, tool), 0o755);
  }
  const env = (over) => ({ ...NO_CI, PATH: `${bin}:${process.env.PATH}`, FAKE_LOG: logFile, ...over });
  const calls = () => readFileSync(logFile, 'utf8').trim().split('\n').map((l) => JSON.parse(l));
  return { dir: r.dir, env, calls };
}

test('anvil run: dry run, then broadcast; the key travels in the environment only', async (t) => {
  const f = fakeFoundry(t);
  await main([], { root: f.dir, env: f.env({ FAKE_CHAIN_ID: '31337', FAKE_GAS_PRICE: '1000000000' }), io: { log: () => {}, quiet: true } });
  const calls = f.calls();
  assert.deepEqual(calls.map((c) => `${c.tool} ${c.argv[0]}`), ['cast chain-id', 'forge script', 'cast gas-price', 'forge script']);
  assert.ok(calls[3].argv.includes('--broadcast'));
  assert.ok(calls.every((c) => c.argv.includes('deploy'))); // the RPC is the `deploy` alias, not a URL
  assert.ok(calls.every((c) => c.env.includes('DEPLOYER_PRIVATE_KEY') && c.env.includes('DEPLOY_RPC_URL')));
  assertNoLeak(JSON.stringify(calls.map((c) => c.argv)), { key: ANVIL_KEY });
});

test('sepolia run: secrets never appear as arguments; wrong chain or high price sends nothing', async (t) => {
  const key = secret();
  const rpc = `https://sepolia.example.invalid/v2/${randomBytes(16).toString('hex')}`;
  const etherscan = randomBytes(17).toString('hex');
  const f = fakeFoundry(t, `SEPOLIA_PRIVATE_KEY_FILE=${keyFile(t, key)}\nSEPOLIA_RPC_URL=${rpc}\nETHERSCAN_API_KEY=${etherscan}\n`);
  const io = { log: () => {}, quiet: true };

  await assert.rejects(main(['--network', 'sepolia', '--yes'], { root: f.dir, env: f.env({ FAKE_CHAIN_ID: '1', FAKE_GAS_PRICE: '1' }), io }), /expected 11155111/);
  await assert.rejects(main(['--network', 'sepolia', '--yes'], { root: f.dir, env: f.env({ FAKE_CHAIN_ID: '11155111', FAKE_GAS_PRICE: '20000000000' }), io }), /above the cap/);
  assert.ok(f.calls().every((c) => !c.argv.includes('--broadcast')), 'nothing was broadcast');

  await main(['--network', 'sepolia', '--yes'], { root: f.dir, env: f.env({ FAKE_CHAIN_ID: '11155111', FAKE_GAS_PRICE: '1000000000' }), io });
  const sent = f.calls().filter((c) => c.argv.includes('--broadcast'));
  assert.equal(sent.length, 1);
  assert.ok(sent[0].argv.includes('--verify'));
  assert.ok(sent[0].argv.includes('--slow'));
  assert.ok(sent[0].env.includes('ETHERSCAN_API_KEY'));
  assertNoLeak(JSON.stringify(f.calls().map((c) => c.argv)), { key, rpc, etherscan });
});

test('mainnet run without a terminal sends nothing, even against a node that says chain 1', async (t) => {
  const f = fakeFoundry(t, 'MAINNET_BUDGET_ETH=1\nMAINNET_MAX_GAS_GWEI=50\nMAINNET_RPC_URL=https://mainnet.example.invalid\nMAINNET_KEYSTORE_PATH=/nowhere/key\n');
  const env = f.env({ FAKE_CHAIN_ID: '1', FAKE_GAS_PRICE: '1000000000' });
  await assert.rejects(main(['--network', 'mainnet'], { root: f.dir, env, io: { log: () => {} } }), /--budget/);
  await assert.rejects(
    main(['--network', 'mainnet', '--budget', '0.5', '--max-gas-price', '10'], { root: f.dir, env, io: { log: () => {}, isTTY: false } }),
    /terminal/,
  );
  await assert.rejects(
    main(['--network', 'mainnet', '--budget', '0.5', '--max-gas-price', '10'], { root: f.dir, env, io: { log: () => {}, isTTY: true, prompt: async () => 'no' } }),
    /not confirmed/,
  );
  assert.ok(f.calls().every((c) => !c.argv.includes('--broadcast')), 'nothing was broadcast');
});

test('under CI the configuration refuses every network but anvil', async (t) => {
  const f = fakeFoundry(t);
  await assert.rejects(main(['--network', 'mainnet'], { root: f.dir, env: { ...f.env({}), ...WITH_CI, PATH: f.env({}).PATH }, io: { log: () => {} } }), /CI/);
});
