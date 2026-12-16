// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useTranslations } from 'use-intl';
import { DeviceProvider, useDevice } from './device.jsx';
import { Election, Elections } from './elections.jsx';
import { LanguageProvider, useLanguage } from './i18n.jsx';
import { ErrorNotice, Screen } from './parts.jsx';
import { Register } from './register.jsx';
import { Result } from './result.jsx';
import { Settings } from './settings.jsx';
import { Setup } from './setup.jsx';
import { Unlock } from './unlock.jsx';
import { useViews } from './views.jsx';
import en from '../../messages/en.json';
import tr from '../../messages/tr.json';

const MESSAGES = { tr, en };

export default function App() {
  return (
    <LanguageProvider messages={MESSAGES}>
      <DeviceProvider>
        <Frame />
      </DeviceProvider>
    </LanguageProvider>
  );
}

function Frame() {
  const t = useTranslations('app');
  const { language, choose } = useLanguage();
  const { epoch } = useDevice();
  return (
    <>
      <div className="research" role="note">
        {t('unaudited')}
      </div>
      {/* Built anew after a lock: nothing that was on the screen stays. */}
      <Screens key={epoch} />
      <footer>
        <span>{t('project')}</span>
        <span>
          {['tr', 'en'].map((l) => (
            <button key={l} type="button" className="link" lang={l} aria-pressed={language === l} onClick={() => choose(l)}>
              {t(`language_${l}`)}
            </button>
          ))}
        </span>
      </footer>
    </>
  );
}

function Screens() {
  const t = useTranslations('app');
  const { status, fatal, refreshStatus, lock } = useDevice();
  const [views, go] = useViews({ at: 'elections' });

  if (fatal) {
    return (
      <Screen title={t('cannot_start')}>
        <ErrorNotice code={fatal} />
        {/* A worker that could not start does not start again by itself. */}
        <button type="button" className="primary" onClick={() => location.reload()}>
          {t('reload')}
        </button>
      </Screen>
    );
  }
  if (!status) {
    return (
      <main>
        <p aria-live="polite">{t('starting')}</p>
      </main>
    );
  }
  if (!status.hasRecord) return <Setup />;
  if (!status.unlocked) return <Unlock />;

  const back = () => history.back();
  const view = views.at(-1);
  return (
    <>
      <nav aria-label={t('menu')}>
        {view.at !== 'settings' && (
          <button type="button" className="link" onClick={() => go({ at: 'settings' })}>
            {t('settings')}
          </button>
        )}
        <button type="button" className="link" onClick={lock}>
          {t('lock')}
        </button>
      </nav>
      {view.at === 'elections' && <Elections open={(id) => go({ at: 'election', id })} go={(at) => go({ at })} />}
      {view.at === 'election' && <Election id={view.id} onBack={back} openResult={() => go({ at: 'result', id: view.id })} />}
      {view.at === 'result' && <Result id={view.id} onBack={back} />}
      {view.at === 'settings' && <Settings onBack={back} />}
      {view.at === 'register' && (
        <Register
          onBack={back}
          onDone={() => {
            void refreshStatus();
            back();
          }}
        />
      )}
    </>
  );
}
