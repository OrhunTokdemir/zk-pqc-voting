// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The page's HTTP: the Arweave gateway and the Ethereum node of the settings, nothing else (the
// Content-Security-Policy allows no other address). The same rules as verifier-cli's
// (apps/verifier-cli/src/http.rs): every answer is bounded in time and size, a passing failure is tried
// again twice, and only status 200 carries what was asked for. What arrives is not trusted: crates/verify
// checks every record.
//
// Requests carry no cookie and no address of this page, and nothing goes into the browser's cache, where it
// would later show which election was looked at.

const TIMEOUT_MS = 60_000;
/** Largest answer of a search or of the Ethereum node. */
export const MAX_ANSWER = 16 << 20;
/** Largest data item (a chunk is at most 100,000 bytes, an index document 256 KiB). */
export const MAX_ITEM = 1 << 20;
/** Waits before the second and the third attempt. */
const WAITS_MS = [500, 3_000];

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/** An error for the checks' messages (never with an address); `passing` if another attempt may help. */
const problem = (message, passing) => Object.assign(new Error(message), { passing });

/** The body, at most `limit` bytes. */
async function read(response, limit) {
  const parts = [];
  let size = 0;
  const reader = response.body.getReader();
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.length;
    if (size > limit) {
      reader.cancel().catch(() => {});
      throw problem('the answer is too large', false);
    }
    parts.push(value);
  }
  const body = new Uint8Array(size);
  let at = 0;
  for (const part of parts) {
    body.set(part, at);
    at += part.length;
  }
  return body;
}

/**
 * The two servers as crates/verify-wasm asks them: `graphql`, `item`, `rpc`, each resolving to the bytes of
 * the answer. `fetch` and `wait` are replaced by the tests.
 */
export function createNet({ gateway, node }, { fetch = globalThis.fetch.bind(globalThis), wait = sleep } = {}) {
  async function once(url, { json, redirect, limit }) {
    const options = {
      redirect,
      credentials: 'omit',
      referrerPolicy: 'no-referrer',
      cache: 'no-store',
      signal: AbortSignal.timeout(TIMEOUT_MS),
      ...(json !== undefined && { method: 'POST', body: json, headers: { 'content-type': 'application/json' } }),
    };
    let response;
    try {
      response = await fetch(url, options);
    } catch (e) {
      // The browser's own message may name the address.
      throw problem(e?.name === 'TimeoutError' ? 'no answer in time' : 'could not connect', true);
    }
    const { status } = response;
    if (status !== 200) {
      // 202: the gateway does not have the item ready yet, and its text is not the item.
      throw problem(`HTTP ${status}`, status >= 500 || status === 429 || status === 202);
    }
    try {
      return await read(response, limit);
    } catch (e) {
      if (e.passing !== undefined) throw e;
      throw problem('the connection failed', true);
    }
  }

  async function ask(url, options) {
    for (const ms of WAITS_MS) {
      try {
        return await once(url, options);
      } catch (e) {
        if (!e.passing) throw e;
      }
      await wait(ms);
    }
    return once(url, options);
  }

  return {
    graphql: (json) => ask(`${gateway}/graphql`, { json, redirect: 'error', limit: MAX_ANSWER }),
    // A gateway may send an item from its own subdomain; the policy allows nothing else.
    item: (id) => ask(`${gateway}/${encodeURIComponent(id)}`, { redirect: 'follow', limit: MAX_ITEM }),
    rpc(json) {
      if (!node) return Promise.reject(problem('none is set for this page', false));
      return ask(node, { json, redirect: 'error', limit: MAX_ANSWER });
    },
  };
}
