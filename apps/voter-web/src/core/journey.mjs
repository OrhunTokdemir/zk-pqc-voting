// SPDX-License-Identifier: MIT OR Apache-2.0
//
// One election as the voter's way through it (ui/journey.jsx): registration, preparation, the ballot, the count and
// the result, each with its state. What this device did comes from the device; the rest from the election's phase and
// schedule, and during the count from what is published already.
//
// It also says when the page asks the server again by itself (`refreshes`), and at which pace (`repeat`).

import { preparation } from './groups.mjs';

/** The parts of each operation of flow.mjs, in the order in which it reports them. */
export const OPERATIONS = {
  prepare: ['eligibility_tree', 'permit_proof', 'permit', 'commitment'],
  vote: ['earlier_ballot', 'voting_tree', 'ballot_proof', 'ballot'],
  resumeBallot: ['ballot'],
  findBallot: ['earlier_ballot'],
};

/**
 * The parts of a running operation: `{ part, state, seconds }`, `state` being `done`, `running` or `waiting`.
 * `times` holds when each part began (milliseconds). An operation that goes on where it stopped begins with a later
 * part; those before it were done then, and how long they took is not known (`seconds` is missing).
 */
export function operationParts({ op, step, times }, now) {
  const parts = OPERATIONS[op];
  const current = parts.indexOf(step);
  return parts.map((part, i) => {
    if (i > current) return { part, state: 'waiting' };
    const began = times[part];
    const ended = i === current ? now : times[parts[i + 1]];
    const known = began !== undefined && ended !== undefined;
    return { part, state: i === current ? 'running' : 'done', ...(known && { seconds: Math.max(0, Math.round((ended - began) / 1000)) }) };
  });
}

/**
 * What goes on between the closing and the result: the ballots are uploaded; then they are counted, the administration
 * signs the result and it is written to Ethereum; then the last files are uploaded. When the signature comes is not
 * published before the write, and a result that is asked for too early would be a refused request each time.
 */
function counting(publication) {
  // Before the first answer, or without one, nothing is known but that the count goes on.
  if (!publication) return {};
  const { ballot_proofs: ballots, layer_proofs: layers, items, on_ethereum: onEthereum } = publication;
  if (ballots.uploaded < ballots.total) return { word: 'uploading', done: ballots.uploaded, total: ballots.total };
  if (!onEthereum) return { word: 'counting' };
  return { word: 'publishing', done: items.filter((i) => i.arweave_id).length + layers.uploaded, total: items.length + layers.total };
}

/**
 * The steps in their order: `{ key, state }`, and where there is more to say `word`, with `done` of `total` if it is
 * something that can be counted.
 *
 * `state` is `done`, `running` (this device or the services are at work), `yours` (the voter can act), `waiting` (its
 * time has not come), `missed` (its time has passed and this device did not do it) or `failed` (the ballot that this
 * device sent was not counted, because another one with the same N_e was).
 *
 * @param registered   this device's key is registered
 * @param running      the operation that runs for this election (`prepare`, `vote`, …), or null
 * @param publication  what is published (`GET …/publication`), or null
 */
export function journey(election, { registered, running = null, publication = null }, now) {
  const { phase, schedule, commitment, ballot } = election;
  const closed = phase === 'counting' || phase === 'final';
  const voted = ballot.step === 'counted' || ballot.step === 'other';
  // Whoever sent a ballot was prepared, on this device or another.
  const prepared = commitment.step === 'accepted' || voted || ballot.step === 'cast';
  const begun = commitment.step === 'proved' || commitment.step === 'permitted';
  const part = phase === 'registration' ? 'before' : phase === 'preparation' ? preparation(schedule, now) : 'over';

  let registration = 'missed';
  if (registered || prepared) registration = 'done';
  else if (phase === 'registration') registration = 'yours';

  let preparing = 'missed';
  if (prepared) preparing = 'done';
  else if (running === 'prepare') preparing = 'running';
  else if (part === 'before') preparing = 'waiting';
  // What was sent in time may still wait for its answer.
  else if (phase === 'preparation' && (part === 'running' || begun)) preparing = 'yours';

  let voting = { state: 'waiting' };
  if (ballot.step === 'other' && ballot.sent !== null) voting = { state: 'failed' };
  else if (voted) voting = { state: 'done' };
  else if (running === 'vote' || running === 'resumeBallot') voting = { state: 'running' };
  else if (ballot.step === 'cast' || phase === 'voting') voting = { state: 'yours' };
  else if (closed) voting = { state: 'missed' };
  // The server opens the voting only once the administration has signed the voting root.
  else if (phase === 'preparation' && now >= schedule.voting_start) voting.word = 'opening';

  let count = { state: 'waiting' };
  if (phase === 'final') count = { state: 'done' };
  else if (phase === 'counting') count = { state: 'running', ...counting(publication) };

  return [
    { key: 'registration', state: registration },
    { key: 'preparation', state: preparing },
    { key: 'voting', ...voting },
    { key: 'counting', ...count },
    { key: 'result', state: phase === 'final' ? 'done' : 'waiting' },
  ];
}

/**
 * Whether the page asks the server again by itself: during the count, and once the phase that this device shows has
 * ended by the schedule, until the server has moved on.
 *
 * The public documents are fetched directly, so the server sees who asks, and when (docs/SECURITY.md, L5). That is why
 * only what everybody knows decides it, the election's phase and schedule. What this device did or is doing has no say,
 * not even to pause: a pause would show when it sends something. While votes are cast, nothing is asked.
 */
export function refreshes({ phase, schedule, changed_manifest: changed }, now) {
  if (changed) return false;
  if (phase === 'counting') return true;
  const end = { registration: schedule.registration_cutoff, preparation: schedule.voting_start, voting: schedule.voting_end }[phase];
  return end !== undefined && now >= end;
}

/** Seconds between two questions of the page, and up to how many more, so that devices do not ask together. */
export const PAUSE = 10;
export const SPREAD = 5;
/** Without an answer the pause doubles, at most this often. */
const MAX_DOUBLINGS = 4;

/**
 * Asks with `ask()` after `first` seconds, and again after each answer. A question without an answer changes nothing on
 * the screen. Returns the function that ends it.
 */
export function repeat(ask, first) {
  let timer;
  let failed = 0;
  let over = false;
  const after = (seconds, run) => (timer = setTimeout(run, seconds * 1000));
  async function turn() {
    failed = await ask().then(() => 0, () => Math.min(failed + 1, MAX_DOUBLINGS));
    if (!over) after(PAUSE * 2 ** failed + Math.random() * SPREAD, turn);
  }
  after(first, turn);
  return () => {
    over = true;
    clearTimeout(timer);
  };
}

/** Everything of the election is on Ethereum and on Arweave: the server makes it final in a moment. */
export const complete = ({ on_ethereum: onEthereum, layer_proofs: layers, items }) =>
  onEthereum && layers.uploaded === layers.total && items.every((item) => item.arweave_id);
