// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useState } from 'react';
import { useTranslations } from 'use-intl';
import { useDevice } from './device.jsx';
import { ActionForm, Code, Field, Notice, PinFields, pins, Screen } from './parts.jsx';
import { Words } from './setup.jsx';

export function Settings({ onBack }) {
  const t = useTranslations('settings');
  const { call, status } = useDevice();
  const [words, setWords] = useState(null);
  const [changed, setChanged] = useState(0);
  return (
    <Screen title={t('title')} back={t('back')} onBack={onBack}>
      <p>
        {t('fingerprint')} <Code>{status.fingerprint}</Code>
      </p>
      <h2>{t('change_pin')}</h2>
      {changed > 0 && <Notice kind="success">{t('pin_changed')}</Notice>}
      {/* A new key empties the fields after a change. */}
      <ActionForm
        key={changed}
        submit={t('change_pin')}
        onSubmit={async (values) => {
          await call('changePin', values.current, pins(values));
          setChanged((n) => n + 1);
        }}
      >
        <Field label={t('current_pin')} name="current" type="password" autoComplete="current-password" required />
        <PinFields />
      </ActionForm>
      <h2>{t('words')}</h2>
      {words ? (
        <>
          <Words words={words} />
          <button type="button" onClick={() => setWords(null)}>
            {t('hide_words')}
          </button>
        </>
      ) : (
        <>
          <p>{t('words_text')}</p>
          <ActionForm submit={t('show_words')} onSubmit={async ({ pin }) => setWords(await call('words', pin))}>
            <Field label={t('current_pin')} name="pin" type="password" autoComplete="current-password" required />
          </ActionForm>
        </>
      )}
    </Screen>
  );
}
