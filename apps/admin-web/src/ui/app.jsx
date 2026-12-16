// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useTranslations } from 'use-intl';
import { LanguageProvider, useLanguage } from '../../../voter-web/src/ui/i18n.jsx';
import { ErrorNotice, Screen } from '../../../voter-web/src/ui/parts.jsx';
import { useViews } from '../../../voter-web/src/ui/views.jsx';
import en from '../../messages/en.json';
import tr from '../../messages/tr.json';
import { ZONE } from '../core/times.mjs';
import { Draft } from './draft.jsx';
import { Election } from './election.jsx';
import { Elections } from './elections.jsx';
import { FailedJobs } from './jobs.jsx';
import { Keys } from './keys.jsx';
import { PanelProvider, usePanel } from './panel.jsx';
import { Clock } from './pieces.jsx';
import { Result } from './result.jsx';
import { Wallets } from './wallets.jsx';
import { Wizard } from './wizard.jsx';

const MESSAGES = { tr, en };
/** The screens the menu leads to. */
const MENU = ['elections', 'wallets', 'keys', 'jobs'];

export default function App() {
  return (
    <LanguageProvider messages={MESSAGES} zone={ZONE}>
      <PanelProvider>
        <Frame />
      </PanelProvider>
    </LanguageProvider>
  );
}

function Frame() {
  const t = useTranslations('app');
  const { language, choose } = useLanguage();
  const { session } = usePanel();
  return (
    <>
      <div className="research" role="note">
        {t('unaudited')}
      </div>
      {session === undefined && (
        <main>
          <p aria-live="polite">{t('starting')}</p>
        </main>
      )}
      {session === null && <Login />}
      {session && <Screens />}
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

/** Without a session: where a new link comes from. The page can neither ask for a password nor start a login. */
function Login() {
  const t = useTranslations('login');
  const { error } = usePanel();
  return (
    <Screen title={t('title')}>
      <ErrorNotice code={error?.message} detail={error?.detail} />
      <p>{t('text')}</p>
      <p>{t('safe')}</p>
    </Screen>
  );
}

function Screens() {
  const t = useTranslations('app');
  const { session, logout } = usePanel();
  const [views, go] = useViews({ at: 'elections' });
  const view = views.at(-1);
  const back = () => history.back();
  return (
    <>
      <nav aria-label={t('menu')}>
        {MENU.map((at) => (
          <button key={at} type="button" className="link" aria-current={view.at === at ? 'page' : undefined} onClick={() => view.at !== at && go({ at })}>
            {t(at)}
          </button>
        ))}
        <button type="button" className="link" onClick={logout}>
          {t('logout')}
        </button>
        <span className="key-state">
          {session.key_until ? t.rich('key_open', { time: () => <Clock seconds={session.key_until} /> }) : t('key_locked')}
        </span>
      </nav>
      {/* The key makes each visit a new screen: nothing of the one before stays in its fields. */}
      <div className="screen" key={views.length}>
        {view.at === 'elections' && <Elections go={go} />}
        {view.at === 'wizard' && <Wizard onBack={back} onCreated={(id) => go({ at: 'draft', id })} />}
        {view.at === 'draft' && <Draft id={view.id} onBack={back} openElection={() => go({ at: 'election', id: view.id })} />}
        {view.at === 'election' && <Election id={view.id} onBack={back} openResult={() => go({ at: 'result', id: view.id })} />}
        {view.at === 'result' && <Result id={view.id} onBack={back} />}
        {view.at === 'wallets' && <Wallets />}
        {view.at === 'keys' && <Keys />}
        {view.at === 'jobs' && <FailedJobs />}
      </div>
    </>
  );
}
