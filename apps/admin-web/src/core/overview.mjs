// SPDX-License-Identifier: MIT OR Apache-2.0
//
// What the home screen says at a glance, and how the list of elections is searched. Plain functions over what
// the admin API answers; times are Unix seconds.

import { groupOf, nextDate } from '../../../voter-web/src/core/groups.mjs';
import { inForce, waiting } from './steps.mjs';

/** A time counts as near from this many seconds before it. */
export const NEAR = 24 * 3_600;
/** The admin API lists at most this many elections, those whose voting ends last (admin-api `MAX_LISTED`). */
export const MOST_LISTED = 200;
/** The choices of the list's filter. */
export const SHOWN = ['all', 'waiting', 'open', 'upcoming', 'finished'];

const ORDER = ['danger', 'warning', 'info'];

/**
 * A balance that should be known but is not. The servers of a local network have none to tell, so a missing
 * Solana balance only means something on `turbo-dev`.
 */
const unread = ({ chain, profile, balance }) => balance === null && (chain === 'ethereum' || (chain === 'solana' && profile === 'turbo-dev'));

/** Whether a failed job is a write that waits at its election's spending limit (`zkv_db::spending::AT_LIMIT`). */
export const atLimit = ({ last_error: error, election_id: id }) => error === 'spending_limit' && Boolean(id);

/**
 * What needs attention at `now`: `[{ key, kind, go, name?, role?, count?, at? }]`, the worst first. `key` names
 * the sentence and `go` the screen that helps. A list that is not there yet (or could not be read) is left
 * out: the screen says that separately.
 */
export function alerts({ drafts, elections, wallets, jobs }, now) {
  const out = [];
  for (const d of drafts ?? []) {
    const [at, go] = [d.schedule.registration_cutoff, { at: 'draft', id: d.election_id }];
    if (at <= now) out.push({ key: 'draft_late', kind: 'warning', name: d.name, go });
    else if (at - now <= NEAR) out.push({ key: 'draft_due', kind: 'warning', name: d.name, at, go });
  }
  for (const e of elections ?? []) {
    const { registration_cutoff: cutoff, voting_start: start } = e.schedule;
    const go = { at: 'election', id: e.election_id };
    if (waiting(e).includes('voting-root')) {
      if (start <= now) out.push({ key: 'root_late', kind: 'danger', name: e.name, at: start, go });
      else if (start - now <= NEAR) out.push({ key: 'root_due', kind: 'warning', name: e.name, at: start, go });
    }
    if (e.phase === 'registration' && cutoff > now && cutoff - now <= NEAR) out.push({ key: 'cutoff', kind: 'info', name: e.name, at: cutoff, go });
  }
  for (const w of wallets ?? []) {
    if (w.low) out.push({ key: 'wallet_low', kind: 'warning', role: w.role, go: { at: 'wallets' } });
    else if (unread(w)) out.push({ key: 'wallet_unread', kind: 'warning', role: w.role, go: { at: 'wallets' } });
  }
  // A write that stopped at its spending limit did not go wrong: it waits for an approval on its election's
  // screen, and trying it again would only stop it again.
  const [held, broken] = [jobs?.filter(atLimit) ?? [], jobs?.filter((j) => !atLimit(j)) ?? []];
  for (const { election_id: id } of held) {
    out.push({ key: 'spending', kind: 'warning', name: elections?.find((e) => e.election_id === id)?.name ?? id, go: { at: 'election', id } });
  }
  if (broken.length > 0) out.push({ key: 'jobs', kind: 'warning', count: broken.length, go: { at: 'jobs' } });
  return out.sort((a, b) => ORDER.indexOf(a.kind) - ORDER.indexOf(b.kind));
}

/** The next date of each election, the earliest first, at most `most`: `[{ id, name, key, at }]`. */
export function nextDates(elections, now, most = 5) {
  return elections
    .flatMap((e) => {
      const next = nextDate({ ...e, schedule: inForce(e) }, now);
      return next ? [{ id: e.election_id, name: e.name, ...next }] : [];
    })
    .sort((a, b) => a.at - b.at)
    .slice(0, most);
}

/** Text for comparing: without capitals and without the marks of Turkish letters (`IŞIK` and `ışık` are `isik`). */
export const fold = (text) => text.toLocaleLowerCase('tr').normalize('NFD').replace(/\p{M}/gu, '').replaceAll('ı', 'i');

/** Whether an election or a draft answers to what was typed: every word is in its name, or its id starts so. */
export function matches({ name, election_id: id }, typed) {
  const words = fold(typed).split(/\s+/).filter(Boolean);
  const own = fold(name);
  // A few letters that happen to begin an id would only confuse.
  return words.every((w) => own.includes(w)) || (words.length === 1 && words[0].length >= 6 && id.startsWith(words[0]));
}

/** Whether the filter `show` (one of `SHOWN`) leaves `election` in the list. `election.schedule` is in force. */
export function passes(election, show, now) {
  if (show === 'all') return true;
  return show === 'waiting' ? waiting(election).length > 0 : groupOf(election, now) === show;
}
