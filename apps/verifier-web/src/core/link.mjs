// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The voter's link: `/verify#e=<election>&n=<N_e>`. A browser never sends what comes after the `#` to the
// site. `n` points to the voter's vote in the public list, so it must not stay in the address bar or in the
// browser's history either: the page removes it as soon as it has read it.

/** The election and, if there is one, the N_e of a fragment; `null` if it names no election. */
export function parseLink(fragment) {
  const values = new URLSearchParams(String(fragment).replace(/^#/, ''));
  const election = values.get('e')?.trim();
  if (!election) return null;
  return { election, nullifier: values.get('n')?.trim() || null };
}

/**
 * What a person typed or pasted into the page's field: a whole link, its end from the `#`, or only the
 * election's id.
 */
export function parseInput(text) {
  const value = String(text).trim();
  if (value === '') return null;
  if (value.includes('#')) return parseLink(value.slice(value.indexOf('#')));
  return value.includes('=') ? parseLink(value) : { election: value, nullifier: null };
}

/** Reads the address's fragment and removes it at once, from this entry of the history as well. */
export function takeLink({ location, history }) {
  const link = parseLink(location.hash);
  if (location.hash !== '') history.replaceState(history.state, '', location.pathname);
  return link;
}
