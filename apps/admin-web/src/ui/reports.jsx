// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useFormatter, useTranslations } from 'use-intl';
import { useLanguage } from '../../../voter-web/src/ui/i18n.jsx';
import { Code, Notice, saveFile, Screen, Time, useNow } from '../../../voter-web/src/ui/parts.jsx';
import { amount } from '../core/amounts.mjs';
import { costs, estimated, fileName, toCsv, toJson, usd } from '../core/report.mjs';
import { useLive } from './panel.jsx';
import { Facts, Loading, usePhaseName } from './pieces.jsx';
import { inForce } from '../core/steps.mjs';

/** The elections, each with a way to its report. */
export function Reports({ go }) {
  const t = useTranslations('reports');
  const phaseName = usePhaseName();
  const now = useNow();
  const live = useLive('/v1/admin/elections');
  const elections = live.data?.elections;
  return (
    <Screen title={t('title')}>
      <p>{t('text')}</p>
      <Loading live={live} />
      {elections?.length === 0 && <p>{t('none')}</p>}
      {elections?.length > 0 && (
        <div className="scroll">
          <table>
            <thead>
              <tr>
                <th scope="col">{t('election')}</th>
                <th scope="col">{t('phase')}</th>
                <th scope="col">{t('report')}</th>
              </tr>
            </thead>
            <tbody>
              {elections.map((e) => (
                <tr key={e.election_id}>
                  <td>{e.name}</td>
                  <td>{phaseName({ ...e, schedule: inForce(e) }, now)}</td>
                  <td>
                    <button type="button" className="link" onClick={() => go({ at: 'report', id: e.election_id })}>
                      {t('open')}
                    </button>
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

/** An amount in ETH or Turbo credits, cut (never rounded up) as on the wallets screen. */
function Units({ value, unit }) {
  const { language } = useLanguage();
  const { value: number, name } = amount(value, unit);
  return (
    <span className="money">
      {language === 'tr' ? number.replace('.', ',') : number} {name}
    </span>
  );
}

/** USD; small amounts (Anvil, a few uploads) keep enough places to be seen. */
function Usd({ value }) {
  const format = useFormatter();
  const places = value !== 0 && Math.abs(value) < 0.01 ? 6 : 2;
  return <span className="money">{format.number(value, { style: 'currency', currency: 'USD', maximumFractionDigits: places })}</span>;
}

/** Counts of one step: accepted, still pending, rejected by reason. */
function countRows(t, reason, counts) {
  return [
    [t('accepted'), counts.accepted],
    [t('pending'), counts.pending],
    ...Object.entries(counts.rejected).map(([r, n]) => [`${t('rejected')}: ${reason.has(r) ? reason(r) : r}`, n]),
  ];
}

/**
 * One election's open report: counts, and what publishing cost on Ethereum and Arweave, with USD at the rates
 * the report names. Exported as JSON (as received) and CSV; nothing is published anywhere.
 */
export function Report({ id, onBack, back }) {
  const t = useTranslations('reports');
  const reason = useTranslations('reasons');
  const kind = useTranslations('kind');
  const format = useFormatter();
  const phase = useTranslations('phase');
  // The server keeps live rates for ten minutes; once a minute is enough here.
  const live = useLive(`/v1/admin/elections/${id}/report`, 60);
  const r = live.data;
  const c = r && costs(r);
  return (
    <Screen title={t('report_title')} back={back} onBack={onBack}>
      <Loading live={live} />
      {r && (
        <>
          <Facts
            rows={[
              [t('election'), <Code key="id">{r.election_id}</Code>],
              [t('phase'), phase(r.phase)],
              [t('eligible'), r.eligible === null ? t('unknown') : format.number(r.eligible)],
            ]}
          />
          <h2>{t('commitments')}</h2>
          <Facts rows={countRows(t, reason, r.commitments).map(([k, n]) => [k, format.number(n)])} />
          <h2>{t('ballots')}</h2>
          <Facts rows={countRows(t, reason, r.ballots).map(([k, n]) => [k, format.number(n)])} />

          <h2>{t('spending')}</h2>
          {estimated(r.rates) && <Notice kind="warning">{t('estimate', { date: r.rates.local_date })}</Notice>}
          <Facts
            rows={[
              [t('ethereum_total', { count: r.totals.transactions }), <span key="e"><Units value={r.totals.fee_wei} unit="ethereum" /> · <Usd value={c.eth} /></span>],
              [t('arweave_total'), <span key="a"><Units value={r.totals.winc} unit="credit" /> · <Usd value={c.arweave} /></span>],
              [t('uploaded'), format.number(Number(r.totals.upload_bytes))],
              [t('total'), <Usd key="t" value={c.total} />],
              [t('rate_eth'), <span key="re"><Usd value={r.rates.eth_usd} /> ({t(`source_${r.rates.eth_source}`)})</span>],
              [t('rate_credit'), <span key="rc"><Usd value={r.rates.credit_usd} /> ({t(`source_${r.rates.credit_source}`)})</span>],
              ...(r.rates.read_at ? [[t('read_at'), <Time key="at" seconds={r.rates.read_at} />]] : []),
            ]}
          />

          <h2>{t('transactions')}</h2>
          {r.transactions.length === 0 ? (
            <p>{t('no_transactions')}</p>
          ) : (
            <div className="scroll">
              <table>
                <thead>
                  <tr>
                    <th scope="col">{t('tx_kind')}</th>
                    <th scope="col">{t('hash')}</th>
                    <th scope="col" className="number">{t('gas')}</th>
                    <th scope="col" className="number">{t('fee')}</th>
                    <th scope="col" className="number">USD</th>
                  </tr>
                </thead>
                <tbody>
                  {r.transactions.map((x) => (
                    <tr key={x.hash}>
                      <td>{t.has(`tx_${x.kind}`) ? t(`tx_${x.kind}`) : x.kind} ({x.profile})</td>
                      <td><Code>{x.hash}</Code></td>
                      <td className="number">{format.number(x.gas_used)}</td>
                      <td className="number"><Units value={x.fee_wei} unit="ethereum" /></td>
                      <td className="number"><Usd value={usd(x.fee_wei, 'ethereum', r.rates)} /></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}

          <h2>{t('uploads')}</h2>
          {r.uploads.length === 0 ? (
            <p>{t('no_uploads')}</p>
          ) : (
            <div className="scroll">
              <table>
                <thead>
                  <tr>
                    <th scope="col">{t('item_kind')}</th>
                    <th scope="col" className="number">{t('items')}</th>
                    <th scope="col" className="number">{t('bytes')}</th>
                    <th scope="col" className="number">{t('credits')}</th>
                    <th scope="col" className="number">USD</th>
                  </tr>
                </thead>
                <tbody>
                  {r.uploads.map((u) => (
                    <tr key={u.kind}>
                      <td>{kind.has(u.kind) ? kind(u.kind) : u.kind}</td>
                      <td className="number">{t('items_done', { uploaded: u.uploaded, total: u.items })}</td>
                      <td className="number">{format.number(Number(u.bytes))}</td>
                      <td className="number"><Units value={u.winc} unit="credit" /></td>
                      <td className="number"><Usd value={usd(u.winc, 'credit', r.rates)} /></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          {r.uploads.some((u) => u.unrecorded > 0) && <p>{t('unrecorded')}</p>}

          <h2>{t('export')}</h2>
          <p>{t('export_text')}</p>
          <button type="button" onClick={() => saveFile(fileName(r, 'json'), 'application/json', toJson(r))}>
            {t('json')}
          </button>{' '}
          <button type="button" onClick={() => saveFile(fileName(r, 'csv'), 'text/csv', toCsv(r))}>
            {t('csv')}
          </button>
        </>
      )}
    </Screen>
  );
}
