// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The live view of one election (ui/live.jsx): its way from the registration to the announcement as steps, each with
// its state, how far it is and since when, and below them what happened, with times.
//
// The states come from what the server knows of the election (phase, signatures, what is published) and from the list of
// failed jobs. The notes of the services (`GET .../progress`, crates/db/src/progress.rs) add how far a running step is;
// without them a step still has the right state. `now` is the server's time in Unix seconds, because the times of the
// notes are.

import { preparation } from '../../../voter-web/src/core/groups.mjs';
import { inForce, isClosed } from './steps.mjs';

/** Every note a service can write, as `step_event`: each has a text (the tests compare them with the services). */
export const NOTES = [
  'arweave_uploaded', 'arweave_silent', 'arweave_retry', 'arweave_failed', 'arweave_at_limit',
  'count_started', 'count_checking', 'count_preparing', 'count_proving', 'count_group', 'count_merging', 'count_verified', 'count_retry', 'count_failed', 'count_finished',
  'ethereum_started', 'ethereum_transaction', 'ethereum_reading_back', 'ethereum_at_limit', 'ethereum_retry', 'ethereum_failed', 'ethereum_finished',
];

/** The notes of `step` since it last began, oldest first. `notes` come newest first, as the server sends them. */
function lastRun(notes, step) {
  const own = notes.filter((n) => n.step === step);
  const start = own.findIndex((n) => n.event === 'started');
  return (start < 0 ? own : own.slice(0, start + 1)).toReversed();
}

/**
 * What a job does now, from the notes of its newest run: its state and the word for it. An attempt that ended stays the
 * last word until the next begins. `pace` is what `secondsLeft` judges by; nothing is estimated unless it goes on.
 */
function doing(step, run, failed, pace, now) {
  const word = failed ? 'failed' : (run.findLast((n) => n.event === 'retry' || n.event === 'failed') ?? run.at(-1))?.event;
  const goesOn = word !== 'failed' && word !== 'retry';
  return { state: failed ? 'failed' : 'running', word: `${step}_${word ?? 'soon'}`, left: goesOn && pace ? secondsLeft(pace, now) : undefined };
}

/**
 * How far an aggregation is, from a note's `done` of `total` parts: `g` groups are proven first, then `g - 1` merges
 * make one proof of them, so there are `2g - 1` parts.
 */
export function parts({ done, total }) {
  const all = (total + 1) / 2;
  const groups = Math.min(done, all);
  return { groups: { done: groups, total: all }, merges: { done: done - groups, total: all - 1 } };
}

/**
 * Seconds the rest will take if it goes on as before: `done` of `total` parts took from `from` to `at`. `undefined`
 * before the first part is done and once the next one takes longer than that: then there is nothing to judge by.
 */
export function secondsLeft({ from, at, done, total }, now) {
  if (!(done > 0) || !(total > done) || !(at > from)) return undefined;
  const left = Math.ceil(((at - from) * (total - done)) / done) - (now - at);
  return left > 0 ? left : undefined;
}

/** The numbers of a finished step: all of them. */
const full = (numbers) => (numbers?.total ? { done: numbers.total, total: numbers.total } : {});
const numbersOf = (note) => (note ? { done: note.done, total: note.total } : {});

/** The steps of the count: the groups and their merging, or the recount of a BabyBear⁸ election. */
function count(election, notes, failed, now) {
  const wide = election.manifest.proof_profile === 'babybear8';
  const run = lastRun(notes, 'count');
  const began = (event) => run.find((n) => n.event === event)?.at;
  const numbered = run.findLast((n) => n.total !== null);
  const split = !wide && numbered ? parts(numbered) : null;
  const numbers = { recount: numbersOf(numbered), groups: split?.groups, merge: split?.merges };
  // One group is the whole proof: nothing is merged.
  const keys = wide ? ['recount'] : split?.merges.total === 0 ? ['groups'] : ['groups', 'merge'];

  if (election.gates.result !== 'not_ready') return keys.map((key) => ({ key, state: 'done', ...full(numbers[key]) }));
  const { uploaded, total } = election.publication.ballot_proofs;
  if (!isClosed(election) || uploaded < total) return keys.map((key) => ({ key, state: 'waiting' }));

  const merging = began('merging');
  return keys.map((key) => {
    if (key === 'merge' && merging === undefined) return { key, state: 'waiting' };
    if (key === 'groups' && merging !== undefined) return { key, state: 'done', ...full(numbers.groups) };
    const since = key === 'merge' ? merging : run[0]?.at;
    // The checks and the circuit come before the first group and say nothing about how long a group takes.
    const from = key === 'groups' ? began('proving') : since;
    return { key, since, ...numbers[key], ...doing('count', run, failed, numbered && { from, at: numbered.at, ...numbers[key] }, now) };
  });
}

/** An upload that is waited for: it runs, or the newest note or the failed jobs say why it does not. */
function uploading(notes, failed) {
  const last = notes.find((n) => n.step === 'arweave');
  if (failed) return { state: 'failed', word: 'arweave_failed' };
  if (last?.event === 'silent') return { state: 'stuck', word: 'arweave_silent', since: last.at };
  if (last?.event === 'at_limit') return { state: 'yours', word: 'arweave_at_limit' };
  return { state: 'running', word: last?.event === 'retry' ? 'arweave_retry' : 'arweave_uploaded' };
}

