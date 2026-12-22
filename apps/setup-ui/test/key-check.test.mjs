// SPDX-License-Identifier: MIT OR Apache-2.0
//
// What the setup page says about a pasted wallet key (public/key-check.js): a key is taken in the forms wallets
// export, and the things people confuse with it are named: the recovery phrase, the address, the other chain's
// key, a key with a character missing. No answer holds the text. Every key here is generated.

import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { test } from 'node:test';
import { ed25519 } from '@noble/curves/ed25519.js';
import { base58 } from '@scure/base';
import { MESSAGES } from '../public/messages.js';
import { readKey, REASONS } from '../public/key-check.js';

const hex = randomBytes(32).toString('hex');
const seed = randomBytes(32);
const pub = ed25519.getPublicKey(seed);
const solana = base58.encode(new Uint8Array([...seed, ...pub]));
const words = (n) => Array.from({ length: n }, (_, i) => ['apple', 'river', 'stone'][i % 3]).join(' ');

test('a Sepolia key is taken with and without 0x, with spaces around it, and stored in one form', () => {
  for (const text of [hex, `0x${hex}`, `0X${hex}`, `  ${hex}\n`]) assert.deepEqual(readKey('sepolia', text), { ok: true, key: `0x${hex}` });
  const upper = hex.toUpperCase();
  assert.deepEqual(readKey('sepolia', upper), { ok: true, key: `0x${upper}` });
});

test('a Solana key is taken as Phantom exports it', () => {
  assert.deepEqual(readKey('solana', ` ${solana}\n`), { ok: true, key: solana });
});

test('what is not the key is named, and the answer does not hold it', () => {
  const cases = [
    ['sepolia', '', 'empty'], ['solana', ' \n', 'empty'],
    ...[12, 15, 24].flatMap((n) => [['sepolia', words(n), 'phrase'], ['solana', words(n).replaceAll(' ', '\n'), 'phrase']]),
    ['sepolia', `0x${randomBytes(20).toString('hex')}`, 'address'], ['solana', base58.encode(pub), 'address'],
    ['sepolia', solana, 'other_chain'], ['solana', hex, 'other_chain'], ['solana', `0x${hex}`, 'other_chain'],
    ['sepolia', `0x${hex.slice(1)}`, 'length'], ['sepolia', `${hex}ab`, 'length'], ['solana', solana.slice(0, 60), 'length'],
    ['sepolia', `0x${hex.slice(2)}zz`, 'characters'], ['solana', `${solana.slice(1)}0`, 'characters'],
  ];
  for (const [wallet, text, code] of cases) assert.deepEqual(readKey(wallet, text), { ok: false, code }, `${wallet}: ${code}`);
});

test('every mistake has a text in both languages, and so has every field that needs a guide', () => {
  for (const m of Object.values(MESSAGES)) {
    assert.deepEqual(Object.keys(m.key_errors).sort(), Object.keys(REASONS).sort());
    for (const key of ['SEPOLIA_PRIVATE_KEY_FILE', 'SOLANA_PRIVATE_KEY_FILE']) assert.ok(m.guides[key].steps.length >= 3);
  }
  assert.deepEqual(Object.keys(MESSAGES.tr).sort(), Object.keys(MESSAGES.en).sort());
});
