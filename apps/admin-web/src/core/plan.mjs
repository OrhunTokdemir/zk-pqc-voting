// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The wizard's schedule as a person thinks of it: when registration closes, and how long each part lasts. The
// five times of the manifest are worked out from that, so their order is right by construction. Whoever needs
// exact times can still type all five.

import { parseLocal, toLocal } from './times.mjs';

/** Seconds of a unit. */
export const UNITS = { minutes: 60, hours: 3_600, days: 86_400 };
/** The parts that have a length, in their order. Only the pause may be zero. */
export const PARTS = ['preparation', 'pause', 'voting'];
/** "As soon as possible" leaves this long to read the content and to sign it. */
export const SOON = 5 * 60;

const part = (amount, unit) => ({ amount: String(amount), unit });

/** Ready-made lengths. `quick` fits a trial, the others an election with people. */
export const PRESETS = {
  quick: { start: 'soon', preparation: part(8, 'minutes'), pause: part(2, 'minutes'), voting: part(5, 'minutes') },
  day: { start: 'at', preparation: part(1, 'days'), pause: part(1, 'hours'), voting: part(1, 'days') },
  week: { start: 'at', preparation: part(3, 'days'), pause: part(1, 'hours'), voting: part(7, 'days') },
};

/** The plan of a new form at `now` (Unix seconds): registration closes in a day, at a whole hour. */
export const emptyPlan = (now, preset = 'day') => ({
  by: 'lengths',
  at: toLocal(Math.ceil(now / UNITS.hours) * UNITS.hours + UNITS.days),
  ...PRESETS[preset],
});

/** A plan in which nothing is chosen yet: a copied election gets no date and no length from the old one. */
export const blankPlan = () => ({ by: 'lengths', start: 'at', at: '', preparation: part('', 'days'), pause: part('', 'hours'), voting: part('', 'days') });

/** A length in seconds, or `null` if it is not a whole number (or zero where it must not be). */
function seconds({ amount, unit }, zero) {
  const text = amount.trim();
  if (!/^\d{1,5}$/.test(text)) return null;
  const value = Number(text) * UNITS[unit];
  return value > 0 || zero ? value : null;
}

/** The parts of `plan` whose length cannot be used. */
export const wrongParts = (plan) => PARTS.filter((key) => seconds(plan[key], key === 'pause') === null);

/**
 * The five times of `plan` at `now`, as the fields of the form have them. `null` while a length or the start
 * cannot be read. The preparation starts when registration closes.
 */
export function timesOf(plan, now) {
  const cutoff = plan.start === 'soon' ? Math.ceil((now + SOON) / 60) * 60 : parseLocal(plan.at);
  if (cutoff === null || wrongParts(plan).length > 0) return null;
  const end = cutoff + seconds(plan.preparation);
  const open = end + seconds(plan.pause, true);
  return {
    registration_cutoff: toLocal(cutoff),
    preparation_start: toLocal(cutoff),
    preparation_end: toLocal(end),
    voting_start: toLocal(open),
    voting_end: toLocal(open + seconds(plan.voting)),
  };
}
