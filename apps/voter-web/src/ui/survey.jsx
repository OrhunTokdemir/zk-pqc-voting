// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useState } from 'react';
import { useTranslations } from 'use-intl';
import { useDevice } from './device.jsx';
import { ErrorNotice, Notice } from './parts.jsx';

/**
 * The survey after the result, for the owner of a counted ballot: was it counted as cast? The answer goes
 * through the relay with a proof that only this device can make; the first answer stands, and the server
 * publishes only the totals. Nothing of it is stored on the device. It is on the election's own screen and on
 * the result's: whoever answers twice is told which answer stands.
 */
export function Survey({ election: { id, phase, ballot } }) {
  const t = useTranslations('survey');
  const { call } = useDevice();
  const [state, setState] = useState({ running: false, outcome: null, error: null });
  async function send(answer) {
    setState({ running: true, outcome: null, error: null });
    try {
      setState({ running: false, outcome: await call('survey', id, answer), error: null });
    } catch (e) {
      setState({ running: false, outcome: null, error: e.message });
    }
  }
  // The server takes answers once the result is final, and only for a ballot that was counted.
  if (phase !== 'final' || (ballot.step !== 'counted' && ballot.step !== 'other')) return null;
  const { running, outcome, error } = state;
  return (
    <section className="survey">
      <h2>{t('title')}</h2>
      <p>{t('question')}</p>
      <p>
        <small>{t('private')}</small>
      </p>
      {outcome ? (
        <Notice kind={outcome.answer === 'dispute' ? 'warning' : 'success'}>
          {outcome.first ? t(`answered_${outcome.answer}`) : t('already', { answer: t(`name_${outcome.answer}`) })}
        </Notice>
      ) : (
        // Both answers look the same: the page must not lean towards one of them.
        <p className="actions">
          <button type="button" disabled={running} onClick={() => send('confirm')}>
            {t('confirm')}
          </button>
          <button type="button" disabled={running} onClick={() => send('dispute')}>
            {t('dispute')}
          </button>
        </p>
      )}
      {running && <p aria-live="polite">{t('sending')}</p>}
      <ErrorNotice code={error} />
    </section>
  );
}
