// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useState } from 'react';
import { useFormatter, useTranslations } from 'use-intl';
import { ErrorNotice, Screen } from '../../../voter-web/src/ui/parts.jsx';
import { atLimit } from '../core/overview.mjs';
import { useLive, usePanel } from './panel.jsx';
import { Loading } from './pieces.jsx';

/** Work that failed as often as it may and waits for a decision. A proof check names its election only. */
export function FailedJobs({ go }) {
  const t = useTranslations('jobs');
  const format = useFormatter();
  const { ask } = usePanel();
  const live = useLive('/v1/admin/jobs/failed');
  const elections = useLive('/v1/admin/elections', 60);
  const [error, setError] = useState(null);
  const name = (id) => elections.data?.elections.find((e) => e.election_id === id)?.name ?? id ?? '–';
  const jobs = live.data?.jobs;

  async function requeue(id) {
    setError(null);
    await ask(`/v1/admin/jobs/${id}/requeue`, { body: {} }).catch(setError);
    await live.refresh();
  }
  return (
    <Screen title={t('title')}>
      <p>{t('text')}</p>
      <Loading live={live} />
      <ErrorNotice code={error?.message} detail={error?.detail} />
      {jobs?.length === 0 && <p>{t('none')}</p>}
      {jobs?.length > 0 && (
        <div className="scroll">
          <table>
            <thead>
              <tr>
                <th scope="col">{t('kind')}</th>
                <th scope="col">{t('election')}</th>
                <th scope="col" className="number">{t('attempts')}</th>
                <th scope="col">{t('last_error')}</th>
                <th scope="col">{t('action')}</th>
              </tr>
            </thead>
            <tbody>
              {jobs.map((job) => (
                <tr key={job.id}>
                  <th scope="row">{t.has(`kind_${job.kind}`) ? t(`kind_${job.kind}`) : job.kind}</th>
                  <td>{name(job.election_id)}</td>
                  <td className="number">{format.number(job.attempts)}</td>
                  <td><code>{job.last_error ?? '–'}</code></td>
                  <td>
                    {atLimit(job) ? (
                      // Trying again would stop at the same limit: the approval is on the election's screen.
                      <button type="button" className="link" onClick={() => go({ at: 'election', id: job.election_id })}>
                        {t('at_limit')}
                      </button>
                    ) : (
                      <button type="button" aria-label={`${t('requeue')}: ${job.id}`} onClick={() => requeue(job.id)}>
                        {t('requeue')}
                      </button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Screen>
  );
}
