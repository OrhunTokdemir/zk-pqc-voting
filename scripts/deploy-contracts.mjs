#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// make deploy-contracts: deploys contracts/ (SSTORE2Store, ProofRegistry, NullifierRegistry) with
// `forge script script/Deploy.s.sol`, for one Ethereum profile (docs/decisions.md, "Faz 7").
//
//   node scripts/deploy-contracts.mjs [--network anvil|sepolia|mainnet] [--budget ETH] [--max-gas-price GWEI]
//                                     [--yes]
//
// Rules:
// - Secrets never go on a command line (`ps` and shell history show arguments): the RPC URL reaches forge as
//   DEPLOY_RPC_URL (foundry.toml's `deploy` endpoint), the signing key as DEPLOYER_PRIVATE_KEY (read by
//   Deploy.s.sol), the Etherscan key as ETHERSCAN_API_KEY, the keystore path as ETH_KEYSTORE. Nothing is printed
//   but public facts (network, chain id, gas, price, addresses).
// - Every real network first runs a dry run: the estimated gas × the current gas price, plus 20 %, must fit the
//   budget, and the current price must not exceed the cap; otherwise nothing is sent.
// - sepolia: budget and cap from SEPOLIA_BUDGET_ETH / SEPOLIA_MAX_GAS_GWEI (the flags may only lower them);
//   asks "yes" on a terminal, or needs --yes.
// - mainnet: off while MAINNET_BUDGET_ETH or MAINNET_MAX_GAS_GWEI is 0. Needs --budget and --max-gas-price, both
//   within those caps, a terminal, and the word "mainnet" typed in. Signs with a keystore or a Ledger only. Only
//   the project owner runs it (CLAUDE.md §2).
// - sepolia signs with the key in the 0600 file named by SEPOLIA_PRIVATE_KEY_FILE (make setup-ui); the old
//   SEPOLIA_PRIVATE_KEY= line of .env is refused (make wallets-migrate).
// - anvil: the public test key, loopback RPC only, no questions.
// - Under CI (CI=true or GITHUB_ACTIONS=true) the configuration only allows anvil.

import { spawnSync } from 'node:child_process';
import { resolve, dirname, join } from 'node:path';
import { createInterface } from 'node:readline/promises';
import { fileURLToPath } from 'node:url';
import { EnvFileError, isCI, loadConfig } from './lib/envfile.mjs';
import { readWalletText, sepoliaShape, WalletError } from './lib/wallets.mjs';

/** Used when SEPOLIA_RPC_URL is empty (question S7.1): a public endpoint that needs no API key. */
export const PUBLIC_SEPOLIA_RPC = 'https://ethereum-sepolia-rpc.publicnode.com';

/** Chain id each deployable profile must report. */
export const CHAIN_IDS = { anvil: 31337, sepolia: 11155111, mainnet: 1 };

/** Safety margin on the estimate (the budget check uses estimate × price × 1.2). */
const MARGIN = 1.2;

export class DeployError extends Error {}

/** Parses the command line. Unknown flags are errors (a typo must not drop a limit silently). */
export function parseArgs(argv) {
  const out = { network: null, budget: null, maxGasPrice: null, yes: false };
  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i];
    const value = () => {
      const v = argv[i + 1];
      if (v === undefined || v.startsWith('--')) throw new DeployError(`${a} needs a value`);
      i += 1;
      return v;
    };
    if (a === '--network') out.network = value();
    else if (a === '--budget') out.budget = positive(value(), '--budget');
    else if (a === '--max-gas-price') out.maxGasPrice = positive(value(), '--max-gas-price');
    else if (a === '--yes') out.yes = true;
    else throw new DeployError(`unknown argument ${a}`);
  }
  return out;
}

function positive(text, what) {
  if (!/^[0-9]+(\.[0-9]+)?$/.test(text) || !(Number(text) > 0)) {
    throw new DeployError(`${what}: expected a positive decimal number`);
  }
  return Number(text);
}

