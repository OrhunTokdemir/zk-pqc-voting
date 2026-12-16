// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';
//
// A new device: the secret is made (or restored from its 24 words), the words are checked, the PIN is set.
// Nothing is stored before the PIN; a page closed earlier starts over with a new secret.

import { useState } from 'react';
import { useTranslations } from 'use-intl';
import { useDevice } from './device.jsx';
import { ActionForm, Field, Notice, PinFields, pins, saveFile, Screen } from './parts.jsx';

/** Words asked for after the voter wrote the phrase down or saved the file. */
const ASKED_WORDS = 3;

/**
 * The 24 words, and a button that saves them as a plain text file. The file holds only the words, so that its
 * content can be pasted into the restore screen as it is. It is not encrypted: the notice says what that means.
 */
export function Words({ words }) {
  const t = useTranslations('setup');
  return (
    <>
      <ol className="words" translate="no">
        {words.split(' ').map((word, i) => (
          <li key={i}>{word}</li>
        ))}
      </ol>
      <Notice kind="warning">{t('file_warning')}</Notice>
      <p>
        <button type="button" onClick={() => saveFile('recovery-words.txt', 'text/plain', `${words}\n`)}>
          {t('download')}
        </button>
      </p>
    </>
  );
}

/** `replace`: a stored secret exists and the voter agreed to lose it (forgotten PIN). */
export function Setup({ replace = false, onCancel }) {
  const t = useTranslations('setup');
  const { call, refreshStatus } = useDevice();
  const [step, setStep] = useState(replace ? { at: 'restore' } : { at: 'welcome' });

  if (step.at === 'welcome') {
    return (
      <Screen title={t('welcome')}>
        <p>{t('welcome_text')}</p>
        <ActionForm submit={t('create')} onSubmit={async () => setStep({ at: 'words', words: await call('create') })} />
        <p>
          <button type="button" className="link" onClick={() => setStep({ at: 'restore' })}>
            {t('have_words')}
          </button>
        </p>
      </Screen>
    );
  }
  if (step.at === 'words') {
    return (
      <Screen title={t('words')}>
        <p>{t('words_text')}</p>
        <Words words={step.words} />
        <Notice kind="warning">{t('words_warning')}</Notice>
        <ActionForm
          submit={t('wrote_down')}
          onSubmit={async () => setStep({ at: 'check', positions: await call('positions', ASKED_WORDS), words: step.words })}
        />
      </Screen>
    );
  }
  if (step.at === 'check') {
    return (
      <Screen title={t('check')} back={t('show_again')} onBack={() => setStep({ at: 'words', words: step.words })}>
        <p>{t('check_text')}</p>
        <ActionForm
          submit={t('check_submit')}
          onSubmit={async (values) => {
            const answers = step.positions.map((position) => ({ position, word: values[`word-${position}`].trim() }));
            if (!(await call('checkWords', answers))) throw new Error('words_differ');
            setStep({ at: 'pin' });
          }}
        >
          {step.positions.map((position) => (
            <Field
              key={position}
              label={t('word_number', { number: position + 1 })}
              name={`word-${position}`}
              autoCapitalize="none"
              spellCheck={false}
              required
            />
          ))}
        </ActionForm>
      </Screen>
    );
  }
  if (step.at === 'restore') {
    return (
      <Screen title={t('restore')} back={t('back')} onBack={replace ? onCancel : () => setStep({ at: 'welcome' })}>
        <p>{t('restore_text')}</p>
        {replace && <Notice kind="warning">{t('replace_warning')}</Notice>}
        <ActionForm
          submit={t('restore_submit')}
          danger={replace}
          onSubmit={async ({ words }) => {
            await call('restore', words, replace);
            setStep({ at: 'pin' });
          }}
        >
          <div className="field">
            <label htmlFor="words">{t('restore_label')}</label>
            <textarea id="words" name="words" rows={4} autoCapitalize="none" spellCheck={false} translate="no" required />
          </div>
        </ActionForm>
      </Screen>
    );
  }
  return (
    <Screen title={t('pin')}>
      <p>{t('pin_text')}</p>
      <ActionForm
        submit={t('pin_submit')}
        onSubmit={async (values) => {
          await call('setPin', pins(values));
          await refreshStatus();
        }}
      >
        <PinFields />
      </ActionForm>
    </Screen>
  );
}
