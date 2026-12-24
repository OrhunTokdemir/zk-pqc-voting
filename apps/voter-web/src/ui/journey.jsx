// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';
//
// The voter's way through an election on the screen: its steps with their times, and the parts of what this device is
// doing right now. Which state a step has is decided in core/journey.mjs; here it gets its words, its mark and its bar.

import { useEffect, useState } from 'react';
import { useFormatter, useTranslations } from 'use-intl';
import { useDevice } from './device.jsx';
import { Time, useNow } from './parts.jsx';
import { complete, journey, operationParts, refreshes, repeat, SPREAD } from '../core/journey.mjs';

/** The steps that make or send a proof: in a BabyBear⁸ election they take longer (larger proofs, two buckets). */
const PROOF_STEPS = new Set(['permit_proof', 'permit', 'ballot_proof', 'ballot']);

/** Keeps the list fresh without the voter, while one of its elections may have moved on (core/journey.mjs). */
export function useFreshList(elections) {
  const { refreshElections } = useDevice();
  const now = useNow();
  const asks = elections?.some((e) => refreshes(e, now)) ?? false;
  useEffect(() => (asks ? repeat(refreshElections, Math.random() * SPREAD) : undefined), [asks, refreshElections]);
}

/**
 * The same for the open election. Returns `{ publication, follows }`: what is published of it while it is counted, and
 * whether the screen refreshes by itself now.
 */
export function useFollowed(election) {
  const { ask, refreshElections } = useDevice();
  const now = useNow();
  const [seen, setSeen] = useState({ id: null, publication: null });
  const { id, phase } = election ?? {};
  const follows = Boolean(election) && refreshes(election, now);
  const counting = phase === 'counting';
  useEffect(() => {
    if (!follows) return undefined;
    if (!counting) return repeat(refreshElections, Math.random() * SPREAD);
    return repeat(async () => {
      const publication = await ask('publication', id);
      setSeen({ id, publication });
      if (complete(publication)) await refreshElections();
    }, 0);
  }, [follows, counting, id, ask, refreshElections]);
  // What was known of another election says nothing about this one.
  return { publication: seen.id === id ? seen.publication : null, follows };
}

/** The steps from the registration to the result. `seen` is what `useFollowed` returned. */
export function Journey({ election, seen: { publication, follows } }) {
  const t = useTranslations('journey');
  const { operations, status } = useDevice();
  const now = useNow();
  const running = operations[election.id];
  const steps = journey(election, { registered: status.registered, running: running?.step ? running.op : null, publication }, now);
  return (
    <section>
      <h2>{t('title')}</h2>
      <ol className="stages way">
        {steps.map((step) => (
          <Step key={step.key} election={election} step={step} now={now} />
        ))}
      </ol>
      {follows && (
        <p>
          <small>{t('refreshes')}</small>
        </p>
      )}
    </section>
  );
}

function Step({ election, step: { key, state, word, done, total }, now }) {
  const t = useTranslations('journey');
  let said = `${key}_${state}`;
  // Found on a restored device: a ballot was counted, but this device did not send it.
  if (said === 'voting_done' && election.ballot.step === 'other') said = 'voting_other';
  // Its time has come, so "not yet" would be wrong.
  if (word === 'opening') said = 'voting_awaited';
  return (
    <li className={state} data-step={key}>
      <div>
        <div className="name">
          <strong>{t(key)}</strong>
          <span>{t.has(said) ? t(said) : t(state)}</span>
        </div>
        <When election={election} step={key} now={now} />
        {word && (
          <>
            {total !== undefined && <progress max={Math.max(1, total)} value={done} aria-label={t(`now_${word}`)} />}
            <small>
              {t(`now_${word}`)}
              {total !== undefined && <span className="numbers"> · {t('numbers', { done, total })}</span>}
            </small>
          </>
        )}
      </div>
    </li>
  );
}

/** The times of a step, as the schedule in force has them; for a running count, how long ago the voting closed. */
function When({ election: { phase, schedule, announced_preparation_end: announced }, step, now }) {
  const t = useTranslations('journey');
  const format = useFormatter();
  const range = (from, to) => format.dateTimeRange(new Date(from * 1000), new Date(to * 1000), { dateStyle: 'long', timeStyle: 'short' });
  if (step === 'registration') return <small>{t.rich('until', { time: () => <Time seconds={schedule.registration_cutoff} /> })}</small>;
  if (step === 'voting') return <small>{range(schedule.voting_start, schedule.voting_end)}</small>;
  if (step === 'counting' && phase === 'counting' && now >= schedule.voting_end) {
    return <small>{t('closed', { ago: format.relativeTime(new Date(schedule.voting_end * 1000), new Date(now * 1000)) })}</small>;
  }
  if (step !== 'preparation') return null;
  return (
    <small>
      {range(schedule.preparation_start, schedule.preparation_end)}
      {announced && <span> · {t.rich('ended_early', { time: () => <Time seconds={announced} /> })}</span>}
    </small>
  );
}

/** What this device is doing: every part of the operation, with how long it took. `wide`: a BabyBear⁸ election. */
export function Running({ operation, wide }) {
  const t = useTranslations('progress');
  const word = useTranslations('journey');
  // Read again every second, so that the seconds of the running part go on.
  useNow(1);
  return (
    <div className="progress">
      <p role="status">{t(operation.step)}</p>
      <ol className="stages parts">
        {operationParts(operation, Date.now()).map(({ part, state, seconds }) => (
          <li key={part} className={state}>
            <div className="name">
              <span>
                {t(part).replace(/…$/, '')}
                {/* The mark says it to whoever sees it. */}
                <span className="unseen"> ({word(state)})</span>
              </span>
              {seconds !== undefined && <span className="numbers">{t('seconds', { seconds })}</span>}
            </div>
          </li>
        ))}
      </ol>
      {wide && PROOF_STEPS.has(operation.step) && <small>{t('wide')}</small>}
      <small>{t('keep_open')}</small>
    </div>
  );
}