/** A non-negative decimal from the configuration (0 means "off"). */
function configNumber(values, key) {
  const text = values.get(key) ?? '';
  if (!/^[0-9]+(\.[0-9]+)?$/.test(text)) throw new DeployError(`${key}: expected a decimal number`);
  return Number(text);
}

function isLoopbackUrl(url) {
  try {
    const u = new URL(url);
    return u.protocol === 'http:' && ['127.0.0.1', 'localhost', '[::1]'].includes(u.hostname);
  } catch {
    return false;
  }
}

/**
 * Decides what to run, from the configuration and the flags, without running anything. The result holds the
 * child environment (with the secrets) apart from the arguments (without them).
 * @returns {{network:string, chainId:number, env:Record<string,string>, signerArgs:string[], verify:boolean,
 *            budgetEth:number|null, maxGwei:number|null, confirm:'none'|'yes'|'mainnet'}}
 */
export function plan(values, args, { ci = false, root = process.cwd() } = {}) {
  const network = args.network ?? values.get('ETH_PROFILE');
  // The configuration loader only checks ETH_PROFILE under CI; a --network flag must not get around it.
  if (ci && network !== 'anvil') throw new DeployError(`CI: only anvil may be used, not '${network}'`);
  const env = {};
  const signerArgs = [];
  let verify = false;
  let budgetEth = null;
  let maxGwei = null;
  let confirm = 'none';

  if (network === 'anvil') {
    const rpc = values.get('ANVIL_RPC_URL') ?? '';
    if (!isLoopbackUrl(rpc)) throw new DeployError('ANVIL_RPC_URL must be a plain-HTTP loopback URL');
    env.DEPLOY_RPC_URL = rpc;
    env.DEPLOYER_PRIVATE_KEY = values.get('ANVIL_PRIVATE_KEY') ?? '';
  } else if (network === 'sepolia') {
    env.DEPLOY_RPC_URL = values.get('SEPOLIA_RPC_URL') || PUBLIC_SEPOLIA_RPC;
    let key;
    try {
      key = readWalletText(values, 'SEPOLIA_PRIVATE_KEY_FILE', root);
    } catch (e) {
      throw new DeployError(e instanceof WalletError ? e.message : 'SEPOLIA_PRIVATE_KEY_FILE: cannot be read');
    }
    if (!key) throw new DeployError('SEPOLIA_PRIVATE_KEY_FILE is not set (enter the key with make setup-ui; check with make doctor)');
    const shape = sepoliaShape(key);
    if (!shape.ok) throw new DeployError(`SEPOLIA_PRIVATE_KEY_FILE: ${shape.reason}`);
    env.DEPLOYER_PRIVATE_KEY = key;
    budgetEth = lower(configNumber(values, 'SEPOLIA_BUDGET_ETH'), args.budget);
    maxGwei = lower(configNumber(values, 'SEPOLIA_MAX_GAS_GWEI'), args.maxGasPrice);
    if (!(budgetEth > 0) || !(maxGwei > 0)) throw new DeployError('sepolia: the budget and the gas price cap must be above 0');
    confirm = 'yes';
  } else if (network === 'mainnet') {
    const capEth = configNumber(values, 'MAINNET_BUDGET_ETH');
    const capGwei = configNumber(values, 'MAINNET_MAX_GAS_GWEI');
    if (capEth === 0 || capGwei === 0) {
      throw new DeployError('mainnet is off (MAINNET_BUDGET_ETH or MAINNET_MAX_GAS_GWEI is 0)');
    }
    if (args.budget === null || args.maxGasPrice === null) {
      throw new DeployError('mainnet needs --budget <ETH> and --max-gas-price <gwei>');
    }
    if (args.budget > capEth) throw new DeployError('--budget is above MAINNET_BUDGET_ETH');
    if (args.maxGasPrice > capGwei) throw new DeployError('--max-gas-price is above MAINNET_MAX_GAS_GWEI');
    budgetEth = args.budget;
    maxGwei = args.maxGasPrice;
    const rpc = values.get('MAINNET_RPC_URL') ?? '';
    if (!rpc) throw new DeployError('MAINNET_RPC_URL is not set');
    env.DEPLOY_RPC_URL = rpc;
    const signer = values.get('MAINNET_SIGNER');
    if (signer === 'ledger') {
      signerArgs.push('--ledger');
    } else if (signer === 'keystore') {
      const ks = values.get('MAINNET_KEYSTORE_PATH') ?? '';
      if (!ks) throw new DeployError('MAINNET_KEYSTORE_PATH is not set');
      env.ETH_KEYSTORE = ks; // forge asks for the keystore password itself
    } else {
      throw new DeployError('MAINNET_SIGNER must be keystore or ledger');
    }
    confirm = 'mainnet';
  } else {
    throw new DeployError(`cannot deploy to '${network}' (anvil, sepolia or mainnet; anvil-fork is for previews)`);
  }

  if (network !== 'anvil') {
    const etherscan = values.get('ETHERSCAN_API_KEY') ?? '';
    if (etherscan) {
      env.ETHERSCAN_API_KEY = etherscan;
      verify = true;
    }
  }
  return { network, chainId: CHAIN_IDS[network], env, signerArgs, verify, budgetEth, maxGwei, confirm };
}

