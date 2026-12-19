// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The item format (docs/decisions.md, "Faz 8", "Öğe biçimi"): every logical item (a ballot proof, a tree,
// the manifest, ...) is published as
//
//   - one or more CHUNK data items, each holding at most MAX_CHUNK_BYTES of the item's bytes, in order, and
//   - one INDEX data item: a small JSON document that lists the chunk ids, their sizes and SHA-256 digests,
//     and the size and SHA-256 of the whole item.
//
// A reader finds the index by its tags, downloads the chunks it names, checks every digest and joins them.
// The index is written even for a one-chunk item, so every item is read the same way. No compression: STARK
// proofs barely compress (~5 %), and a reader then needs no decompressor.
//
// The Rust side (crates/api/src/publication.rs, `ItemIndex`) parses the same JSON with the same field names
// in the same order and refuses unknown fields; the shared fixture crates/api/fixtures/publication.json pins
// the constants for both.

import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

/** The fixture shared with crates/api: tag names, kinds, the format name and the chunk limit. */
export const SHARED = JSON.parse(
  readFileSync(fileURLToPath(new URL('../../../crates/api/fixtures/publication.json', import.meta.url)), 'utf8'),
);

/** Format name written into every index and the `Format` tag. */
export const ITEM_FORMAT = SHARED.format;
/** Largest chunk, in bytes. Kept under Turbo's 100 KiB free item size with room for the item headers. */
export const MAX_CHUNK_BYTES = SHARED.maxChunkBytes;
/** The logical item kinds, as stored in `arweave_items.kind` and written into the `Kind` tag. */
export const KINDS = Object.freeze([...SHARED.kinds]);

/** Lowercase hex SHA-256 of a byte buffer. */
export const sha256Hex = (buf) => createHash('sha256').update(buf).digest('hex');

/** True for the kinds whose index and tags carry a `Proof-Id` (the ballot's N_e). */
export const hasProofId = (kind) => kind === 'ballot-proof';

/** True for the kind whose index and tags carry a `Layer` (the proof's place in the aggregation). */
export const hasLayer = (kind) => kind === 'layer-proof';

/** `<level>-<index>` without leading zeros, as `LayerId` in Rust writes it. */
const LAYER = /^(0|[1-9]\d{0,2})-(0|[1-9]\d{0,9})$/;

/**
 * Splits `bytes` into chunks of exactly MAX_CHUNK_BYTES, the last one shorter: chunk i is
 * bytes[i*max, (i+1)*max). The Rust check (`ItemIndex::check`) expects exactly ceil(size / max) chunks.
 * Returns views into `bytes`, not copies.
 */
export function split(bytes, max = MAX_CHUNK_BYTES) {
  if (!(bytes.length > 0)) throw new Error('an item is never empty');
  const chunks = [];
  for (let at = 0; at < bytes.length; at += max) chunks.push(bytes.subarray(at, Math.min(at + max, bytes.length)));
  return chunks;
}

/**
 * The index document for an item whose chunks have the data item ids `ids`.
 * Field order matters only for readability (JSON readers do not care), but it is the Rust struct's order.
 * @param {{kind:string, electionId:string, proofId?:string|null, layer?:string|null, bytes:Buffer, chunks:Buffer[], ids:string[]}} a
 */
export function buildIndex({ kind, electionId, proofId = null, layer = null, bytes, chunks, ids }) {
  if (!KINDS.includes(kind)) throw new Error('unknown item kind');
  if (hasProofId(kind) !== (proofId !== null)) throw new Error('a proof id belongs to ballot proofs only');
  if (hasLayer(kind) !== (layer !== null)) throw new Error('a layer belongs to layer proofs only');
  if (chunks.length !== ids.length) throw new Error('one id per chunk');
  const index = { format: ITEM_FORMAT, kind, election_id: electionId };
  if (proofId !== null) index.proof_id = proofId;
  if (layer !== null) index.layer = layer;
  index.size = bytes.length;
  index.sha256 = sha256Hex(bytes);
  index.chunks = chunks.map((c, i) => ({ id: ids[i], size: c.length, sha256: sha256Hex(c) }));
  return index;
}

