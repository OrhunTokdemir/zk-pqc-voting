// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Where an election stands in time, from its phase (the server's) and its schedule. The voter application
// and the administration's panel (apps/admin-web) both order their lists with it. Times are Unix seconds.
//
// The phase alone is not enough: the server calls the whole time from the registration cutoff to the start
// of the voting "preparation", while voters can prepare only between two times of the schedule.

/** The headings of both lists, in their order. */
export const GROUPS = ['open', 'upcoming', 'finished'];

/** `before`, `running` or `over`: whether voters can prepare at `now`. */
export function preparation(schedule, now) {
  if (now < schedule.preparation_start) return 'before';
  return now < schedule.preparation_end ? 'running' : 'over';
}

/**
 * The heading an election belongs under: `open` while voters can do something or wait for the voting,
 * `upcoming` before that, `finished` once the voting is closed.
 */
export function groupOf({ phase, schedule }, now) {
  if (phase === 'counting' || phase === 'final') return 'finished';
  if (phase === 'voting') return 'open';
  // The server has not closed the registration yet, whatever this device's clock says.
  if (phase === 'registration') return 'upcoming';
  return preparation(schedule, now) === 'before' ? 'upcoming' : 'open';
}

/** The next time of the schedule that matters, `{ key, at }`; `null` when none lies ahead. */
export function nextDate({ phase, schedule }, now) {
  const keys = {
    registration: ['registration_cutoff', 'preparation_start', 'preparation_end', 'voting_start'],
    preparation: ['preparation_start', 'preparation_end', 'voting_start'],
    voting: ['voting_end'],
  }[phase] ?? [];
  const key = keys.find((k) => schedule[k] > now);
  return key ? { key, at: schedule[key] } : null;
}

/** The elections under their headings: `[[heading, elections], …]`, without empty headings. */
export function grouped(elections, now) {
  return GROUPS.map((g) => [g, elections.filter((e) => groupOf(e, now) === g)]).filter(([, all]) => all.length > 0);
}