function ethereum(election, notes, failed, now) {
  const key = 'ethereum';
  const run = lastRun(notes, 'ethereum');
  const numbered = run.findLast((n) => n.total !== null);
  const numbers = numbersOf(numbered);
  if (election.publication.on_ethereum) return { key, state: 'done', ...full(numbers) };
  if (election.gates.result !== 'signed') return { key, state: 'waiting' };
  // It waits for the approval of more spending (`Spending` has the button).
  if (election.spending && election.spending.needed_wei !== null) return { key, state: 'yours', word: 'ethereum_at_limit', ...numbers };
  const since = run[0]?.at;
  return { key, since, ...numbers, ...doing('ethereum', run, failed, numbered && { from: since, at: numbered.at, ...numbers }, now) };
}

/**
 * The steps of `election` in their order: `{ key, state }` and, where known, `done` of `total`, `since` (when it began),
 * `left` (about how many seconds it still takes), `until` (when the schedule begins or ends it) and `word` (which text
 * says what it is doing). `jobs` are the failed jobs of all elections.
 *
 * `state` is `done`, `running`, `waiting` (its time has not come), `yours` (the administration has to act), `stuck` (a
 * service outside gives no answer) or `failed` (it waits on the list of failed jobs).
 */
export function liveSteps(election, notes, jobs, now) {
  const { phase, gates, publication, commitments, ballots, eligible, manifest } = election;
  const schedule = inForce(election);
  const closed = isClosed(election);
  const of = (counts) => (eligible === null ? {} : { done: counts.accepted, total: eligible });
  const failed = (kind) => jobs.some((j) => j.kind === kind && j.election_id === manifest.election_id);

  const registration = phase === 'registration' ? { state: 'running', until: schedule.registration_cutoff } : { state: 'done' };

  // `before`, `running` or `over`, until the voting tree is closed.
  const part = phase === 'preparation' && gates.voting_root === 'not_ready' ? preparation(schedule, now) : null;
  let preparing = { state: 'done', ...of(commitments) };
  if (phase === 'registration' || part === 'before') preparing = { state: 'waiting', until: schedule.preparation_start };
  else if (part === 'running') preparing = { state: 'running', until: schedule.preparation_end, ...of(commitments) };

  const signature = (gate) => ({ signed: 'done', waiting: 'yours', not_ready: 'waiting' })[gate];
  let root = { state: signature(gates.voting_root) };
  if (part === 'over') root = { state: 'running', word: 'tree' };
  else if (gates.voting_root === 'waiting') root.until = schedule.voting_start;

  let voting = { state: 'waiting', until: schedule.voting_start };
  if (closed) voting = { state: 'done', ...of(ballots) };
  else if (phase === 'voting') voting = { state: 'running', until: schedule.voting_end, ...of(ballots) };

  const { ballot_proofs: ballotProofs, layer_proofs: layers, items } = publication;
  const upload = uploading(notes, failed('arweave_upload'));
  let proofs = { state: 'waiting' };
  if (closed && ballotProofs.uploaded === ballotProofs.total) proofs = { state: 'done', ...full(ballotProofs) };
  else if (closed) {
    // The notes say when the newest part was through; an estimate needs that time.
    const noted = notes.find((n) => n.step === 'arweave' && n.item === 'ballot-proof' && n.total !== null);
    const left = upload.state === 'running' && noted ? secondsLeft({ from: schedule.voting_end, at: noted.at, ...numbersOf(noted) }, now) : undefined;
    proofs = { since: schedule.voting_end, left, ...upload, done: ballotProofs.uploaded, total: ballotProofs.total };
  }

  // Everything else that is published. The result and the proofs below it come after the write to Ethereum.
  const files = { done: items.filter((i) => i.arweave_id).length + layers.uploaded, total: items.length + layers.total };
  let rest = { state: 'waiting' };
  if (publication.on_ethereum) rest = files.done === files.total ? { state: 'done', ...files } : { ...upload, ...files };
  // A file from before the closing may have failed too.
  else if (upload.state === 'failed' && proofs.state !== 'failed') rest = { ...upload, ...files };

  return [
    { key: 'registration', ...registration },
    { key: 'preparation', ...preparing },
    { key: 'voting_root', ...root },
    { key: 'voting', ...voting },
    { key: 'proofs', ...proofs },
    ...count(election, notes, failed('aggregate'), now),
    { key: 'result', state: signature(gates.result) },
    ethereum(election, notes, failed('chain_write'), now),
    { key: 'files', ...rest },
    { key: 'final', state: phase === 'final' ? 'done' : 'waiting' },
  ];
}

/** Whether a service is at work that the notes tell about: then they are asked for more often. */
export const working = (election) => isClosed(election) && election.phase !== 'final';

/**
 * What happened, newest first: the services' notes (`{ at, note, numbers }`, the numbers as the steps show them) and the
 * audit log's entries (`{ at, entry }`), at most `most`.
 */
export function events(notes, entries, most = 200) {
  const numbers = (n) => {
    if (n.total === null) return null;
    if (n.step !== 'count' || !['group', 'merging'].includes(n.event)) return { done: n.done, total: n.total };
    return parts(n)[n.event === 'group' ? 'groups' : 'merges'];
  };
  // Both lists come newest first. At the same second an entry of the log stands above: it is what a note led to.
  return [...entries.map((entry) => ({ at: entry.at, entry })), ...notes.map((note) => ({ at: note.at, note, numbers: numbers(note) }))]
    .sort((a, b) => b.at - a.at)
    .slice(0, most);
}

/** `seconds` as `{ hours, minutes, seconds }` for a text; never negative. */
export function clock(seconds) {
  const s = Math.max(0, Math.floor(seconds));
  return { hours: Math.floor(s / 3600), minutes: Math.floor((s % 3600) / 60), seconds: s % 60 };
}
