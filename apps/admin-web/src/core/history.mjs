// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The audit log on the screen. It holds what the administration and the system did, with times; nothing a
// voter does is in it (crates/db/src/audit.rs).

import { TIMES } from './draft.mjs';
import { inForce } from './steps.mjs';

/** The actions the log can hold (`zkv_db::audit::Action`; the tests compare them). */
export const ACTIONS = [
  'login_link', 'login', 'logout', 'create_draft', 'discard_draft', 'requeue_job', 'allow_spending',
  'publish_election', 'end_preparation', 'sign_voting_root', 'sign_result', 'phase_change', 'voting_tree_frozen',
];

/** The path of one page of the log. `election` and `action` may be empty: everything. */
export function auditPath({ election, action, before } = {}) {
  const parts = Object.entries({ election_id: election, action, before }).filter(([, value]) => value);
  return `/v1/admin/audit${parts.length > 0 ? `?${new URLSearchParams(parts)}` : ''}`;
}

/**
 * `{ entries, more }` after the newest page came (again). Entries never change, so only new ones are added.
 * If so much happened meanwhile that the page does not reach what is known, it starts over: a list with a hole
 * in it would look complete.
 */
export function addNewest(known, page) {
  const ids = new Set(known?.entries.map((e) => e.id));
  if (!known || (page.more && !page.entries.some((e) => ids.has(e.id)))) return { entries: page.entries, more: page.more };
  return { entries: [...page.entries.filter((e) => !ids.has(e.id)), ...known.entries], more: known.more };
}

/** `{ entries, more }` with the page before its last entry added. */
export function addOlder(known, page) {
  const ids = new Set(known.entries.map((e) => e.id));
  return { entries: [...known.entries, ...page.entries.filter((e) => !ids.has(e.id))], more: page.more };
}

/**
 * One election from its first day to its last: what happened (`{ at, entry }`, from the log, newest first as it
 * comes) and then the times of the schedule in force that still lie ahead (`{ at, key }`).
 */
export function timeline(entries, election, now) {
  const schedule = inForce(election);
  return [
    ...entries.toReversed().map((entry) => ({ at: entry.at, entry })),
    ...TIMES.filter((key) => schedule[key] > now).map((key) => ({ at: schedule[key], key })),
  ];
}
