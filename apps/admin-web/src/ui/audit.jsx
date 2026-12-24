// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';
//
// The audit log: as a screen of its own with filters, and as the timeline of one election. It shows what the
// administration and the system did. What voters do is not recorded with a time anywhere, so neither can show it.

import { useEffect, useState } from 'react';
import { useTranslations } from 'use-intl';
import { Code, ErrorNotice, Screen, Time } from '../../../voter-web/src/ui/parts.jsx';
import { ACTIONS, addNewest, addOlder, auditPath, timeline } from '../core/history.mjs';
import { useLive, usePanel } from './panel.jsx';
import { Loading } from './pieces.jsx';

/** One entry in words, with the few public facts it carries. */
export function What({ entry }) {
  const t = useTranslations('audit');
  const phase = useTranslations('phase');
  const jobs = useTranslations('jobs');
  const { action, detail } = entry;
  if (action === 'phase_change' && phase.has(detail.phase)) return t('phase', { phase: phase(detail.phase) });
  const name = t.has(`action_${action}`) ? t(`action_${action}`) : action;
  if (action === 'end_preparation' && Number(detail.ends_at)) {
    return (
      <>
        {name} <small>({t.rich('ends_at', { time: () => <Time seconds={Number(detail.ends_at)} /> })})</small>
      </>
    );
  }
  if (action === 'requeue_job') {
    const kind = jobs.has(`kind_${detail.kind}`) ? jobs(`kind_${detail.kind}`) : detail.kind;
    return (
      <>
        {name} <small>({[kind, detail.last_error].filter(Boolean).join(' · ')})</small>
      </>
    );
  }
  return name;
}

/** Who did it: the system by itself, this administration, or another key (then its fingerprint). */
function Who({ actor }) {
  const t = useTranslations('audit');
  const { session } = usePanel();
  if (actor === null) return t('system');
  return actor === session.admin_key ? t('admin') : <Code>{actor}</Code>;
}

/**
 * The screen. `filter` is `{ election, action }`, each a value or empty; it lives above this screen, so that
 * "back" finds it again.
 */
export function Audit({ go, filter, setFilter }) {
  const t = useTranslations('audit');
  const elections = useLive('/v1/admin/elections', 60);
  const listed = elections.data?.elections ?? [];
  const name = (id) => listed.find((e) => e.election_id === id)?.name;
  const { election, action } = filter;
  return (
    <Screen title={t('title')}>
      <p>{t('text')}</p>
      <div className="filters">
        <div className="field">
          <label htmlFor="election">{t('election')}</label>
          <select id="election" value={election} onChange={(e) => setFilter({ ...filter, election: e.target.value })}>
            <option value="">{t('every_election')}</option>
            {/* The chosen one may be a draft, or not be loaded yet. */}
            {election && !name(election) && <option value={election}>{election}</option>}
            {listed.map((e) => (
              <option key={e.election_id} value={e.election_id}>
                {e.name}
              </option>
            ))}
          </select>
        </div>
        <div className="field">
          <label htmlFor="action">{t('action')}</label>
          <select id="action" value={action} onChange={(e) => setFilter({ ...filter, action: e.target.value })}>
            <option value="">{t('every_action')}</option>
            {ACTIONS.map((a) => (
              <option key={a} value={a}>
                {t(`action_${a}`)}
              </option>
            ))}
          </select>
        </div>
      </div>
      {/* Another filter is another list: nothing of the one before stays. */}
      <Entries key={auditPath(filter)} filter={filter} name={name} go={go} />
    </Screen>
  );
}

function Entries({ filter, name, go }) {
  const t = useTranslations('audit');
  const { ask } = usePanel();
  const live = useLive(auditPath(filter));
  const [known, setKnown] = useState(null);
  const [error, setError] = useState(null);
  const [loading, setLoading] = useState(false);
  useEffect(() => {
    if (live.data) setKnown((k) => addNewest(k, live.data));
  }, [live.data]);

  async function older() {
    setLoading(true);
    setError(null);
    try {
      const page = await ask(auditPath({ ...filter, before: known.entries.at(-1).id }));
      setKnown((k) => addOlder(k, page));
    } catch (e) {
      setError(e);
    }
    setLoading(false);
  }
  return (
    <>
      <Loading live={live} />
      {known?.entries.length === 0 && <p>{t('none')}</p>}
      {known?.entries.length > 0 && (
        <div className="scroll">
          <table>
            <thead>
              <tr>
                <th scope="col">{t('at')}</th>
                <th scope="col">{t('what')}</th>
                <th scope="col">{t('who')}</th>
                <th scope="col">{t('election')}</th>
              </tr>
            </thead>
            <tbody>
              {known.entries.map((entry) => (
                <tr key={entry.id}>
                  <td><Time seconds={entry.at} /></td>
                  <td><What entry={entry} /></td>
                  <td><Who actor={entry.actor} /></td>
                  <td><Which id={entry.election_id} name={name(entry.election_id)} go={go} /></td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      <ErrorNotice code={error?.message} detail={error?.detail} />
      {known?.more && (
        <button type="button" onClick={older} disabled={loading} aria-busy={loading}>
          {t('older')}
        </button>
      )}
    </>
  );
}

/** The election of an entry: a way to it if it is published, else its id (a draft may be gone already). */
function Which({ id, name, go }) {
  if (!id) return '–';
  if (!name) return <Code>{id}</Code>;
  return (
    <button type="button" className="link" onClick={() => go({ at: 'election', id })}>
      {name}
    </button>
  );
}

/**
 * One election from its draft to its last day: what happened, then what is still to come. `live` is its audit log as
 * `useLive` gives it.
 */
export function Timeline({ election, live, now, openAudit }) {
  const t = useTranslations('audit');
  const schedule = useTranslations('schedule');
  return (
    <>
      <h2>{t('timeline')}</h2>
      <Loading live={live} />
      {live.data && (
        <ol className="timeline">
          {timeline(live.data.entries, election, now).map(({ at, entry, key }) => (
            <li key={entry?.id ?? key} className={entry ? 'done' : 'planned'}>
              <Time seconds={at} />
              <span>{entry ? <What entry={entry} /> : t('planned', { what: schedule(key) })}</span>
            </li>
          ))}
        </ol>
      )}
      <button type="button" className="link" onClick={openAudit}>
        {t(live.data?.more ? 'open_more' : 'open')}
      </button>
    </>
  );
}
