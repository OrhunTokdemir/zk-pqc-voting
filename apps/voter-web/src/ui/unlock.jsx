// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useEffect, useState } from 'react';
import { useTranslations } from 'use-intl';
import { useDevice } from './device.jsx';
import { ActionForm, Field, Notice, Screen } from './parts.jsx';
import { Setup } from './setup.jsx';

export function Unlock() {
  const t = useTranslations('unlock');
  const { call, refreshStatus, status, idle } = useDevice();
  const [forgotten, setForgotten] = useState(false);
  // Seconds left of the wait after wrong PINs, counted down on the screen; the worker decides.
  const [left, setLeft] = useState(0);
  useEffect(() => {
    const end = Date.now() + status.waitMs;
    const show = () => setLeft(Math.max(0, Math.ceil((end - Date.now()) / 1000)));
    show();
    const timer = setInterval(show, 1000);
    return () => clearInterval(timer);
  }, [status]);

  if (forgotten) return <Setup replace onCancel={() => setForgotten(false)} />;
  return (
    <Screen title={t('title')}>
      {idle && <Notice>{t('idle')}</Notice>}
      <p>{t('text')}</p>
      {left > 0 && <Notice kind="warning">{t('wait', { seconds: left })}</Notice>}
      <ActionForm
        submit={t('submit')}
        onSubmit={async ({ pin }) => {
          try {
            await call('unlock', pin);
          } finally {
            await refreshStatus();
          }
        }}
      >
        <Field label={t('pin')} name="pin" type="password" autoComplete="current-password" required autoFocus />
      </ActionForm>
      <p>
        <button type="button" className="link" onClick={() => setForgotten(true)}>
          {t('forgotten')}
        </button>
      </p>
    </Screen>
  );
}
