// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Turning one logical item into signed ANS-104 data items: its chunks, then its index (format.mjs).
//
// Every data item is signed once, here, before anything is sent, with no anchor and no target. Ed25519
// signatures are deterministic, and a data item's id is the SHA-256 of its signature, so the same bytes and
// tags always give the same ids. That is what makes uploads safe to repeat: before sending, the writer asks
// whether an id is already there (upload.mjs), and a chunk uploaded before a crash is not sent again.

import { createData } from '@dha-team/arbundles';
import { buildIndex, indexBytes, sha256Hex, split } from './format.mjs';
import { chunkTags, indexTags } from './tags.mjs';

/** Signs one data item; returns `{ id, raw }` (raw = the whole signed item, what is uploaded). */
async function signed(data, tags, signer) {
  const item = createData(data, signer, { tags });
  await item.sign(signer);
  return { id: item.id, raw: item.getRaw() };
}

/**
 * The signed data items of a logical item, in upload order (chunks first, the index last: a reader that
 * finds the index can always fetch its chunks).
 * @param {{kind:string, electionId:string, proofId?:string|null, layer?:string|null, bytes:Buffer}} item
 * @param {{signer:object}} publisher
 * @returns {Promise<{chunks:{id:string,raw:Buffer}[], index:{id:string,raw:Buffer}, document:object}>}
 */
export async function signItem({ kind, electionId, proofId, layer, bytes }, publisher) {
  const parts = split(bytes);
  const chunks = [];
  for (const [i, part] of parts.entries()) {
    const tags = chunkTags({ kind, electionId, proofId, layer, index: i, count: parts.length, sha256: sha256Hex(part) });
    chunks.push(await signed(part, tags, publisher.signer));
  }
  const document = buildIndex({ kind, electionId, proofId, layer, bytes, chunks: parts, ids: chunks.map((c) => c.id) });
  const tags = indexTags({ kind, electionId, proofId, layer, sha256: document.sha256 });
  const index = await signed(indexBytes(document), tags, publisher.signer);
  return { chunks, index, document };
}
