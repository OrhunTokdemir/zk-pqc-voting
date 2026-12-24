// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useEffect, useState } from 'react';
import { useFormatter, useTranslations } from 'use-intl';
import { useLanguage } from '../../../voter-web/src/ui/i18n.jsx';
import { Code, ErrorNotice, Notice, Screen, Time, useNow } from '../../../voter-web/src/ui/parts.jsx';
import { amount } from '../core/amounts.mjs';
import { auditPath } from '../core/history.mjs';
import { working } from '../core/live.mjs';
import { earlyEnds, inForce, isClosed, nextStep, rejected } from '../core/steps.mjs';
import { Timeline } from './audit.jsx';
import { BUSY_REFRESH, Live } from './live.jsx';
import { Ballot, Voters } from './manifest.jsx';
import { useLive, usePanel } from './panel.jsx';
import { Bar, Facts, Loading, Schedule, usePercent, usePhaseName } from './pieces.jsx';
import { SignButton } from './sign.jsx';

/**
 * One published election: what waits for the administration, what the services are doing with it, the turnout, and what
 * was published. Counts only: nothing here says who took part or when.
 */
export function Election({ id, back, onBack, copy, openResult, openJobs, openAudit }) {
  const t = useTranslations('election');
  const schedule = useTranslations('schedule');
  const manifestText = useTranslations('manifest');
  const phaseName = usePhaseName();
  const now = useNow();
  // After the voting closed there is something new every few seconds.
  const [busy, setBusy] = useState(false);
  const live = useLive(`/v1/admin/elections/${id}`, busy ? BUSY_REFRESH : undefined);
  useEffect(() => setBusy(Boolean(live.data && working(live.data))), [live.data]);
  const audit = useLive(auditPath({ election: id }));
  const election = live.data && { ...live.data, schedule: live.data.manifest.schedule };
  const early = election?.preparation_end ?? null;
  return (
    <Screen title={election?.manifest.name ?? t('title')} back={back} onBack={onBack}>
      <Loading live={live} />
      {election && (
        <>
          <p>
            <span className={`phase ${election.phase}`}>{phaseName(election, now)}</span>
          </p>
          <Next election={election} id={id} now={now} refresh={live.refresh} />
          <Spending spending={election.spending} id={id} refresh={live.refresh} />
          {isClosed(election) && (
            <button type="button" className="primary" onClick={openResult}>
              {t('open_result')}
            </button>
          )}
          <Live election={election} id={id} audit={audit} openJobs={openJobs} />
          <Turnout election={election} />
          <EarlyEnd election={election} id={id} now={now} refresh={live.refresh} />
          <Gates gates={election.gates} />
          <h2>{schedule('title')}</h2>
          {early !== null && (
            <Notice>
              {t('ended_early')} <Time seconds={election.schedule.preparation_end} />
            </Notice>
          )}
          <Schedule schedule={inForce(election)} />
          <Timeline election={election} live={audit} now={now} openAudit={openAudit} />
          <Published publication={election.publication} manifest={election.manifest} />
          <details>
            <summary>{t('content')}</summary>
            <Ballot manifest={election.manifest} />
            <h2>{manifestText('voters')}</h2>
            <Voters manifest={election.manifest} />
            <Facts rows={[[t('id'), <Code key="id">{id}</Code>]]} />
          </details>
          <p>
            <button type="button" onClick={copy}>
              {t('copy')}
            </button>
          </p>
        </>
      )}
    </Screen>
  );
}

/** What happens next: a signature with its button, or what runs by itself and until when. */
function Next({ election, id, now, refresh }) {
  const t = useTranslations('next');
  const { key, at, sign, numbers } = nextStep(election, now);
  return (
    <Notice kind={sign ? 'warning' : 'info'} title={t(sign ? 'your_turn' : 'title')}>
      <p>{at === undefined ? t(key, numbers) : t.rich(key, { time: () => <Time seconds={at} /> })}</p>
      {sign && <SignButton kind={sign} id={id} onSigned={refresh} />}
    </Notice>
  );
}

/** An amount of Sepolia's test money, cut and never rounded up. */
function Test({ wei }) {
  const { language } = useLanguage();
  const { value, name } = amount(wei, 'sepolia');
  return (
    <span className="money">
      {language === 'tr' ? value.replace('.', ',') : value} {name}
    </span>
  );
}

/**
 * What the election may spend on Sepolia and what it spent. While its write waits at the limit, a button
 * allows one more step. The request names the limit on the screen: a second click, or an approval given on the
 * terminal in the meantime, allows nothing twice.
 */
function Spending({ spending, id, refresh }) {
  const t = useTranslations('spending');
  const { ask } = usePanel();
  const [error, setError] = useState(null);
  const [busy, setBusy] = useState(false);
  if (!spending) return null;
  const { limit_wei: limit, spent_wei: spent, needed_wei: needed, step_wei: step } = spending;

  async function allow() {
    setBusy(true);
    setError(null);
    await ask(`/v1/admin/elections/${id}/allow-spending`, { body: { limit_wei: limit } }).catch(setError);
    await refresh();
    setBusy(false);
  }
  return (
    <>
      <h2>{t('title')}</h2>
      <ErrorNotice code={error?.message} detail={error?.detail} />
      <Facts
        rows={[
          [t('limit'), <Test key="limit" wei={limit} />],
          [t('spent'), <Test key="spent" wei={spent} />],
          ...(needed === null ? [] : [[t('needed'), <Test key="needed" wei={needed} />]]),
        ]}
      />
      {needed !== null && (
        <Notice kind="warning" title={t('waits')}>
          <p>{t('text')}</p>
          <button type="button" className="primary" disabled={busy} onClick={allow}>
            {t.rich('allow', { step: () => <Test wei={step} /> })}
          </button>
        </Notice>
      )}
    </>
  );
}

