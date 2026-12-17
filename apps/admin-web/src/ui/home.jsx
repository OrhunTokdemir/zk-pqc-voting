// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useTranslations } from 'use-intl';
import { Notice, Screen, Time, useNow } from '../../../voter-web/src/ui/parts.jsx';
import { alerts, nextDates } from '../core/overview.mjs';
import { inForce, waiting } from '../core/steps.mjs';
import { DraftCard, ElectionCard } from './elections.jsx';
import { useLive } from './panel.jsx';
import { Loading } from './pieces.jsx';

/** The first screen: what needs attention, what waits for a signature, and the next dates of all elections. */
export function Home({ go }) {
  const t = useTranslations('home');
  const list = useTranslations('elections');
  const schedule = useTranslations('schedule');
  const now = useNow();
  const drafts = useLive('/v1/admin/drafts');
  const elections = useLive('/v1/admin/elections');
  const jobs = useLive('/v1/admin/jobs/failed');
  // The server reads the nodes at most every 30 seconds.
  const wallets = useLive('/v1/admin/wallets', 30);

  const listed = elections.data?.elections;
  const mine = listed?.filter((e) => waiting(e).length > 0) ?? [];
  const found = alerts({ drafts: drafts.data?.drafts, elections: listed, wallets: wallets.data?.wallets, jobs: jobs.data?.jobs }, now);
  const dates = nextDates(listed ?? [], now);
  const all = [drafts, elections, jobs, wallets];
  return (
    <Screen title={t('title')}>
      <button type="button" className="primary" onClick={() => go({ at: 'wizard' })}>
        {list('new')}
      </button>
      <Loading live={drafts.error ? drafts : elections} />
      {/* What could not be read is said: silence would look like "nothing is wrong". */}
      {[['jobs', jobs], ['wallets', wallets]].map(([key, live]) => live.error && <Notice key={key} kind="warning">{t(`unread_${key}`)}</Notice>)}
      {found.map((alert) => (
        <Alert key={`${alert.key}-${alert.go.id ?? alert.role ?? ''}`} alert={alert} go={go} />
      ))}
      {found.length === 0 && all.every((live) => live.data && !live.error) && <p>{t('no_alerts')}</p>}

      {mine.length + (drafts.data?.drafts.length ?? 0) > 0 && (
        <section>
          <h2>{t('for_you')}</h2>
          <ul className="cards">
            {mine.map((e) => (
              <li key={e.election_id}>
                <ElectionCard election={{ ...e, schedule: inForce(e) }} now={now} go={go} />
              </li>
            ))}
            {drafts.data?.drafts.map((d) => (
              <li key={d.election_id}>
                <DraftCard draft={d} go={go} />
              </li>
            ))}
          </ul>
        </section>
      )}

      {dates.length > 0 && (
        <section>
          <h2>{t('dates')}</h2>
          <ul className="dates">
            {dates.map((d) => (
              <li key={d.id}>
                <Time seconds={d.at} />
                <span>
                  {schedule(d.key)}:{' '}
                  <button type="button" className="link" onClick={() => go({ at: 'election', id: d.id })}>
                    {d.name}
                  </button>
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}
      <p>
        <button type="button" onClick={() => go({ at: 'elections' })}>
          {t('all')}
        </button>
      </p>
    </Screen>
  );
}

function Alert({ alert, go }) {
  const t = useTranslations('home');
  const wallets = useTranslations('wallets');
  const { key, kind, role, at } = alert;
  const values = {
    name: alert.name ?? '',
    count: alert.count ?? 0,
    role: wallets.has(`role_${role}`) ? wallets(`role_${role}`) : (role ?? ''),
    time: () => <Time seconds={at} />,
  };
  return (
    <Notice kind={kind}>
      <p>{t.rich(`alert_${key}`, values)}</p>
      <button type="button" className="link" onClick={() => go(alert.go)}>
        {t(`go_${alert.go.at}`)}
      </button>
    </Notice>
  );
}