/** The configured limit, or the flag when it is lower (a flag may only tighten a limit). */
function lower(configured, flag) {
  return flag !== null && flag < configured ? flag : configured;
}

/**
 * Runs a Foundry tool in contracts/ with the plan's environment on top of `baseEnv`; returns stdout. Output is
 * not echoed, except for the real broadcast (`inherit`), where forge shows its progress and may ask for a
 * keystore password.
 */
function run(tool, args, p, contractsDir, { inherit = false, baseEnv = process.env } = {}) {
  const r = spawnSync(tool, args, {
    cwd: contractsDir,
    env: { ...baseEnv, ...p.env },
    encoding: 'utf8',
    stdio: inherit ? ['inherit', 'inherit', 'inherit'] : ['ignore', 'pipe', 'pipe'],
  });
  if (r.error) throw new DeployError(`${tool} could not be started (is Foundry installed?)`);
  if (r.status !== 0) {
    // forge's own messages name the failing step; they hold no secret (the key and URL are not arguments).
    const tail = inherit ? '' : `\n${(r.stderr || r.stdout || '').split('\n').slice(-15).join('\n')}`;
    throw new DeployError(`${tool} ${args[0]} failed${tail}`);
  }
  return r.stdout ?? '';
}

/** Estimated total gas from a dry run's output. */
export function parseEstimate(text) {
  const m = /Estimated total gas used for script:\s*([0-9]+)/.exec(text);
  if (!m) throw new DeployError('could not read the gas estimate from forge script');
  return Number(m[1]);
}

/** The budget and price checks, before anything is sent. Returns the expected cost in ETH. */
export function checkCost(p, gas, gasPriceWei) {
  const gwei = gasPriceWei / 1e9;
  const costEth = (gas * gasPriceWei * MARGIN) / 1e18;
  if (p.maxGwei !== null && gwei > p.maxGwei) {
    throw new DeployError(`gas price ${gwei.toFixed(3)} gwei is above the cap of ${p.maxGwei} gwei; nothing was sent`);
  }
  if (p.budgetEth !== null && costEth > p.budgetEth) {
    throw new DeployError(`estimated cost ${costEth.toFixed(6)} ETH is above the budget of ${p.budgetEth} ETH; nothing was sent`);
  }
  return costEth;
}

/** Room for what forge adds to its gas estimate (its default multiplier is 130 %). */
const FORGE_GAS_ROOM = 1.3;

