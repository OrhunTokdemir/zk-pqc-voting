// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Retrying network calls that failed for a passing reason: throttling (HTTP 429), a server error (5xx), a
// reset or refused connection, a question without an answer in time. Anything else (a 4xx, a digest mismatch, a bug) fails at
// once. An UPLOAD without an answer is another matter: transport.mjs does not repeat it, it sends the content under a new id. Adapted from
// the measurement repo's bench helpers (arweave-test, src/bench/metrics.mjs).

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// A status code standing alone ("HTTP 503", "Error: 429 Too Many"), never digits inside a port, URL or id.
const CODE = (re) => new RegExp(`(?<![\\w.:/=-])(?:${re})(?![\\w.-])`);
const THROTTLED_MSG = CODE('429');
const SERVER_MSG = CODE('5\\d\\d');
const NETWORK_MSG = /ECONNRESET|ETIMEDOUT|ECONNREFUSED|EAI_AGAIN|fetch failed|socket hang up|other side closed/i;

/** Whether `e` is a request that was cut off because no answer came (`AbortSignal.timeout`; the Turbo SDK renames it). */
export const timedOut = (e) => e?.name === 'TimeoutError' || e?.name === 'AbortError';

/** `{ throttled, transient }` for an error: by its HTTP `status` when it has one, else by its message. */
export function classifyError(e) {
  if (timedOut(e)) return { throttled: false, transient: true };
  const status = Number(e?.status ?? e?.statusCode ?? e?.response?.status);
  if (Number.isInteger(status) && status >= 100) return { throttled: status === 429, transient: status === 429 || status >= 500 };
  const msg = String(e?.message ?? e);
  const throttled = THROTTLED_MSG.test(msg) || /Too Many Requests/i.test(msg);
  return { throttled, transient: throttled || SERVER_MSG.test(msg) || NETWORK_MSG.test(msg) };
}

/**
 * Calls `fn` until it succeeds, retrying transient errors with exponential backoff (baseMs, 2×baseMs, ...
 * capped at maxMs; an error's `retryAfterMs` is waited at least). `stats.retries` / `stats.throttled` count.
 */
export async function retry(fn, stats = {}, { tries = 6, baseMs = 500, maxMs = 30_000 } = {}) {
  for (let attempt = 1; ; attempt++) {
    try {
      return await fn();
    } catch (e) {
      const { throttled, transient } = classifyError(e);
      if (!transient || attempt >= tries) throw e;
      stats.retries = (stats.retries ?? 0) + 1;
      if (throttled) stats.throttled = (stats.throttled ?? 0) + 1;
      await sleep(Math.max(Math.min(maxMs, baseMs * 2 ** (attempt - 1)), Math.min(e?.retryAfterMs ?? 0, 120_000)));
    }
  }
}

/** Milliseconds from a Retry-After header (seconds or an HTTP date), or 0. */
export function retryAfterMs(res) {
  const v = res.headers.get('retry-after');
  if (!v) return 0;
  const s = Number(v);
  if (Number.isFinite(s)) return s * 1000;
  const t = Date.parse(v);
  return Number.isFinite(t) ? Math.max(0, t - Date.now()) : 0;
}

/** An Error for a failed HTTP response: carries `status` and `retryAfterMs`; the message has no body. */
export function httpError(what, res) {
  return Object.assign(new Error(`${what}: HTTP ${res.status}`), { status: res.status, retryAfterMs: retryAfterMs(res) });
}
