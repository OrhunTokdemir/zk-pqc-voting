// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useTranslations } from 'use-intl';
import { grouped, nextDate } from '../../../voter-web/src/core/groups.mjs';
import { Field, Screen, Time, useNow } from '../../../voter-web/src/ui/parts.jsx';
import { matches, MOST_LISTED, passes, SHOWN } from '../core/overview.mjs';
import { inForce, waiting } from '../core/steps.mjs';
import { useLive } from './panel.jsx';
import { Loading, usePhaseName } from './pieces.jsx';

/** The list before anything is typed. The search lives above this screen, so that "back" finds it again. */
export const NO_SEARCH = { typed: '', show: 'all' };

/**
 * Every draft and election under its heading, searched and filtered in the browser.
 *
 * @param search     `{ typed, show }`
 * @param setSearch  changes it
 */
export function Elections({ go, search, setSearch }) {
  const t = useTranslations('elections');
  const group = useTranslations('group');
  const drafts = useLive('/v1/admin/drafts');
  const elections = useLive('/v1/admin/elections');
  const now = useNow();
  const { typed, show } = search;
  const ready = drafts.data && elections.data;
  // A draft waits for a signature too.
  const shownDrafts = (['all', 'waiting'].includes(show) ? drafts.data?.drafts : null)?.filter((d) => matches(d, typed)) ?? [];
  const shown = (elections.data?.elections ?? []).map((e) => ({ ...e, schedule: inForce(e) })).filter((e) => passes(e, show, now) && matches(e, typed));
  const empty = ready && shown.length + shownDrafts.length === 0;
  const any = ready && elections.data.elections.length + drafts.data.drafts.length > 0;
  return (
    <Screen title={t('title')}>
      <button type="button" className="primary" onClick={() => go({ at: 'wizard' })}>
        {t('new')}
      </button>
      <div className="filters" role="search">
        <Field label={t('search')} hint={t('search_hint')} type="search" value={typed} onChange={(e) => setSearch({ ...search, typed: e.target.value })} />
        <div className="field">
          <label htmlFor="show">{t('show')}</label>
          <select id="show" value={show} onChange={(e) => setSearch({ ...search, show: e.target.value })}>
            {SHOWN.map((s) => (
              <option key={s} value={s}>
                {t(`show_${s}`)}
              </option>
            ))}
          </select>
        </div>
      </div>
      <Loading live={drafts.error ? drafts : elections} />
      {empty && <p role="status">{t(any ? 'not_found' : 'none')}</p>}
      {elections.data?.elections.length >= MOST_LISTED && <p>{t('most', { most: MOST_LISTED })}</p>}
      {shownDrafts.length > 0 && (
        <section>
          <h2>{t('drafts')}</h2>
          <ul className="cards">
            {shownDrafts.map((d) => (
              <li key={d.election_id}>
                <DraftCard draft={d} go={go} />
              </li>
            ))}
          </ul>
        </section>
      )}
      {grouped(shown, now).map(([key, all]) => (
        <section key={key}>
          <h2>{group(key)}</h2>
          <ul className="cards">
            {all.map((e) => (
              <li key={e.election_id}>
                <ElectionCard election={e} now={now} go={go} />
              </li>
            ))}
          </ul>
        </section>
      ))}
    </Screen>
  );
}

export function DraftCard({ draft, go }) {
  const t = useTranslations('elections');
  return (
    <button type="button" className="card" onClick={() => go({ at: 'draft', id: draft.election_id })}>
      <strong>{draft.name}</strong>
      <span className="phase waiting">{t('draft_waits')}</span>
      <small>
        {t('created')}: <Time seconds={draft.created_at} />
      </small>
    </button>
  );
}

/** `election.schedule` is the one in force. */
export function ElectionCard({ election, now, go }) {
  const t = useTranslations('elections');
  const schedule = useTranslations('schedule');
  const sign = useTranslations('sign');
  const phaseName = usePhaseName();
  const next = nextDate(election, now);
  return (
    <button type="button" className="card" onClick={() => go({ at: 'election', id: election.election_id })}>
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