/** The index as the bytes that are uploaded: compact JSON, UTF-8. */
export const indexBytes = (index) => Buffer.from(JSON.stringify(index), 'utf8');

const HEX64 = /^[0-9a-f]{64}$/;
/** A ballot's N_e: 64 hex characters (BabyBear⁴ profile) or 120 (BabyBear⁸, docs/decisions.md "Faz 11b"). */
const NULLIFIER_HEX = /^(?:[0-9a-f]{64}|[0-9a-f]{120})$/;
const HEX56 = /^[0-9a-f]{56}$/;
const ITEM_ID = /^[A-Za-z0-9_-]{43}$/;

/**
 * The same consistency check as `ItemIndex::check` in Rust: known format and kind, a proof id exactly for
 * ballot proofs and a layer exactly for layer proofs, well-formed digests and ids, at least one chunk, no chunk empty or over the limit, the
 * sizes add up, and exactly ceil(size / max) chunks. Throws on the first problem; the message names the
 * field, never a value.
 */
export function checkIndex(index) {
  const fail = (what) => { throw new Error(`index: ${what}`); };
  const keys = Object.keys(index ?? {});
  const allowed = ['format', 'kind', 'election_id', 'proof_id', 'layer', 'size', 'sha256', 'chunks'];
  if (keys.some((k) => !allowed.includes(k))) fail('unknown field');
  if (index.format !== ITEM_FORMAT) fail('format');
  if (!KINDS.includes(index.kind)) fail('kind');
  if (typeof index.election_id !== 'string' || !HEX56.test(index.election_id)) fail('election_id');
  if (hasProofId(index.kind) !== (index.proof_id !== undefined)) fail('proof_id presence');
  if (index.proof_id !== undefined && !NULLIFIER_HEX.test(index.proof_id)) fail('proof_id');
  if (hasLayer(index.kind) !== (index.layer !== undefined)) fail('layer presence');
  if (index.layer !== undefined && !(typeof index.layer === 'string' && LAYER.test(index.layer))) fail('layer');
  if (!Number.isSafeInteger(index.size) || index.size < 1) fail('size');
  if (typeof index.sha256 !== 'string' || !HEX64.test(index.sha256)) fail('sha256');
  if (!Array.isArray(index.chunks) || index.chunks.length !== Math.ceil(index.size / MAX_CHUNK_BYTES)) fail('chunk count');
  let total = 0;
  for (const c of index.chunks) {
    if (Object.keys(c).some((k) => !['id', 'size', 'sha256'].includes(k))) fail('unknown chunk field');
    if (typeof c.id !== 'string' || !ITEM_ID.test(c.id)) fail('chunk id');
    if (!Number.isSafeInteger(c.size) || c.size < 1 || c.size > MAX_CHUNK_BYTES) fail('chunk size');
    if (typeof c.sha256 !== 'string' || !HEX64.test(c.sha256)) fail('chunk sha256');
    total += c.size;
  }
  if (total !== index.size) fail('sizes do not add up');
  return index;
}

/**
 * Rebuilds an item from its index and the downloaded chunk bytes (in index order): every chunk digest, the
 * total size and the whole item's digest must match. Throws otherwise; returns the item's bytes.
 */
export function reassemble(index, chunkBufs) {
  checkIndex(index);
  if (chunkBufs.length !== index.chunks.length) throw new Error('reassemble: chunk count');
  chunkBufs.forEach((b, i) => {
    const c = index.chunks[i];
    if (b.length !== c.size || sha256Hex(b) !== c.sha256) throw new Error(`reassemble: chunk ${i} does not match its digest`);
  });
  const whole = Buffer.concat(chunkBufs);
  if (whole.length !== index.size || sha256Hex(whole) !== index.sha256) throw new Error('reassemble: item does not match its digest');
  return whole;
}