/** The three signatures of an election in their order, each with its state. The button is in `Next`. */
function Gates({ gates }) {
  const t = useTranslations('gates');
  const rows = [
    ['manifest', 'signed'],
    ['voting_root', gates.voting_root],
    ['result', gates.result],
  ];
  return (
    <>
      <h2>{t('title')}</h2>
      <ol className="gates">
        {rows.map(([key, state]) => (
          <li key={key} className={`gate ${state}`}>
            <div>
              <strong>{t(key)}</strong>
              <small>{t(state === 'signed' ? 'signed' : `${key}_${state}`)}</small>
            </div>
          </li>
        ))}
      </ol>
    </>
  );
}

/** Ending the running preparation before its announced time. */
function EarlyEnd({ election, id, now, refresh }) {
  const t = useTranslations('early_end');
  const choices = earlyEnds(election, now);
  const [chosen, setChosen] = useState(5);
  if (choices.length === 0) return null;
  // The chosen notice may have become too long while the screen was open.
  const notice = choices.includes(chosen) ? chosen : choices.at(-1);
  return (
    <details>
      <summary>{t('title')}</summary>
      <p>{t('text')}</p>
      <div className="field">
        <label htmlFor="notice">{t('notice')}</label>
        <select id="notice" value={notice} onChange={(e) => setChosen(Number(e.target.value))}>
          {choices.map((minutes) => (
            <option key={minutes} value={minutes}>
              {t('minutes', { minutes })}
            </option>
          ))}
        </select>
        <small>{t('notice_hint')}</small>
      </div>
      <SignButton danger kind="preparation-end" id={id} notice={notice} onSigned={refresh} />
    </details>
  );
}

/** Prepared voters and counted ballots, both against all eligible voters, so that the two bars compare. */
function Turnout({ election }) {
  const t = useTranslations('turnout');
  const format = useFormatter();
  const percent = usePercent();
  const { eligible, commitments, ballots } = election;
  const rows = [
    ['prepared', commitments],
    ['voted', ballots],
  ];
  return (
    <>
      <h2>{t('title')}</h2>
      <p>{eligible === null ? t('no_tree') : t('eligible', { count: eligible })}</p>
      <div className="scroll">
        <table>
          <thead>
            <tr>
              <th scope="col">{t('step')}</th>
              <th scope="col" className="number">{t('accepted')}</th>
              <th scope="col" className="number">{t('share')}</th>
              <th scope="col" className="number">{t('pending')}</th>
              <th scope="col" className="number">{t('rejected')}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map(([key, counts]) => (
              <tr key={key}>
                <th scope="row">
                  {t(key)}
                  {eligible !== null && <Bar value={counts.accepted} whole={eligible} label={t(key)} />}
                </th>
                <td className="number">{format.number(counts.accepted)}</td>
                <td className="number">{eligible === null ? '–' : percent(counts.accepted, eligible)}</td>
                <td className="number">{format.number(counts.pending)}</td>
                <td className="number">{format.number(rejected(counts))}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <Reasons rows={rows} />
    </>
  );
}

/** Why submissions were rejected, if any were. */
function Reasons({ rows }) {
  const t = useTranslations('turnout');
  const reason = useTranslations('reasons');
  const format = useFormatter();
  const all = rows.flatMap(([key, counts]) => Object.entries(counts.rejected).map(([why, n]) => [`${t(key)}: ${reason.has(why) ? reason(why) : why}`, format.number(n)]));
  if (all.length === 0) return null;
  return (
    <details>
      <summary>{t('reasons')}</summary>
      <Facts rows={all} />
    </details>
  );
}

/** What is on Ethereum and Arweave already. */
function Published({ publication, manifest }) {
  const t = useTranslations('published');
  const kind = useTranslations('kind');
  const { items, ballot_proofs: proofs, layer_proofs: layers, on_ethereum: onEthereum } = publication;
  // In a BabyBear⁸ election the item of kind `aggregate-proof` is the signed result without a proof
  // (docs/proof-profiles.md): it is named for what it holds.
  const itemKind = (k) => (k === 'aggregate-proof' && manifest.proof_profile === 'babybear8' ? 'result-packet' : k);
  return (
    <>
      <h2>{t('title')}</h2>
      <Facts
        rows={[
          [t('ethereum', { profile: manifest.ethereum.profile }), t(onEthereum ? 'written' : 'not_yet')],
          ...items.map((item) => [
            `${kind.has(itemKind(item.kind)) ? kind(itemKind(item.kind)) : item.kind} (Arweave)`,
            item.arweave_id ? <Code key={item.sha256}>{item.arweave_id}</Code> : t('not_yet'),
          ]),
          [t('proofs'), t('proofs_done', { uploaded: proofs.uploaded, total: proofs.total })],
          // An election of one group has none.
          ...(layers.total ? [[t('layers'), t('proofs_done', { uploaded: layers.uploaded, total: layers.total })]] : []),
        ]}
      />
    </>
  );
}
