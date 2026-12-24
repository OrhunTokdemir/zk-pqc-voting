// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Where signed data items go. Two transports with the same small interface:
//
//   has(id)        → is a data item with this id already there?
//   send(item, on) → upload one signed data item (items.mjs) and make sure that it is there. Returns `{ id, bytes, winc }`:
//                    the id it is stored under, the bytes sent for it, and the credits charged (a BigInt; 0n = free).
//                    `on.before(size)` is called before every upload, `on.trouble({ kind, waitMs, again })` after one that
//                    was not answered (`no_answer`) or was confirmed but not stored (`not_stored`)
//   fetch(id)      → the item's data, for reading back
//   balance(addr)  → Turbo credits of the publisher (winc), or null where there are none (ArLocal)
//
// ArLocal (local profile): each data item goes in its own ANS-104 bundle, posted as a layer-1 transaction
// signed by a throwaway Arweave key generated in memory and paid with minted test AR; then a block is
// mined. ArLocal unbundles it and serves the item by id and through GraphQL (owner = b64url(SHA-256(public
// key)), as on ar.io gateways). ArLocal does not check the signatures of bundled items: a known limit of the
// local tool; the content is checked against digests and ML-DSA signatures anyway.
//
// Turbo (turbo-dev, arweave-mainnet): the pre-signed item is posted as is (`uploadSignedDataItem`); Turbo
// bundles it onto Arweave (mainnet) or keeps it about three days (dev). The writer never holds a funded
// Arweave key and never buys credits.
//
// What turbo-dev does now and then (measured on 2026-12-24 with curl too: docs/decisions.md, "turbo-dev'in cevapsız
// yüklemeleri"), and what follows from it:
// - It takes an upload and never answers, mostly the first one or two after a quiet moment; the next one goes through. So
//   an upload is given up soon and its content sent again AT ONCE: whoever waits first is quiet again.
// - While it still holds an unanswered copy, it signs a receipt for a second copy with the same id and stores neither. So
//   the content goes out under a new id, and only an item that Turbo then shows counts as uploaded.

import { Readable } from 'node:stream';
import Arweave from 'arweave';
import { Bundle, DataItem, longTo32ByteArray } from '@dha-team/arbundles';
import { TurboFactory } from '@ardrive/turbo-sdk';
import { creditOf } from './funding.mjs';
import { httpError, question, retry, sleep, timedOut } from './retry.mjs';

/**
 * Longest wait for turbo-dev's answer to an upload, ms, one entry per try. An answer normally takes less than a second; the
 * later tries leave time for a slow line.
 */
const UPLOAD_WAITS = [8_000, 8_000, 16_000, 30_000, 30_000, 30_000];
/** The pauses before each look whether turbo-dev has an item that it confirmed, ms. It normally shows it at once. */
const LOOKS = [0, 1_000, 3_000];

/** turbo-dev did not take an item, whatever its id: `no_answer` or `not_stored`, the fixed word for `jobs.last_error`. */
export class UndeliveredError extends Error {
  name = 'UndeliveredError';

  constructor(kind) {
    super(`turbo: ${kind}`);
    this.kind = kind;
  }
}

const ITEM_ID = /^[A-Za-z0-9_-]{43}$/;
const checkId = (id) => {
  if (!ITEM_ID.test(id)) throw new Error('not a data item id');
  return id;
};

/** POSTs a GraphQL query; returns `data` or throws. */
async function graphql(gateway, query, variables) {
  const res = await fetch(`${gateway}/graphql`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ query, variables }),
  });
  if (!res.ok) throw httpError('graphql', res);
  const body = await res.json();
  if (body.errors?.length) throw new Error('graphql: query refused');
  return body.data;
}

/** GETs a data item's bytes from a gateway. */
async function fetchData(gateway, id, stats) {
  return retry(async () => {
    const res = await fetch(`${gateway}/${checkId(id)}`);
    if (!res.ok) throw httpError('download', res);
    return Buffer.from(await res.arrayBuffer());
  }, stats);
}

/**
 * An ANS-104 bundle of already-signed data items (arbundles' `bundleAndSignData` would sign them again):
 * the item count, then each item's size and id (32 bytes each), then the items themselves. Each item's
 * signature is verified first, and its id must be the one we expect.
 */
export async function bundleOf(items) {
  const headers = [];
  for (const { id, raw } of items) {
    const item = new DataItem(Buffer.from(raw));
    if (!(await DataItem.verify(Buffer.from(raw))) || item.id !== id) throw new Error('data item id mismatch');
    headers.push(Buffer.from(longTo32ByteArray(raw.length)), Buffer.from(item.rawId));
  }
  return new Bundle(Buffer.concat([Buffer.from(longTo32ByteArray(items.length)), ...headers, ...items.map((i) => Buffer.from(i.raw))]));
}

/**
 * The ArLocal transport.
 * @param {{upload:string, gateway:string}} endpoints loopback URLs (config.mjs checks them)
 */
