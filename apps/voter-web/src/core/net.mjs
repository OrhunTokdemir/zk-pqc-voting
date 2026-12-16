// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Every request the application can make. There is one function per purpose and no general one, so that a
// rule of docs/decisions.md ("Faz 9") holds by reading this file:
//
// - K goes to e-Devlet's identified listener, with the registration only.
// - A permit request, a commitment, a ballot and their status queries exist only as encrypted bytes for
//   the relay (`relay`). There is no function that sends one to a service directly.
// - The trees are downloaded whole; there is no request for a single leaf or path.
// - No cookies or credentials, no referrer, no cache, no redirects, and no header but `content-type`.

import { failure } from './errors.mjs';

const TIMEOUT_MS = 60_000;

/** What every request has in common. */
const COMMON = Object.freeze({
  mode: 'cors',
  credentials: 'omit',
  cache: 'no-store',
  redirect: 'error',
  referrerPolicy: 'no-referrer',
});

/**
 * `{ status, body, retryAfter }` functions for the services in `services` (origins). `fetchImpl` is the
 * platform's `fetch`; the tests pass their own.
 */
export function createNet(services, fetchImpl = (url, options) => fetch(url, options)) {
  async function request(url, options) {
    try {
      const response = await fetchImpl(url, {
        ...COMMON,
        ...options,
        signal: AbortSignal.timeout(TIMEOUT_MS),
      });
      const seconds = Number(response.headers.get('retry-after') ?? NaN);
      return {
        status: response.status,
        body: new Uint8Array(await response.arrayBuffer()),
        retryAfter: Number.isFinite(seconds) && seconds >= 0 ? seconds : null,
      };
    } catch {
      // Offline, refused, timed out, redirected or blocked by CORS: the browser does not tell which.
      throw failure('network_failed');
    }
  }
  const get = (url) => request(url, { method: 'GET' });
  const post = (url, type, body) =>
    request(url, { method: 'POST', headers: { 'content-type': type }, body });
  const of = (service, election, what) =>
    `${services[service]}/v1/elections/${encodeURIComponent(election)}/${what}`;

  return Object.freeze({
    // e-Devlet, where the voter signs in.
    register: (body) => post(`${services.edevlet}/v1/registration`, 'application/json', body),
    registrationStatus: (body) =>
      post(`${services.edevlet}/v1/registration/status`, 'application/json', body),
    // Public documents: the same bytes for everyone.
    elections: () => get(`${services.voting}/v1/elections`),
    eligibilityTree: (election) => get(of('edevletAnon', election, 'eligibility')),
    votingTree: (election) => get(of('voting', election, 'voting-tree')),
    // Every candidate's picture in one answer; there is no request for a single one.
    images: (election) => get(of('voting', election, 'images')),
    result: (election) => get(of('voting', election, 'result')),
    publication: (election) => get(of('voting', election, 'publication')),
    // The relay: the gateway's signed keys, and encrypted requests.
    ohttpKeys: () => get(`${services.relay}/v1/ohttp-keys`),
    relay: (body) => post(`${services.relay}/v1/ohttp`, 'message/ohttp-req', body),
  });
}
