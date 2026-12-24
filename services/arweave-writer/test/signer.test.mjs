// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The publisher key and the signed data items (offline): the Ed25519 public key matches the RFC 8032 test
// vector, a wallet secret key whose halves disagree is refused without echoing it, and the same item always
// gives the same data item ids (which is what makes a repeated upload a no-op), each a valid ANS-104 item of
// signature type 4 (Solana) carrying our tags.

import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { test } from 'node:test';
import bs58 from 'bs58';
import { DataItem } from '@dha-team/arbundles';
import { reassemble } from '../src/format.mjs';
import { signItem } from '../src/items.mjs';
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { readSecretFile } from '../src/config.mjs';
import { loadPublisher, publicKeyOfSeed, publisherFromSecretKey, publisherFromSeed } from '../src/signer.mjs';

// RFC 8032, section 7.1, TEST 1.
const RFC_SEED = Buffer.from('9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60', 'hex');
const RFC_PUBLIC = Buffer.from('d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a', 'hex');

test('the public key of a seed is the RFC 8032 one; the address is its base58', () => {
  assert.ok(publicKeyOfSeed(Buffer.from(RFC_SEED)).equals(RFC_PUBLIC));
  assert.equal(publisherFromSeed(Buffer.from(RFC_SEED)).address, bs58.encode(RFC_PUBLIC));
  assert.throws(() => publicKeyOfSeed(Buffer.alloc(31)));
});

test('a wallet secret key: seed ‖ public key; mismatched or malformed keys are refused without echoing them', () => {
  const good = bs58.encode(Buffer.concat([RFC_SEED, RFC_PUBLIC]));
  assert.equal(publisherFromSecretKey(good).address, bs58.encode(RFC_PUBLIC));
  const wrongHalf = bs58.encode(Buffer.concat([RFC_SEED, randomBytes(32)]));
  const short = bs58.encode(RFC_SEED);
  for (const [key, re] of [[wrongHalf, /does not match/], [short, /64-byte/], ['0OIl', /not base58/]]) {
    assert.throws(() => publisherFromSecretKey(key), (e) => re.test(e.message) && !e.message.includes(key.slice(0, 12)));
  }
});

// The turbo-dev key is a 0600 file named by SOLANA_PRIVATE_KEY_FILE (docs/decisions.md "Faz 13"); the RFC 8032
// test seed stands in for a real wallet. A key left on the old .env line is refused, never used.
test('turbo-dev: the key comes from its 0600 file; the old .env line is refused; messages carry no key', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'zkv-signer-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const good = bs58.encode(Buffer.concat([RFC_SEED, RFC_PUBLIC]));
  const file = join(dir, 'solana-key');
  writeFileSync(file, `${good}\n`, { mode: 0o600 });
  const config = (values) => {
    const map = new Map(Object.entries(values));
    return { profile: 'turbo-dev', secret: (k) => map.get(k) ?? '', secretFile: (k) => readSecretFile(map, k, dir) };
  };
  assert.equal(loadPublisher(config({ SOLANA_PRIVATE_KEY_FILE: file })).address, bs58.encode(RFC_PUBLIC));
  const refused = (values, re) => assert.throws(() => loadPublisher(config(values)), (e) => re.test(e.message) && !e.message.includes(good.slice(0, 12)));
  refused({}, /SOLANA_PRIVATE_KEY_FILE: not set/);
  refused({ SOLANA_PRIVATE_KEY: good, SOLANA_PRIVATE_KEY_FILE: file }, /make wallets-migrate/);
  chmodSync(file, 0o644);
  refused({ SOLANA_PRIVATE_KEY_FILE: file }, /chmod 600/);
});

test('signed items: deterministic ids, valid ANS-104 Solana items, chunks before the index, readable back', async () => {
  const publisher = publisherFromSeed(randomBytes(32));
  const item = { kind: 'ballot-proof', electionId: '02'.repeat(28), proofId: '0b'.repeat(32), bytes: randomBytes(210_000) };
  const a = await signItem(item, publisher);
  const b = await signItem(item, publisher);
  assert.deepEqual([...a.chunks.map((c) => c.id), a.index.id], [...b.chunks.map((c) => c.id), b.index.id]);
  assert.equal(a.chunks.length, 3);

  for (const d of [...a.chunks, a.index]) {
    assert.ok(await DataItem.verify(d.raw), 'signature verifies');
    const parsed = new DataItem(d.raw);
    assert.equal(parsed.id, d.id);
    assert.equal(parsed.signatureType, 4);
    assert.ok(Buffer.from(parsed.rawOwner).equals(bs58.decode(publisher.address)), 'owner is the publisher key');
    assert.equal(parsed.anchor, '', 'no anchor: the id depends on content and key only');
  }
  // The index names the chunk ids; the chunks rebuild the item.
  const index = JSON.parse(Buffer.from(new DataItem(a.index.raw).rawData).toString('utf8'));
  assert.deepEqual(index.chunks.map((c) => c.id), a.chunks.map((c) => c.id));
  const chunkData = a.chunks.map((c) => Buffer.from(new DataItem(c.raw).rawData));
  assert.ok(reassemble(index, chunkData).equals(item.bytes));

  // Another key or other bytes: other ids.
  const other = await signItem(item, publisherFromSeed(randomBytes(32)));
  assert.notEqual(other.index.id, a.index.id);
  const changed = await signItem({ ...item, bytes: Buffer.concat([item.bytes.subarray(0, -1), Buffer.from([item.bytes.at(-1) ^ 1])]) }, publisher);
  assert.notEqual(changed.index.id, a.index.id);
  assert.equal(changed.chunks[0].id, a.chunks[0].id, 'an unchanged chunk keeps its id');

  // The same content under a new id, for an id that turbo-dev may still hold: only the anchor differs.
  const first = new DataItem(a.chunks[0].raw);
  const again = await a.chunks[0].again();
  const twice = await again.again();
  assert.equal(new Set([a.chunks[0].id, again.id, twice.id]).size, 3);
  const second = new DataItem(again.raw);
  assert.ok(await DataItem.verify(again.raw), 'signature verifies');
  assert.deepEqual([second.id, second.rawData.equals(first.rawData), second.tags, second.owner], [again.id, true, first.tags, first.owner]);
  const moved = await a.indexOf([again.id, ...a.chunks.slice(1).map((c) => c.id)]);
  const named = JSON.parse(Buffer.from(new DataItem(moved.raw).rawData).toString('utf8'));
  assert.deepEqual(named, { ...index, chunks: index.chunks.map((c, i) => (i === 0 ? { ...c, id: again.id } : c)) });
});
