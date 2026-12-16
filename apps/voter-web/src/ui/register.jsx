// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';
//
// Registration with e-Devlet: the only step that names the voter, and the only request that carries K.

import { useState } from 'react';
import { useTranslations } from 'use-intl';
import { useDevice } from './device.jsx';
import { ActionForm, Code, Field, Notice, Screen } from './parts.jsx';

export function Register({ onDone, onBack }) {
  const t = useTranslations('register');
  const { call, refreshStatus, status } = useDevice();
  const [step, setStep] = useState({ at: 'login' });

  async function register(identity, password) {
    const fingerprint = await call('register', identity, password);
    setStep({ at: 'confirm', fingerprint });
  }

  if (step.at === 'confirm') {
    return (
      <Screen title={t('confirm')}>
        <p>{t('confirm_text')}</p>
        <p className="fingerprint" translate="no">
          <Code>{step.fingerprint}</Code>
        </p>
        <Notice kind="warning">{t('confirm_warning')}</Notice>
        <ActionForm
          submit={t('confirm_submit')}
          onSubmit={async () => {
            await refreshStatus();
            onDone();
          }}
        />
        <p>
          <button type="button" className="link" onClick={() => setStep({ at: 'differs' })}>
            {t('differs')}
          </button>
        </p>
      </Screen>
    );
  }
  if (step.at === 'differs') {
    return (
      <Screen title={t('differs_title')} back={t('back')} onBack={() => setStep({ at: 'login' })}>
        <Notice kind="danger">{t('differs_text')}</Notice>
      </Screen>
    );
  }
  if (step.at === 'replace') {
    return (
      <Screen title={t('replace')} back={t('back')} onBack={() => setStep({ at: 'login' })}>
        <Notice kind="warning">{t('replace_text')}</Notice>
        {/* The identity and the password are asked again: the page does not keep them. */}
        <ActionForm danger submit={t('replace_submit')} onSubmit={({ identity, password }) => register(identity, password)}>
          <Login t={t} />
        </ActionForm>
      </Screen>
    );
  }
  return (
    <Screen title={t('title')} back={t('back')} onBack={onBack}>
      <p>{t('text')}</p>
      <Notice>{t('mock')}</Notice>
      <p>
        {t('this_device')} <Code>{status.fingerprint}</Code>
      </p>
      <ActionForm
        submit={t('submit')}
        onSubmit={async ({ identity, password }) => {
          if ((await call('registrationStatus', identity, password)) === 'another') setStep({ at: 'replace' });
          else await register(identity, password);
        }}
      >
        <Login t={t} />
      </ActionForm>
    </Screen>
  );
}

function Login({ t }) {
  return (
    <>
      <Field label={t('identity')} hint={t('identity_hint')} name="identity" autoComplete="off" spellCheck={false} required />
      <Field label={t('password')} name="password" type="password" autoComplete="off" required />
    </>
  );
}
