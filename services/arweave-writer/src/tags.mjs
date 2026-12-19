// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The Arweave tags of our data items (docs/decisions.md, "Faz 8", "Etiketler ve Kind değerleri").
//
// Tags are how a reader FINDS an item (GraphQL filters on owner + tag values); they are not trusted for
// anything else: the content is checked against digests, ML-DSA signatures and proofs. So they carry only
// what is needed to find an item, and nothing that would leak more than the item itself already does:
// no time, no sequence number, no address.
//
//   App-Name   = zk-pqc-voting
//   Format     = zk-pqc-voting-item/v1
//   Election-Id= <56 hex>
//   Kind       = manifest | eligibility-tree | preparation-end | voting-tree | ballot-proof | ballot-list |
//                layer-proof | aggregate-proof
//   Proof-Id   = <N_e, 64 or 120 hex>         (ballot proofs only; 120 in a BabyBear⁸ election)
//   Layer      = <level>-<index>              (layer proofs only: the proof's place in the aggregation)
//   Type       = index | chunk
//   Sha256     = <hex>                        (index: of the whole item; chunk: of the chunk)
//   Chunk-Index, Chunk-Count                  (chunks only)
//
// Names and values come from the fixture shared with crates/api, so the Rust reader filters on the same.

import { SHARED, hasLayer, hasProofId } from './format.mjs';

const T = SHARED.tags;

/** The tags every item of a logical item shares. */
function common({ kind, electionId, proofId, layer }) {
  const tags = [
    { name: T.appName, value: SHARED.appName },
    { name: T.format, value: SHARED.format },
    { name: T.electionId, value: electionId },
    { name: T.kind, value: kind },
  ];
  if (hasProofId(kind)) tags.push({ name: T.proofId, value: proofId });
  if (hasLayer(kind)) tags.push({ name: T.layer, value: layer });
  return tags;
}

/** Tags of the index data item. `sha256` is the whole item's digest. */
export function indexTags({ kind, electionId, proofId, layer, sha256 }) {
  return [
    ...common({ kind, electionId, proofId, layer }),
    { name: T.type, value: SHARED.types.index },
    { name: T.sha256, value: sha256 },
    { name: 'Content-Type', value: 'application/json' },
  ];
}

/** Tags of chunk `index` of `count`. `sha256` is the chunk's own digest. */
export function chunkTags({ kind, electionId, proofId, layer, index, count, sha256 }) {
  return [
    ...common({ kind, electionId, proofId, layer }),
    { name: T.type, value: SHARED.types.chunk },
    { name: T.chunkIndex, value: String(index) },
    { name: T.chunkCount, value: String(count) },
    { name: T.sha256, value: sha256 },
    { name: 'Content-Type', value: 'application/octet-stream' },
  ];
}

/**
 * The GraphQL tag filter that finds the index of one logical item: same app, format, election, kind,
 * proof id or layer, and whole-item digest. Used to avoid uploading an item a second time.
 */
export function indexFilter({ kind, electionId, proofId, layer, sha256 }) {
  return indexTags({ kind, electionId, proofId, layer, sha256 })
    .filter((t) => t.name !== 'Content-Type')
    .map((t) => ({ name: t.name, values: [t.value] }));
}
