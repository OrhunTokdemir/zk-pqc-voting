// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';
//
// Small parts that several screens of the panel use.

import { useEffect, useState } from 'react';
import { useFormatter, useTranslations } from 'use-intl';
import { preparation } from '../../../voter-web/src/core/groups.mjs';
import { ErrorNotice, Time } from '../../../voter-web/src/ui/parts.jsx';

/** Hours and minutes of a time today. */
export function Clock({ seconds }) {
  const format = useFormatter();
  const date = new Date(seconds * 1000);
  return <time dateTime={date.toISOString()}>{format.dateTime(date, { timeStyle: 'short' })}</time>;
}

/** What a screen shows of `useLive` besides the data: that it loads, or what went wrong. */
export function Loading({ live }) {
  const t = useTranslations('app');
  if (live.error) return <ErrorNotice code={live.error.message} detail={live.error.detail} />;
  return live.data ? null : <p aria-live="polite">{t('loading')}</p>;
}

/** `[[label, value], …]` as a definition list. */
export const Facts = ({ rows }) => (
  <dl>
    {rows.map(([label, value]) => (
      <div key={label}>
        <dt>{label}</dt>
        <dd>{value}</dd>
      </div>
    ))}
  </dl>
);

/** The five times of a schedule. */
export function Schedule({ schedule }) {
  const t = useTranslations('schedule');
  return (
    <Facts
      rows={['registration_cutoff', 'preparation_start', 'preparation_end', 'voting_start', 'voting_end'].map((key) => [
        t(key),
        <Time key={key} seconds={schedule[key]} />,
      ])}
    />
  );
}

/**
 * A horizontal bar for `value` of `whole`, with its exact numbers on hover. The same numbers stand as text
 * next to it on every screen, so a screen reader skips the bar.
 */
export function Bar({ value, whole, label }) {
  const format = useFormatter();
  const part = whole > 0 ? Math.min(1, value / whole) : 0;
  const tip = `${label}: ${format.number(value)} / ${format.number(whole)}`;
  return (
    <span className="bar" data-tip={tip} aria-hidden="true">
      <span style={{ width: `${part * 100}%` }} />
    </span>
  );
}

/** `part` of `whole` in percent with one decimal; a dash when there is no whole. */
export function usePercent() {
  const format = useFormatter();
  return (part, whole) => (whole > 0 ? format.number(part / whole, { style: 'percent', maximumFractionDigits: 1 }) : '–');
}

/** A candidate's picture from its base64 text, or the neutral drawing. The name always stands next to it. */
export function Portrait({ data }) {
  const [url, setUrl] = useState(null);
  useEffect(() => {
    if (!data) return undefined;
    const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
    // JPEG and PNG are all the server takes, and only a JPEG starts with this byte.
    const made = URL.createObjectURL(new Blob([bytes], { type: bytes[0] === 0xff ? 'image/jpeg' : 'image/png' }));
    setUrl(made);
    return () => URL.revokeObjectURL(made);
  }, [data]);
  if (data && url) return <img className="portrait" src={url} alt="" />;
  return (
    <svg className="portrait" viewBox="0 0 64 64" aria-hidden="true">
      <circle cx="32" cy="25" r="11" />
      <path d="M10 60c0-13 10-21 22-21s22 8 22 21z" />
    </svg>
  );
}

/** The phase's name as the server has it, but "preparation starts soon" between the cutoff and its start. */
export function usePhaseName() {
  const t = useTranslations('phase');
  return ({ phase, schedule }, now) => t(phase === 'preparation' && preparation(schedule, now) === 'before' ? 'before_preparation' : phase);
}