export async function arlocalTransport(endpoints, stats = {}) {
  const url = new URL(endpoints.upload);
  const arweave = Arweave.init({ host: url.hostname, port: Number(url.port), protocol: url.protocol.replace(':', '') });
  // A throwaway layer-1 key: it only pays ArLocal's fee in minted test AR, signs nothing of ours.
  const jwk = await arweave.wallets.generate();
  const payer = await arweave.wallets.jwkToAddress(jwk);
  const mint = async () => {
    const res = await fetch(`${endpoints.upload}/mint/${payer}/1000000000000000`);
    if (!res.ok) throw httpError('arlocal mint', res);
  };
  await retry(mint, stats);
  return {
    name: 'arlocal',
    async has(id) {
      const data = await retry(() => graphql(endpoints.gateway, 'query($ids:[ID!]){transactions(ids:$ids){edges{node{id}}}}', { ids: [checkId(id)] }), stats);
      return data.transactions.edges.length > 0;
    },
    async send({ id, raw }, { before = () => {} } = {}) {
      before(raw.length);
      const bundle = await bundleOf([{ id, raw }]);
      await retry(async () => {
        const tx = await bundle.toTransaction({}, arweave, jwk);
        await arweave.transactions.sign(tx, jwk);
        const res = await arweave.transactions.post(tx);
        if (res.status === 410 || res.status === 402) {
          await mint(); // out of test AR
          throw Object.assign(new Error('arlocal: balance'), { status: 503 });
        }
        if (res.status !== 200 && res.status !== 208) throw Object.assign(new Error(`arlocal post: HTTP ${res.status}`), { status: res.status });
        const mined = await fetch(`${endpoints.upload}/mine`);
        if (!mined.ok) throw httpError('arlocal mine', mined);
      }, stats);
      return { id, bytes: raw.length, winc: 0n };
    },
    fetch: (id) => fetchData(endpoints.gateway, id, stats),
    async balance() {
      return null;
    },
  };
}

/**
 * The Turbo transport (turbo-dev or arweave-mainnet).
 *
 * On arweave-mainnet (`permanent`) none of the above happens: no upload is cut off, nothing goes out under a second id (what
 * is stored there stays, and uses up the free allowance), and Turbo's signed receipt counts, as it is not known how soon its
 * status answer there shows a new item. The check at the end of a run reads everything back.
 * @param {{upload:string, payment:string, gateway:string, permanent?:boolean}} endpoints fixed per profile (config.mjs)
 */
export function turboTransport(endpoints, stats = {}, { waits = UPLOAD_WAITS, looks = LOOKS } = {}) {
  const turbo = TurboFactory.unauthenticated({
    token: 'solana',
    uploadServiceConfig: { url: endpoints.upload },
    paymentServiceConfig: { url: endpoints.payment },
  });

  // On mainnet a question is not cut off either.
  const patience = endpoints.permanent ? { waitMs: null } : {};

  // Turbo's receipt status: 200 for an item it has received (pending, confirmed or finalized), 404 when it does not know
  // the id.
  const has = async (id) => {
    const res = await question(`${endpoints.upload}/tx/${checkId(id)}/status`, 'turbo status', { stats, ...patience });
    if (res.ok || res.status === 404) return res.ok;
    throw new Error(`turbo status: HTTP ${res.status}`);
  };

  /** One upload; returns the credits charged. Throws `no_answer` when none came within `waitMs`. */
  const upload = ({ id, raw }, waitMs) => {
    // The SDK sends the item as a stream and does not retry a streamed request, so failures that pass (busy, throttled,
    // reset) are retried here with a fresh stream. Before a retry the writer asks whether Turbo got the item after all
    // (the answer may have been lost): then it is not sent twice.
    let attempt = 0;
    return retry(async () => {
      attempt += 1;
      if (attempt > 1 && (await has(id))) return 0n;
      const res = await turbo.uploadSignedDataItem({
        dataItemStreamFactory: () => Readable.from([raw]),
        dataItemSizeFactory: () => raw.length,
        signal: waitMs === undefined ? undefined : AbortSignal.timeout(waitMs),
      }).catch((e) => {
        throw timedOut(e) ? new UndeliveredError('no_answer') : e;
      });
      if (res?.id !== id) throw new Error('data item id mismatch');
      const winc = String(res.winc ?? '0');
      if (!/^\d+$/.test(winc)) throw new Error('turbo: unreadable charge');
      return BigInt(winc);
    }, stats);
  };

  /** Whether an item that Turbo just confirmed is really there. */
  const arrived = async (id) => {
    if (endpoints.permanent) return true;
    for (const pause of looks) {
      if (pause) await sleep(pause);
      if (await has(id)) return true;
    }
    return false;
  };

  return {
    name: 'turbo',
    has,
    async send(item, { before = () => {}, trouble = () => {} } = {}) {
      let d = item;
      let bytes = 0;
      let winc = 0n;
      for (let n = 0; ; n += 1) {
        before(d.raw.length);
        bytes += d.raw.length;
        const waitMs = endpoints.permanent ? undefined : waits[n];
        let kind = 'not_stored';
        try {
          winc += await upload(d, waitMs);
          if (await arrived(d.id)) return { id: d.id, bytes, winc };
        } catch (e) {
          if (!(e instanceof UndeliveredError)) throw e;
          kind = e.kind;
        }
        const again = n + 1 < waits.length;
        trouble({ kind, waitMs, again });
        if (!again) throw new UndeliveredError(kind);
        d = await item.again();
      }
    },
    fetch: (id) => fetchData(endpoints.gateway, id, stats),
    async balance(address) {
      // The SDK waits a minute for each answer; on turbo-dev the first one often does not come (retry.mjs).
      if (!endpoints.permanent) return creditOf(endpoints.payment, address, { stats });
      const b = await turbo.getBalance(address);
      return BigInt(String(b?.winc ?? '0'));
    },
  };
}

/** The transport for a resolved endpoint set (config.mjs `endpoints`). */
export async function transportFor(endpoints, stats = {}) {
  return endpoints.local ? arlocalTransport(endpoints, stats) : turboTransport(endpoints, stats);
}
