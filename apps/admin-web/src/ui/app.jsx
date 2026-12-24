// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useState } from 'react';
import { useTranslations } from 'use-intl';
import { LanguageProvider, useLanguage } from '../../../voter-web/src/ui/i18n.jsx';
import { ErrorNotice, Screen } from '../../../voter-web/src/ui/parts.jsx';
import { useViews } from '../../../voter-web/src/ui/views.jsx';
import en from '../../messages/en.json';
import tr from '../../messages/tr.json';
import { ZONE } from '../core/times.mjs';
import { Audit } from './audit.jsx';
import { Draft } from './draft.jsx';
import { Election } from './election.jsx';
import { Elections, NO_SEARCH } from './elections.jsx';
import { Home } from './home.jsx';
import { FailedJobs } from './jobs.jsx';
import { Keys } from './keys.jsx';
import { PanelProvider, usePanel } from './panel.jsx';
import { Clock } from './pieces.jsx';
import { Report, Reports } from './reports.jsx';
import { Result } from './result.jsx';
import { SignProvider } from './sign.jsx';
import { Wallets } from './wallets.jsx';
import { Wizard } from './wizard.jsx';

const MESSAGES = { tr, en };
/** The screens the menu leads to. */
const MENU = ['home', 'elections', 'reports', 'audit', 'wallets', 'keys', 'jobs'];
/** The menu's screen that the other screens belong to: it stays marked while one of them is open. */
const PART_OF = { wizard: 'elections', draft: 'elections', election: 'elections', result: 'elections', report: 'reports' };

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
  const [views, go] = useViews({ at: 'home' });
  const [search, setSearch] = useState(NO_SEARCH);
  const [filter, setFilter] = useState({ election: '', action: '' });
  const view = views.at(-1);
  // Where "back" leads: the menu's screens have a name, the others are just the screen before.
  const before = views.at(-2)?.at;
  const way = { back: t(MENU.includes(before) ? before : 'back'), onBack: () => history.back() };
  return (
    <>
      <nav aria-label={t('menu')}>
        <div>
          {MENU.map((at) => (
            <button
              key={at}
              type="button"
              className="link"
              aria-current={view.at === at ? 'page' : PART_OF[view.at] === at ? 'true' : undefined}
              onClick={() => view.at !== at && go({ at })}
            >
              {t(at)}
            </button>
          ))}
        </div>
        <div className="session">
          <span className="key-state">
            {session.key_until ? t.rich('key_open', { time: () => <Clock seconds={session.key_until} /> }) : t('key_locked')}
          </span>
          <button type="button" className="link" onClick={logout}>
            {t('logout')}
          </button>
        </div>
      </nav>
      {/* The key makes each visit a new screen: nothing of the one before stays in its fields. */}
      <div className="screen" key={views.length}>
        <SignProvider>
          {view.at === 'home' && <Home go={go} />}
          {view.at === 'elections' && <Elections go={go} search={search} setSearch={setSearch} />}
          {view.at === 'wizard' && <Wizard {...way} copy={view.copy} onCreated={(id) => go({ at: 'draft', id })} />}
          {view.at === 'draft' && (
            <Draft {...way} id={view.id} copy={() => go({ at: 'wizard', copy: view.id })} openElection={() => go({ at: 'election', id: view.id })} />
          )}
          {view.at === 'election' && (
            <Election
              {...way}
              id={view.id}
              copy={() => go({ at: 'wizard', copy: view.id })}
              openResult={() => go({ at: 'result', id: view.id })}
              openJobs={() => go({ at: 'jobs' })}
              openAudit={() => {
                setFilter({ election: view.id, action: '' });
                go({ at: 'audit' });
              }}
            />
          )}
          {view.at === 'result' && <Result id={view.id} onBack={way.onBack} />}
          {view.at === 'audit' && <Audit go={go} filter={filter} setFilter={setFilter} />}
          {view.at === 'reports' && <Reports go={go} />}
          {view.at === 'report' && <Report {...way} id={view.id} />}
          {view.at === 'wallets' && <Wallets />}
          {view.at === 'keys' && <Keys />}
          {view.at === 'jobs' && <FailedJobs go={go} />}
        </SignProvider>
      </div>
    </>
  );
}
