// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The item format and its tags (offline): chunks, the index document, reassembly with every digest checked,
// and the tags readers filter on. The constants come from the fixture shared with crates/api, so the Rust
// reader and this writer cannot drift apart.

import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { test } from 'node:test';
import { ITEM_FORMAT, KINDS, MAX_CHUNK_BYTES, SHARED, buildIndex, checkIndex, indexBytes, reassemble, sha256Hex, split } from '../src/format.mjs';
import { chunkTags, indexFilter, indexTags } from '../src/tags.mjs';

const ELECTION = '01'.repeat(28);
const NE = '0a'.repeat(32);
const fakeIds = (n) => Array.from({ length: n }, (_, i) => String.fromCharCode(65 + i).repeat(43));

test('the shared fixture: constants and the example index pass the same check as in Rust', () => {
  assert.equal(ITEM_FORMAT, 'zk-pqc-voting-item/v1');
  assert.equal(MAX_CHUNK_BYTES, 100_000);
  assert.deepEqual(KINDS, ['manifest', 'eligibility-tree', 'preparation-end', 'voting-tree', 'ballot-proof', 'ballot-list', 'layer-proof', 'aggregate-proof']);
  assert.doesNotThrow(() => checkIndex(structuredClone(SHARED.exampleIndex)));
});

test('split: ceil(size / 100 000) chunks, all full but the last; an empty item is refused', () => {
  assert.throws(() => split(Buffer.alloc(0)));
  assert.deepEqual(split(Buffer.alloc(1)).map((c) => c.length), [1]);
  assert.deepEqual(split(Buffer.alloc(MAX_CHUNK_BYTES)).map((c) => c.length), [MAX_CHUNK_BYTES]);
  assert.deepEqual(split(Buffer.alloc(MAX_CHUNK_BYTES + 1)).map((c) => c.length), [MAX_CHUNK_BYTES, 1]);
  assert.deepEqual(split(Buffer.alloc(250_000)).map((c) => c.length), [100_000, 100_000, 50_000]);
});

test('index: built from the chunks, checked, and every chunk and the whole item are digest-checked on reassembly', () => {
  const bytes = randomBytes(250_000);
  const chunks = split(bytes);
  const index = buildIndex({ kind: 'ballot-proof', electionId: ELECTION, proofId: NE, bytes, chunks, ids: fakeIds(3) });
  assert.deepEqual(Object.keys(index), ['format', 'kind', 'election_id', 'proof_id', 'size', 'sha256', 'chunks']);
  assert.equal(index.sha256, sha256Hex(bytes));
  // What is uploaded parses back to the same document.
  assert.deepEqual(JSON.parse(indexBytes(index).toString('utf8')), index);
  assert.ok(reassemble(index, chunks.map((c) => Buffer.from(c))).equals(bytes));

  // A bit flipped in any chunk, chunks swapped, one missing: refused.
  const flipped = chunks.map((c) => Buffer.from(c));
  flipped[1][12345] ^= 0x01;
  assert.throws(() => reassemble(index, flipped), /chunk 1/);
  assert.throws(() => reassemble(index, [chunks[1], chunks[0], chunks[2]]), /chunk 0/);
  assert.throws(() => reassemble(index, chunks.slice(0, 2)), /chunk count/);
  // An index whose whole-item digest was changed.
  assert.throws(() => reassemble({ ...index, sha256: sha256Hex(Buffer.from('x')) }, chunks), /item does not match/);
});

