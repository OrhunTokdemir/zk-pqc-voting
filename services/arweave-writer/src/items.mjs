// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Turning one logical item into signed ANS-104 data items: its chunks, then its index (format.mjs).
//
// Every data item is signed here before anything is sent, with no anchor and no target. Ed25519 signatures are
// deterministic, and a data item's id is the SHA-256 of its signature, so the same bytes and tags always give the
// same ids. That is what makes uploads safe to repeat: before sending, the writer asks whether an id is already
// there (upload.mjs), and a chunk uploaded before a crash is not sent again.
//
// One case needs another id: turbo-dev sometimes keeps an item without an answer, and must not be sent the same id again
// while it does (transport.mjs). `again()` signs the same content with a random ANS-104 anchor, a field that readers
// do not look at: they take the ids from the index and check the bytes against their digests.

import { randomBytes } from 'node:crypto';
import { createData } from '@dha-team/arbundles';
import { buildIndex, indexBytes, sha256Hex, split } from './format.mjs';
import { chunkTags, indexTags } from './tags.mjs';

/**
 * Signs one data item: `{ id, raw, again }`. `raw` is the whole signed item, what is uploaded; `again()` gives the same
 * content under a new id.
 */
async function signed(data, tags, signer, anchor) {
  const item = createData(data, signer, anchor ? { tags, anchor } : { tags });
  await item.sign(signer);
  // An anchor has exactly 32 bytes; as text, because the library takes it as a string.
  return { id: item.id, raw: item.getRaw(), again: () => signed(data, tags, signer, randomBytes(16).toString('hex')) };
}

/**
 * The signed data items of a logical item, in upload order (chunks first, the index last: a reader that
 * finds the index can always fetch its chunks).
 *
 * `index` names the chunks by the ids they have here; `indexOf(ids)` makes the index for chunks that were stored under
 * other ids.
 * @typedef {{id:string, raw:Buffer, again:() => Promise<SignedItem>}} SignedItem
 * @param {{kind:string, electionId:string, proofId?:string|null, layer?:string|null, bytes:Buffer}} item
 * @param {{signer:object}} publisher
 * @returns {Promise<{chunks:SignedItem[], index:SignedItem, document:object, indexOf:(ids:string[]) => Promise<SignedItem>}>}
 */
export async function signItem({ kind, electionId, proofId, layer, bytes }, publisher) {
  const parts = split(bytes);
  const chunks = [];
  for (const [i, part] of parts.entries()) {
    const tags = chunkTags({ kind, electionId, proofId, layer, index: i, count: parts.length, sha256: sha256Hex(part) });
    chunks.push(await signed(part, tags, publisher.signer));
  }
  const documentOf = (ids) => buildIndex({ kind, electionId, proofId, layer, bytes, chunks: parts, ids });
  const document = documentOf(chunks.map((c) => c.id));
  const tags = indexTags({ kind, electionId, proofId, layer, sha256: document.sha256 });
  const indexOf = (ids) => signed(indexBytes(documentOf(ids)), tags, publisher.signer);
  const index = await indexOf(chunks.map((c) => c.id));
  return { chunks, index, document, indexOf };
}
