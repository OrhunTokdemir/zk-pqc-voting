// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useFormatter, useTranslations } from 'use-intl';
import { Notice, saveFile, Screen } from '../../../voter-web/src/ui/parts.jsx';
import { resultCsv, resultJson, resultName } from '../core/files.mjs';
import { useLive } from './panel.jsx';
import { Bar, Facts, Loading, usePercent } from './pieces.jsx';

/**
 * The votes per choice of a closed election. The server refuses these numbers while people still vote.
 * Before the signature they are the database's own count, and the screen says so.
 */
export function Result({ id, onBack }) {
  const t = useTranslations('result');
  const format = useFormatter();
  const percent = usePercent();
  const election = useLive(`/v1/admin/elections/${id}`);
  const tally = useLive(`/v1/admin/elections/${id}/tally`);
  const manifest = election.data?.manifest;
  const signed = tally.data?.signed?.statement;
  const votes = signed?.tally ?? tally.data?.unofficial;
  const sum = votes?.reduce((all, n) => all + n, 0) ?? 0;
  const differs = signed && signed.tally.some((n, i) => n !== tally.data.unofficial[i]);
  const name = (i) => (manifest.candidates[i] ? `${i + 1}. ${manifest.candidates[i].name}` : t('blank'));
  return (
    <Screen title={t('title')} back={manifest?.name ?? t('election')} onBack={onBack}>
      <Loading live={election.error ? election : tally} />
      {manifest && votes && (
        <>
          {signed ? <Notice kind="success">{t('official')}</Notice> : <Notice kind="warning">{t('unofficial')}</Notice>}
          {differs && <Notice kind="danger">{t('differs')}</Notice>}
          {sum === 0 && <Notice kind="warning">{t('no_votes')}</Notice>}
          <table>
            <caption>{t('table')}</caption>
            <thead>
              <tr>
                <th scope="col">{t('choice')}</th>
                <th scope="col" className="number">{t('votes')}</th>
                <th scope="col" className="number">{t('share')}</th>
              </tr>
            </thead>
            <tbody>
              {votes.map((n, i) => (
                <tr key={i}>
                  <th scope="row">
                    {name(i)}
                    <Bar value={n} whole={sum} label={name(i)} />
                  </th>
                  <td className="number">{format.number(n)}</td>
                  <td className="number">{percent(n, sum)}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {signed && (
            <Facts
              rows={[
                [t('eligible'), format.number(signed.eligible)],
                [t('prepared'), format.number(signed.commitments)],
                [t('valid'), format.number(signed.valid_ballots)],
                [t('turnout'), percent(signed.valid_ballots, signed.eligible)],
              ]}
            />
          )}
          {signed && <Download id={id} manifest={manifest} result={tally.data.signed} />}
        </>
      )}
    </Screen>
  );
}

/** The signed result as files: a table for spreadsheets, and the result with its signature. */
function Download({ id, manifest, result }) {
  const t = useTranslations('result');
  const words = { number: t('number'), choice: t('choice'), votes: t('votes'), blank: t('blank') };
  return (
    <>
      <h2>{t('download')}</h2>
      <p>{t('download_text')}</p>
      <p className="actions">
        <button type="button" onClick={() => saveFile(resultName(id, 'csv'), 'text/csv', resultCsv(manifest, result.statement.tally, words))}>
          {t('download_csv')}
        </button>
        <button type="button" onClick={() => saveFile(resultName(id, 'json'), 'application/json', resultJson(result))}>
          {t('download_json')}
        </button>
      </p>
    </>
  );
}
