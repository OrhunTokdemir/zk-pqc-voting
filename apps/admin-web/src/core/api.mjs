// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The panel's only way out: JSON requests to its own address, where `admin-cli panel` answers. No key,
// password or token of the admin API ever comes back on this way (docs/decisions.md, "Faz 10").

/** Version of the JSON interface (`zkv_api::API_VERSION`). */
export const API_VERSION = 1;

/** A request that did not succeed. `message` is a fixed word with a sentence in `messages/*.json`. */
export class Refused extends Error {
  /**
   * @param code    the service's error code, or `network_failed` / `malformed_answer`
   * @param detail  what the service said about it, word for word
   */
  constructor(code, detail) {
    super(code);
    this.detail = detail;
  }
}

/**
 * Sends one request and returns the answer's JSON object.
 *
 * @param path        `/v1/…`
 * @param body        with it the request is a `POST`; the version is added here
 * @param background  the page asks by itself: does not count as use, so an unwatched panel still logs out
 */
export async function ask(path, { body, background = false } = {}) {
  const headers = { accept: 'application/json' };
  if (body) headers['content-type'] = 'application/json';
  if (background) headers['x-zkv-background'] = '1';
  let response;
  try {
    response = await fetch(path, {
      method: body ? 'POST' : 'GET',
      headers,
      body: body && JSON.stringify({ v: API_VERSION, ...body }),
      credentials: 'same-origin',
      cache: 'no-store',
      redirect: 'error',
    });
  } catch {
    throw new Refused('network_failed');
  }
  const answer = await response.json().catch(() => null);
  if (!response.ok) throw new Refused(answer?.code ?? 'malformed_answer', answer?.message);
  if (answer?.v !== API_VERSION) throw new Refused('malformed_answer');
  return answer;
}

/** The one-use token of the link that the terminal wrote (`…/#login=<token>`), or `null`. */
export function loginToken(hash) {
  return /^#login=([0-9a-f]{64})$/.exec(hash)?.[1] ?? null;
}
