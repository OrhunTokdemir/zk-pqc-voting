// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';
//
// The live view of one election: every step from the registration to the announcement with its state, how far it is
// and how long it has been going on, and below them what happened, newest first. Which state a step has is decided in
// core/live.mjs; here it only gets its words, its mark and its bar.

import { memo, useEffect, useState } from 'react';
import { useFormatter, useTranslations } from 'use-intl';
import { Time, useNow } from '../../../voter-web/src/ui/parts.jsx';
import { clock, events, liveSteps, working } from '../core/live.mjs';
import { What } from './audit.jsx';
import { useLive } from './panel.jsx';
import { Bar, Loading } from './pieces.jsx';

/** Seconds between two questions about an election whose services are at work. */
export const BUSY_REFRESH = 2;

/** How an event stands out from the others; the words say the same. */
const TONES = { failed: 'danger', silent: 'warning', retry: 'warning', at_limit: 'warning', finished: 'success' };

/** `audit` is the election's audit log as `useLive` gives it; `openJobs` leads to the failed jobs. */
export function Live({ election, id, audit, openJobs }) {
  const t = useTranslations('live');
  const live = useLive(`/v1/admin/elections/${id}/progress`, working(election) ? BUSY_REFRESH : undefined);
  const failed = useLive('/v1/admin/jobs/failed');
  return (
    <>
      <h2>{t('title')}</h2>
      <Loading live={live} />
      <Steps election={election} progress={live.data} jobs={failed.data?.jobs} openJobs={openJobs} />
      <h3>{t('events')}</h3>
      <Events notes={live.data?.entries} entries={audit.data?.entries} />
    </>
  );
}

/** The server's time in Unix seconds, ticking. The notes have times of its clock, and this computer's may differ. */
function useServerNow(progress) {
  const here = useNow(1);
  const [ahead, setAhead] = useState(0);
  useEffect(() => {
    if (progress) setAhead(progress.now - Math.floor(Date.now() / 1000));
  }, [progress]);
  return here + ahead;
}

/** The steps. Only they tick every second, so the list of events below is left alone. */
function Steps({ election, progress, jobs = [], openJobs }) {
  const now = useServerNow(progress);
  return (
    <ol className="stages live">
      {liveSteps(election, progress?.entries ?? [], jobs, now).map((step) => (
        <Step key={step.key} step={step} now={now} openJobs={openJobs} />
      ))}
    </ol>
  );
}

function Step({ step, now, openJobs }) {
  const t = useTranslations('live');
  const doing = useTranslations('doing');
  const duration = useDuration();
  const { key, state, done, total, since, left, until, word } = step;
  const name = t(`step_${key}`);
  const time = { time: () => <Time seconds={until} /> };
  const counted = total !== undefined && state !== 'waiting';
  const goesOn = state === 'running' || state === 'stuck';

  let text = word ? doing(word) : null;
  if (text === null) text = until !== undefined && state === 'waiting' ? t.rich('from', time) : until !== undefined && state === 'yours' ? t.rich('before', time) : t(state);
  const times = [
    // A step of the schedule has an end that is known; the others say how long they have been going on.
    goesOn && until !== undefined && t('until', { duration: duration(until - now) }),
    goesOn && until === undefined && since !== undefined && t('since', { duration: duration(now - since) }),
    left !== undefined && t('about', { duration: duration(left) }),
  ].filter(Boolean);
  return (
    <li className={state} data-step={key}>
      <div>
        <div className="name">
          <strong>{name}</strong>
          {counted && <span className="numbers">{t('numbers', { done, total })}</span>}
        </div>
        {counted && state !== 'done' && <Bar value={done} whole={total} label={name} />}
        <small>
          {text}
          {times.map((part) => (
            <span key={part}> · {part}</span>
          ))}
        </small>
        {state === 'failed' && (
          <button type="button" className="link" onClick={openJobs}>
            {t('open_jobs')}
          </button>
        )}
      </div>
    </li>
  );
}

/** A length of time in its two largest units. */
function useDuration() {
  const t = useTranslations('live');
  return (seconds) => {
    const parts = clock(seconds);
    return t(parts.hours > 0 ? 'hours' : parts.minutes > 0 ? 'minutes' : 'seconds', parts);
  };
}

/** What happened: a list that scrolls by itself, so that the page keeps its place while it grows. */
const Events = memo(function Events({ notes = [], entries = [] }) {
  const t = useTranslations('live');
  const format = useFormatter();
  const rows = events(notes, entries);
  if (rows.length === 0) return <p>{t('no_events')}</p>;
  return (
    <div className="events" role="log" aria-label={t('events')} tabIndex={0}>
      <ol>
        {rows.map(({ at, note, entry, numbers }) => {
          const date = new Date(at * 1000);
          return (
            <li key={note ? `n${note.id}` : `a${entry.id}`} className={note && TONES[note.event]}>
              <time dateTime={date.toISOString()}>{format.dateTime(date, { dateStyle: 'short', timeStyle: 'medium' })}</time>
              <span>{note ? <Happened note={note} numbers={numbers} /> : <What entry={entry} />}</span>
            </li>
          );
        })}
      </ol>
    </div>
  );
});

/** One note in words. */
function Happened({ note, numbers }) {
  const t = useTranslations('happened');
  const kind = useTranslations('kind');
  const word = `${note.step}_${note.event}`;
  // A word this build does not know (a newer service) is still shown.
  if (!t.has(word)) return word;
  const what = note.item && (kind.has(note.item) ? kind(note.item) : note.item);
  return t(numbers && t.has(`${word}_of`) ? `${word}_of` : word, { what, ...numbers });
}
