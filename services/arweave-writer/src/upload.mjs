// SPDX-License-Identifier: MIT OR Apache-2.0
//
// One `arweave_upload` job: publish one `arweave_items` row (docs/database.md).
//
// The bytes were prepared by the Rust services (the voting server, the aggregator), which wrote them into
// `arweave_items` and queued the job in the same transaction. Here they are only checked, split, signed and
// uploaded; then the data item ids are recorded, in the job's transaction:
//
//   1. Load the row. Already has its ids → done (a repeat of a finished job changes nothing).
//   2. Refuse when the election's manifest names another Arweave profile or another publisher than this
//      writer's: items signed by another key would never be found by readers.
//   3. Check the payload against its stored SHA-256.
//   4. Sign the chunks and the index (items.mjs). The ids are deterministic, so for each data item the writer
//      first asks whether it is already there (an earlier attempt may have crashed after sending it) and
//      sends only the missing ones: chunks first, the index last. With a byte limit (free uploads only), all of them
//      must fit it before the first one is sent. A chunk that turbo-dev only took under another id (transport.mjs) is
//      named by that id in the index.
//   5. Record `index_id` and `chunk_ids`, and the bytes and credits sent; for a ballot proof, the ballot
//      becomes `stored`. COMMIT.
//
// The payload is kept after upload: the devtool compares what it reads back from Arweave with it, and turbo-dev
// drops data after about three days.

import { sha256Hex } from './format.mjs';
import { signItem } from './items.mjs';
import { classifyError } from './retry.mjs';
import { UndeliveredError } from './transport.mjs';

/** The job kind this writer takes. */
export const UPLOAD_KIND = 'arweave_upload';

/** Turbo refused an upload that is not free and that the wallet has no credits for (HTTP 402). */
export const PAYMENT_REQUIRED = 'payment_required';

/** A handled failure: `kind` is the fixed word stored in `jobs.last_error`. */
export class JobError extends Error {
  constructor(kind) {
    super(kind);
    this.kind = kind;
  }
}

/** The error kind for an unexpected error during upload (network, gateway, bug). Never its message. */
export function errorKindOf(e) {
  if (e instanceof JobError || e instanceof UndeliveredError) return e.kind;
  if (/data item id mismatch/.test(String(e?.message))) return 'id_mismatch';
  if (e?.status === 402) return PAYMENT_REQUIRED;
  const { throttled, transient } = classifyError(e);
  if (throttled) return 'throttled';
  if (transient) return 'upload_unavailable';
  return 'upload_failed';
}

const ITEM_QUERY = `
  SELECT a.kind, encode(a.election_id, 'hex') AS election_id, encode(a.proof_id, 'hex') AS proof_id,
         a.layer, a.payload, encode(a.sha256, 'hex') AS sha256, a.index_id,
         e.arweave_profile, e.arweave_publisher
    FROM arweave_items a JOIN elections e ON e.election_id = a.election_id
   WHERE a.id = $1
     FOR UPDATE OF a`;

/**
 * Handles one upload job inside its transaction (the caller completes or retries it).
 * @param {import('./queue.mjs').Job} job
 * @param {{profile:string, publisher:{signer:object,address:string}, transport:object, byteLimit?:import('./funding.mjs').ByteLimit,
 *   onTrouble?:(what:{kind:string, waitMs?:number, again:boolean}) => void}} ctx `onTrouble`: an upload got lost and is sent again
 * @returns {Promise<{already:boolean, kind:string, items:number, sent:number, bytes:number, winc:bigint, indexId:string}>}
 */
export async function uploadJob(job, { profile, publisher, transport, byteLimit = null, onTrouble }) {
  const item = job.payload?.item;
  if (!Number.isSafeInteger(item) || item < 1) throw new JobError('bad_payload');
  const { rows } = await job.client.query(ITEM_QUERY, [item]);
  if (rows.length === 0) throw new JobError('item_missing');
  const row = rows[0];
  if (row.index_id) return { already: true, kind: row.kind, items: 0, sent: 0, bytes: 0, winc: 0n, indexId: row.index_id };
  if (row.arweave_profile !== profile) throw new JobError('wrong_profile');
  if (row.arweave_publisher !== publisher.address) throw new JobError('wrong_publisher');
  if (!row.payload || sha256Hex(row.payload) !== row.sha256) throw new JobError('payload_digest');

  const signed = await signItem(
    { kind: row.kind, electionId: row.election_id, proofId: row.proof_id, layer: row.layer, bytes: row.payload },
    publisher,
  );
  const [index, ...chunks] = await Promise.all([signed.index, ...signed.chunks].map(async (item) => ({ item, there: await transport.has(item.id) })));
  const missing = [...chunks, index].filter((d) => !d.there).map((d) => d.item);
  byteLimit?.admit(missing.map((d) => d.raw.length)); // throws before anything of this item is sent
  let sent = 0;
  let bytes = 0;
  let winc = 0n;
  /** Uploads one data item and returns the id it has at Turbo. */
  const send = async (item) => {
    const r = await transport.send(item, { before: (size) => byteLimit?.take(size), trouble: onTrouble });
    sent += 1;
    bytes += r.bytes;
    winc += r.winc;
    return r.id;
  };
  const chunkIds = [];
  for (const { item, there } of chunks) chunkIds.push(there ? item.id : await send(item));
  const moved = chunkIds.some((id, i) => id !== chunks[i].item.id);
  const indexId = index.there && !moved ? index.item.id : await send(moved ? await signed.indexOf(chunkIds) : index.item);

  // What this upload cost goes on the item's row with its ids (migration 0009; docs/decisions.md,
  // "Harcamaların kaydı"): only the data items it sent count. winc is a BigInt and the column numeric: text.
  await job.client.query(
    'UPDATE arweave_items SET index_id = $2, chunk_ids = $3, uploaded_bytes = $4, credits_winc = $5::numeric WHERE id = $1',
    [item, indexId, chunkIds, bytes, winc.toString()],
  );
  if (row.kind === 'ballot-proof') {
    // The counted ballot's proof is public now. (Already `stored` on a repeat: nothing changes.)
    await job.client.query(
      "UPDATE ballots SET state = 'stored' WHERE election_id = decode($1, 'hex') AND nullifier = decode($2, 'hex') AND state = 'verified'",
      [row.election_id, row.proof_id],
    );
  }
  return { already: false, kind: row.kind, items: chunks.length + 1, sent, bytes, winc, indexId };
}
