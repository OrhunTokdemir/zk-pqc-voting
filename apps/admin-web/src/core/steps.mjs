// SPDX-License-Identifier: MIT OR Apache-2.0
//
// What the administration can do with an election right now. The server and `admin-cli` decide for
// themselves whether they accept it; this only keeps buttons away that would be refused.

import { preparation } from '../../../voter-web/src/core/groups.mjs';

/** The schedule in force: the announced one, with the preparation's end moved forward if that was signed. */
export const inForce = ({ schedule, preparation_end: early }) => ({ ...schedule, preparation_end: early ?? schedule.preparation_end });

/** The signatures that wait for the administration, as words of `admin-cli`'s commands. */
export function waiting({ gates }) {
  return [
    gates.voting_root === 'waiting' && 'voting-root',
    gates.result === 'waiting' && 'result',
  ].filter(Boolean);
}

/**
 * The notice times, in minutes, with which the running preparation can be ended early now. Empty when it
 * cannot: it does not run, was ended early before (that can be done once), or is over soon anyway.
 */
export function earlyEnds({ phase, schedule, preparation_end: early }, now) {
  if (phase !== 'preparation' || early !== null || preparation(schedule, now) !== 'running') return [];
  return [2, 5, 10, 30, 60].filter((minutes) => now + minutes * 60 < schedule.preparation_end);
}

/** Whether the voting is closed: only then may numbers per candidate be asked for. */
export const isClosed = ({ phase }) => phase === 'counting' || phase === 'final';

/** The sum of rejected submissions, whatever the reason. */
export const rejected = (counts) => Object.values(counts.rejected).reduce((sum, n) => sum + n, 0);
