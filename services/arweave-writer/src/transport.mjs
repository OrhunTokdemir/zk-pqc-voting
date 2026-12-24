// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Where signed data items go. Two transports with the same small interface:
//
//   has(id)        → is a data item with this id already there?
//   send({id,raw}) → upload one signed data item; returns the credits charged (winc, a BigInt; 0n = free)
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

import { Readable } from 'node:stream';
import Arweave from 'arweave';
import { Bundle, DataItem, longTo32ByteArray } from '@dha-team/arbundles';
import { TurboFactory } from '@ardrive/turbo-sdk';
import { httpError, retry, timedOut } from './retry.mjs';

/**
 * Longest wait for turbo-dev's answer, ms. An upload takes about a second; now and then the service takes an item and
 * never answers, and without this limit the request would block the queue for five minutes (Node's own limit).
 */
const TURBO_WAIT = 30_000;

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
    async send({ id, raw }) {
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
      return 0n;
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
 * On turbo-dev a request without an answer is cut off after `waitMs` and `onSilence` is told; the next attempt opens a new
 * connection. Never on arweave-mainnet: an item that is sent again there may cost real money.
 * @param {{upload:string, payment:string, gateway:string, permanent?:boolean}} endpoints fixed per profile (config.mjs)
 */
export function turboTransport(endpoints, stats = {}, { waitMs = TURBO_WAIT, onSilence = () => {} } = {}) {
  const answered = async (request) => {
    try {
      return await request(endpoints.permanent ? undefined : AbortSignal.timeout(waitMs));
    } catch (e) {
      if (timedOut(e)) onSilence(waitMs);
      throw e;
    }
  };
  const turbo = TurboFactory.unauthenticated({
    token: 'solana',
    uploadServiceConfig: { url: endpoints.upload },
    paymentServiceConfig: { url: endpoints.payment },
  });
  return {
    name: 'turbo',
    async has(id) {
      // Turbo's receipt status: 200 for an item it has received (pending, confirmed or finalized), 404 when
      // it does not know the id.
      return retry(() => answered(async (signal) => {
        const res = await fetch(`${endpoints.upload}/tx/${checkId(id)}/status`, { signal });
        if (res.status === 404) return false;
        if (!res.ok) throw httpError('turbo status', res);
        await res.arrayBuffer();
        return true;
      }), stats);
    },
    async send({ id, raw }) {
      // The SDK sends the item as a stream and does not retry a streamed request, so failures that pass
      // (busy, throttled, reset, no answer) are retried here with a fresh stream. Before a retry the writer asks
      // whether Turbo got the item after all (the answer may have been lost): then it is not sent twice.
      let attempt = 0;
      return retry(async () => {
        attempt += 1;
        if (attempt > 1 && (await this.has(id))) return 0n;
        const res = await answered((signal) => turbo.uploadSignedDataItem({
          dataItemStreamFactory: () => Readable.from([raw]),
          dataItemSizeFactory: () => raw.length,
          signal,
        }));
        if (res?.id !== id) throw new Error('data item id mismatch');
        const winc = String(res.winc ?? '0');
        if (!/^\d+$/.test(winc)) throw new Error('turbo: unreadable charge');
        return BigInt(winc);
      }, stats);
    },
    fetch: (id) => fetchData(endpoints.gateway, id, stats),
    async balance(address) {
      const b = await turbo.getBalance(address);
      return BigInt(String(b?.winc ?? '0'));
    },
  };
}

/** The transport for a resolved endpoint set (config.mjs `endpoints`). */
export async function transportFor(endpoints, stats = {}, options = {}) {
  return endpoints.local ? arlocalTransport(endpoints, stats) : turboTransport(endpoints, stats, options);
}