/**
 * The highest price per gas forge may offer (`--with-gas-price`): the cap, but never so high that the whole
 * deployment could pass the budget. The tip that is really paid can be far above what `cast gas-price` says (on
 * Sepolia it is nearly the whole price), so the check before sending is not enough by itself. Null = no limit.
 */
export function highestFee(p, gas) {
  const capWei = p.maxGwei === null ? Infinity : Math.floor(p.maxGwei * 1e9);
  const budgetWei = p.budgetEth === null ? Infinity : Math.floor((p.budgetEth * 1e18) / (gas * FORGE_GAS_ROOM));
  const wei = Math.min(capWei, budgetWei);
  return Number.isFinite(wei) ? wei : null;
}

async function ask(question, input = process.stdin, output = process.stderr) {
  const rl = createInterface({ input, output });
  try {
    return (await rl.question(question)).trim();
  } finally {
    rl.close();
  }
}

/** Asks for the confirmation the plan needs; throws when it is missing. */
export async function confirmOrRefuse(p, args, { isTTY = process.stdin.isTTY, prompt = ask } = {}) {
  if (p.confirm === 'none') return;
  if (p.confirm === 'yes' && args.yes) return;
  if (!isTTY) throw new DeployError(`${p.network}: confirmation needs a terminal${p.confirm === 'yes' ? ' (or --yes)' : ''}`);
  if (p.confirm === 'mainnet') {
    const answer = await prompt('This spends real ETH on mainnet. Type "mainnet" to deploy: ');
    if (answer !== 'mainnet') throw new DeployError('not confirmed; nothing was sent');
  } else {
    const answer = await prompt(`Deploy to ${p.network}? Type "yes": `);
    if (answer !== 'yes') throw new DeployError('not confirmed; nothing was sent');
  }
}

export async function main(argv, { root, env = process.env, io = {} } = {}) {
  const args = parseArgs(argv);
  const { values } = loadConfig({ root, env });
  const p = plan(values, args, { ci: isCI(env), root });
  const contractsDir = join(root, 'contracts');
  const exec = (tool, a, opts = {}) => run(tool, a, p, contractsDir, { ...opts, baseEnv: env });
  const log = io.log ?? ((s) => console.error(s));
  const script = ['script', 'script/Deploy.s.sol', '--rpc-url', 'deploy'];

  // The node must be the network the profile names (a wrong URL in .env must not deploy elsewhere).
  const chainId = Number(exec('cast', ['chain-id', '--rpc-url', 'deploy']).trim());
  if (chainId !== p.chainId) throw new DeployError(`the RPC reports chain ${chainId}, expected ${p.chainId} for ${p.network}`);

  // Dry run: simulates the deployment and estimates its gas; sends nothing.
  const gas = parseEstimate(exec('forge', [...script, ...p.signerArgs]));
  const priceWei = Number(exec('cast', ['gas-price', '--rpc-url', 'deploy']).trim());
  const costEth = checkCost(p, gas, priceWei);
  log(`deploy: ${p.network} (chain ${chainId}), ~${gas} gas at ${(priceWei / 1e9).toFixed(3)} gwei, ` +
    `estimated ${costEth.toFixed(6)} ETH with a 20% margin${p.budgetEth !== null ? `, never more than the budget of ${p.budgetEth} ETH` : ''}`);
  await confirmOrRefuse(p, args, io);

  // Each transaction waits for the previous one (--slow).
  const send = [...script, ...p.signerArgs, '--broadcast', '--slow'];
  const fee = highestFee(p, gas);
  if (fee !== null) send.push('--with-gas-price', String(fee));
  if (p.verify) send.push('--verify');
  exec('forge', send, { inherit: !io.quiet });
  log(`deploy: done; addresses in contracts/deployments/${chainId}.json`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
  try {
    await main(process.argv.slice(2), { root });
  } catch (e) {
    const known = e instanceof DeployError || e instanceof EnvFileError;
    console.error(`deploy-contracts: ${known ? e.message : 'unexpected error'}`);
    process.exit(1);
  }
}