test('index: a proof id exactly for ballot proofs, a layer exactly for layer proofs; unknown fields, bad sizes and ids refused', () => {
  const bytes = Buffer.from('manifest bytes');
  const chunks = split(bytes);
  assert.throws(() => buildIndex({ kind: 'manifest', electionId: ELECTION, proofId: NE, bytes, chunks, ids: fakeIds(1) }));
  assert.throws(() => buildIndex({ kind: 'ballot-proof', electionId: ELECTION, proofId: null, bytes, chunks, ids: fakeIds(1) }));
  assert.throws(() => buildIndex({ kind: 'unknown', electionId: ELECTION, proofId: null, bytes, chunks, ids: fakeIds(1) }));
  const good = buildIndex({ kind: 'manifest', electionId: ELECTION, proofId: null, bytes, chunks, ids: fakeIds(1) });
  assert.equal(good.proof_id, undefined);
  assert.doesNotThrow(() => checkIndex(good));
  const bad = [
    { ...good, extra: 1 },
    { ...good, format: 'other/v1' },
    { ...good, proof_id: NE },
    { ...good, layer: '0-0' },
    { ...good, election_id: 'AB'.repeat(28) },
    { ...good, size: good.size + 1 },
    { ...good, chunks: [{ ...good.chunks[0], id: 'short' }] },
    { ...good, chunks: [{ ...good.chunks[0], size: 0 }] },
    { ...good, chunks: [...good.chunks, good.chunks[0]] },
  ];
  for (const b of bad) assert.throws(() => checkIndex(b));

  // A ballot proof's N_e: 64 hex characters, or 120 in a BabyBear⁸ election; nothing else.
  const ballot = buildIndex({ kind: 'ballot-proof', electionId: ELECTION, proofId: NE, bytes, chunks, ids: fakeIds(1) });
  assert.doesNotThrow(() => checkIndex(ballot));
  assert.doesNotThrow(() => checkIndex({ ...ballot, proof_id: '0b'.repeat(60) }));
  for (const id of ['0b'.repeat(40), '0b'.repeat(61), 'AB'.repeat(60), '']) {
    assert.throws(() => checkIndex({ ...ballot, proof_id: id }), id);
  }

  const layer = buildIndex({ kind: 'layer-proof', electionId: ELECTION, layer: '3-12', bytes, chunks, ids: fakeIds(1) });
  assert.deepEqual(Object.keys(layer), ['format', 'kind', 'election_id', 'layer', 'size', 'sha256', 'chunks']);
  assert.doesNotThrow(() => checkIndex(layer));
  for (const place of [undefined, '', '3', '03-12', '3-012', '3-12-1', '-1-2', 3]) {
    assert.throws(() => checkIndex({ ...layer, layer: place }), `${place}`);
  }
  assert.throws(() => buildIndex({ kind: 'layer-proof', electionId: ELECTION, bytes, chunks, ids: fakeIds(1) }));
  assert.throws(() => buildIndex({ kind: 'aggregate-proof', electionId: ELECTION, layer: '0-0', bytes, chunks, ids: fakeIds(1) }));
});

test('tags: the shared names, a Proof-Id only on ballot proofs, a Layer only on layer proofs, nothing that tells time or order', () => {
  const t = SHARED.tags;
  const idx = indexTags({ kind: 'ballot-proof', electionId: ELECTION, proofId: NE, sha256: 'f'.repeat(64) });
  const chunk = chunkTags({ kind: 'ballot-proof', electionId: ELECTION, proofId: NE, index: 1, count: 3, sha256: 'e'.repeat(64) });
  const get = (tags, name) => tags.filter((x) => x.name === name).map((x) => x.value);
  for (const tags of [idx, chunk]) {
    assert.deepEqual(get(tags, t.appName), ['zk-pqc-voting']);
    assert.deepEqual(get(tags, t.format), [ITEM_FORMAT]);
    assert.deepEqual(get(tags, t.electionId), [ELECTION]);
    assert.deepEqual(get(tags, t.kind), ['ballot-proof']);
    assert.deepEqual(get(tags, t.proofId), [NE]);
    const names = tags.map((x) => x.name.toLowerCase());
    for (const banned of ['time', 'date', 'timestamp', 'seq', 'unix-time', 'ip']) assert.ok(!names.includes(banned), banned);
  }
  assert.deepEqual(get(idx, t.type), ['index']);
  assert.deepEqual(get(chunk, t.type), ['chunk']);
  assert.deepEqual(get(chunk, t.chunkIndex), ['1']);
  assert.deepEqual(get(chunk, t.chunkCount), ['3']);
  const manifest = indexTags({ kind: 'manifest', electionId: ELECTION, proofId: null, sha256: 'f'.repeat(64) });
  assert.deepEqual(get(manifest, t.proofId), []);
  assert.deepEqual(get(idx, t.layer), []);
  const layer = indexTags({ kind: 'layer-proof', electionId: ELECTION, layer: '1-0', sha256: 'f'.repeat(64) });
  assert.deepEqual([get(layer, t.layer), get(layer, t.proofId)], [['1-0'], []]);
  // The filter that finds an index has the same values (and no Content-Type).
  assert.deepEqual(
    indexFilter({ kind: 'ballot-proof', electionId: ELECTION, proofId: NE, sha256: 'f'.repeat(64) }).map((f) => f.name),
    [t.appName, t.format, t.electionId, t.kind, t.proofId, t.type, t.sha256],
  );
});
