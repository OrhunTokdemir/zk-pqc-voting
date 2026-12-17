// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useTranslations } from 'use-intl';
import { grouped, nextDate } from '../../../voter-web/src/core/groups.mjs';
import { Screen, Time, useNow } from '../../../voter-web/src/ui/parts.jsx';
import { inForce, waiting } from '../core/steps.mjs';
import { useLive } from './panel.jsx';
import { Loading, usePhaseName } from './pieces.jsx';

/** The first screen: what waits for a signature of the administration, then every election under three headings. */
export function Elections({ go }) {
  const t = useTranslations('elections');
  const group = useTranslations('group');
  const drafts = useLive('/v1/admin/drafts');
  const elections = useLive('/v1/admin/elections');
  const now = useNow();
  const listed = elections.data?.elections.map((e) => ({ ...e, schedule: inForce(e) }));
  const mine = listed?.filter((e) => waiting(e).length > 0) ?? [];
  const waits = (drafts.data?.drafts.length ?? 0) + mine.length;
  return (
    <Screen title={t('title')}>
      <button type="button" className="primary" onClick={() => go({ at: 'wizard' })}>
        {t('new')}
      </button>
      <Loading live={drafts} />
      {waits > 0 && (
        <section>
          <h2>{t('for_you')}</h2>
          <ul className="cards">
            {mine.map((e) => (
              <li key={e.election_id}>
                <Card election={e} now={now} open={() => go({ at: 'election', id: e.election_id })} />
              </li>
            ))}
            {drafts.data?.drafts.map((d) => (
              <li key={d.election_id}>
                <button type="button" className="card" onClick={() => go({ at: 'draft', id: d.election_id })}>
                  <strong>{d.name}</strong>
                  <span className="phase waiting">{t('draft_waits')}</span>
                  <small>
                    {t('created')}: <Time seconds={d.created_at} />
                  </small>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
      {!drafts.error && <Loading live={elections} />}
      {listed?.length === 0 && <p>{t('none')}</p>}
      {grouped(listed?.filter((e) => !mine.includes(e)) ?? [], now).map(([key, all]) => (
        <section key={key}>
          <h2>{group(key)}</h2>
          <ul className="cards">
            {all.map((e) => (
              <li key={e.election_id}>
                <Card election={e} now={now} open={() => go({ at: 'election', id: e.election_id })} />
              </li>
            ))}
          </ul>
        </section>
      ))}
    </Screen>
  );
}

function Card({ election, now, open }) {
  const t = useTranslations('elections');
  const schedule = useTranslations('schedule');
  const sign = useTranslations('sign');
  const phaseName = usePhaseName();
  const next = nextDate(election, now);
  return (
    <button type="button" className="card" onClick={open}>
      <strong>{election.name}</strong>
      <span className={`phase ${election.phase}`}>{phaseName(election, now)}</span>
      {waiting(election).map((kind) => (
        <span key={kind} className="phase waiting">
          {t('waits_for', { what: sign(`kind_${kind}`) })}
        </span>
      ))}
      {next && (
        <small>
          {schedule(next.key)}: <Time seconds={next.at} />
        </small>
      )}
    </button>
  );
}
