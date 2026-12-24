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

/**
 * What happens next with an election, as the first line of its screen: `key` names the sentence, `at` is when
 * it ends (Unix seconds), `sign` the signature that is needed now and `numbers` are the values in the sentence.
 */
export function nextStep(election, now) {
  const { phase, gates } = election;
  const schedule = inForce(election);
  const [sign] = waiting(election);
  if (sign === 'voting-root') return { key: 'sign_voting-root', sign, at: schedule.voting_start };
  if (sign) return { key: `sign_${sign}`, sign };
  if (phase === 'registration') return { key: 'registration', at: schedule.registration_cutoff };
  if (phase === 'preparation') {
    if (gates.voting_root === 'signed') return { key: 'before_voting', at: schedule.voting_start };
    const part = preparation(schedule, now);
    if (part === 'before') return { key: 'before_preparation', at: schedule.preparation_start };
    return part === 'running' ? { key: 'preparation', at: schedule.preparation_end } : { key: 'tree' };
  }
  if (phase === 'voting') return { key: 'voting', at: schedule.voting_end };
  // The count starts when every ballot proof is on Arweave (services/aggregator).
  const { uploaded: done, total } = election.publication.ballot_proofs;
  if (phase === 'counting' && done < total) return { key: 'uploading', numbers: { done, total } };
  // Signed, and not final until it is on Ethereum and Arweave.
  return { key: phase === 'counting' && gates.result === 'signed' ? 'publishing' : phase };
}
