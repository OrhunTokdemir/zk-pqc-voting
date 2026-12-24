// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';
//
// The verifier's one screen. An election is checked from its public records: the manifest under the
// administration's key built into the page, the trees, the list of counted ballots, the institution's record
// on Ethereum, and (in a small election at once, in a large one on request) every counted ballot's proof.
// A voter's own ballot is looked up in the downloaded list; their N_e and their receipt never leave the page.
// A BabyBear⁸ election (docs/proof-profiles.md) has no aggregate proof: its result is verified only by the
// recount, so until it runs the page says that the recount is still needed.

import { useEffect, useRef, useState } from 'react';
import { useFormatter, useTranslations } from 'use-intl';
import { Code, ErrorNotice, Field, Notice, Screen } from '../../../voter-web/src/ui/parts.jsx';
import { recountBytes } from '../core/config.mjs';
import { parseInput } from '../core/link.mjs';
import { linkOnce, startWorker } from './session.mjs';

/** A receipt file is a few kilobytes; a larger one is not read. */
const MAX_RECEIPT_BYTES = 64 << 10;

/** A check as the screen keeps it, from the worker's events. */
function apply(checks, event) {
  const id = event.type === 'finished' ? event.check.id : event.id;
  const at = checks.findIndex((c) => c.id === id);
  const entry =
    event.type === 'finished'
      ? { id, state: event.check.status, problem: event.check.problem, detail: event.check.detail }
      : { id, state: 'running', ...(event.type === 'progress' && { done: event.done, total: event.total }) };
  return at < 0 ? [...checks, entry] : checks.map((c, i) => (i === at ? entry : c));
}

/** What all checks together say, for the notice at the top. */
function summary(run) {
  if (run.error) return null;
  if (!run.report || run.recount === 'running') return 'running';
  const { verdict, checks, needs_recount: needsRecount } = run.report;
  // BabyBear⁸: everything else passed, and only the recount can verify the ballots.
  if (verdict === 'incomplete' && needsRecount) return 'not_recounted';
  if (verdict !== 'valid') return verdict;
  // Without the ballots' own proofs the records agree, but the count itself was not checked.
  return checks.some((c) => c.id === 'recount') ? 'valid' : 'not_recounted';
}

/** The text under a summary: an election without an aggregate proof has its own for a missing recount. */
function summaryText(state, election) {
  return state === 'not_recounted' && election && !election.aggregated ? 'not_recounted_required_text' : `${state}_text`;
}

export function Verify() {
  const t = useTranslations('verify');
  const [settings, setSettings] = useState(null);
  const [settingsError, setSettingsError] = useState(null);
  const [run, setRun] = useState(null);
  const client = useRef(null);
  const generation = useRef(0);

  /** A new worker for a new election; the previous one ends with everything it held. */
  function fresh() {
    const gen = ++generation.current;
    client.current?.terminate();
    client.current = startWorker((event) => {
      if (gen === generation.current) setRun((r) => r && { ...r, checks: apply(r.checks, event) });
    });
    return { gen, worker: client.current };
  }
  const current = (gen) => gen === generation.current;

  async function recount(worker, gen) {
    setRun((r) => ({ ...r, recount: 'running' }));
    try {
      const report = await worker.call('recount');
      if (current(gen)) setRun((r) => ({ ...r, report, recount: 'done' }));
    } catch (e) {
      if (current(gen)) setRun((r) => ({ ...r, recount: 'idle', error: e.message }));
    }
  }

  async function verify(target) {
    const { gen, worker } = fresh();
    setRun({ target, checks: [], report: null, own: null, receipt: null, error: null, recount: 'idle' });
    try {
      const found = await worker.call('settings');
      if (!current(gen)) return;
      setSettings(found);
      const report = await worker.call('open', { election: target.election });
      // Looked up in the list that was just downloaded; nothing is sent.
      const own = target.nullifier ? await worker.call('own', { nullifier: target.nullifier }).catch((e) => ({ error: e.message })) : null;
      if (!current(gen)) return;
      setRun((r) => ({ ...r, report, own }));
      if (report.ballots !== null && recountBytes(report) <= found.recountBytes) await recount(worker, gen);
    } catch (e) {
      if (current(gen)) setRun((r) => ({ ...r, error: e.message }));
    }
  }

  useEffect(() => {
    const link = linkOnce();
    if (link) {
      void verify(link);
    } else {
      // Only to show whose key the page trusts.
      const { worker } = fresh();
      worker.call('settings').then(setSettings, (e) => setSettingsError(e.message));
    }
    return () => client.current?.terminate();
  }, []);

  async function readReceipt(event) {
    const input = event.currentTarget;
    const file = input.files?.[0];
    input.value = '';
    if (!file || !run?.report) return;
    const gen = generation.current;
    // The field is empty again, so that the same file can be chosen twice; the answer names the file instead.
    const show = (answer) => current(gen) && setRun((r) => ({ ...r, receipt: { ...answer, file: file.name } }));
    try {
      if (file.size > MAX_RECEIPT_BYTES) throw new Error('receipt_malformed');
      show(await client.current.call('receipt', { file: await file.arrayBuffer() }));
    } catch (e) {
      show({ error: e.message });
    }
  }

  function submit(event) {
    event.preventDefault();
    const form = event.currentTarget;
    const target = parseInput(new FormData(form).get('link') ?? '');
    // The field may hold an N_e: it is emptied as soon as it is read.
    form.reset();
    if (target) void verify(target);
    else setRun({ checks: [], error: 'bad_link', recount: 'idle' });
  }

  return (
    <Screen title={t('title')}>
      <p>{t('intro')}</p>
      <form className="lookup" onSubmit={submit} autoComplete="off">
        <Field label={t('link')} hint={t('link_hint')} name="link" spellCheck={false} />
        <button type="submit" className="primary">
          {t('check')}
        </button>
      </form>
      <ErrorNotice code={settingsError} />
      {settings && <Settings settings={settings} />}
      {run && <Run run={run} settings={settings} onRecount={() => recount(client.current, generation.current)} onReceipt={readReceipt} />}
    </Screen>
  );
}

/** Whose key the page trusts and where it reads: a reader compares the fingerprint with a source of their own. */
function Settings({ settings }) {
  const t = useTranslations('verify');
  return (
    <details className="settings">
      <summary>{t('settings')}</summary>
      <dl>
        <div>
          <dt>{t('fingerprint')}</dt>
          <dd><Code>{settings.fingerprint}</Code></dd>
        </div>
        <div>
          <dt>{t('gateway')}</dt>
          <dd><Code>{settings.gateway}</Code></dd>
        </div>
        <div>
          <dt>{t('node')}</dt>
          <dd>{settings.node ? <Code>{settings.node}</Code> : t('no_node')}</dd>
        </div>
      </dl>
    </details>
  );
}

function Run({ run, settings, onRecount, onReceipt }) {
  const t = useTranslations('verify');
  const said = useTranslations('summary');
  const state = summary(run);
  const election = run.report?.election;
  const ballots = run.report?.ballots;
  const name = (vote) => election?.candidates[vote] ?? (vote === election?.candidates.length ? t('blank_vote') : `#${vote + 1}`);
  return (
    <section aria-live="polite">
      <h2>{election?.name ?? t('election')}</h2>
      {run.target && (
        <p>
          {t('election_id')} <Code>{run.target.election}</Code>
        </p>
      )}
      {election && (
        <p data-profile={election.profile}>
          {t('profile')} <strong>{election.profile}</strong>: {t(election.aggregated ? 'profile_aggregated' : 'profile_recount')}
        </p>
      )}
      <ErrorNotice code={run.error} />
      {state && (
        <div className="verdict">
          <Notice kind={{ valid: 'success', invalid: 'danger', incomplete: 'warning', not_recounted: 'warning', running: 'info' }[state]} title={said(state)}>
            {said(summaryText(state, election))}
          </Notice>
        </div>
      )}
      {run.own && <OwnNotice own={run.own} name={name} from="link" />}
      {run.report?.result && election && <Tally result={run.report.result} name={name} />}

      <h3>{t('checks')}</h3>
      <Checks checks={run.checks} />
      {ballots !== null && ballots !== undefined && run.recount === 'idle' && !run.report.checks.some((c) => c.id === 'recount') && (
        // Without an aggregate proof the recount is the only way to verify the result: then it is the main button.
        <button type="button" className={election?.aggregated === false ? 'primary' : undefined} onClick={onRecount}>
          {t('recount', { megabytes: Math.max(1, Math.ceil(recountBytes(run.report) / 1e6)), ballots })}
        </button>
      )}

      {run.report?.election && (
        <div className="file">
          <Field label={t('receipt')} hint={t('receipt_hint')} type="file" accept=".json,application/json" onChange={onReceipt} />
          {/* Next to the field: the top of the page is out of sight from here. */}
          {run.receipt && (
            <div className="receipt">
              <p>{t('receipt_file', { file: run.receipt.file })}</p>
              <OwnNotice own={run.receipt} name={name} from="receipt" />
            </div>
          )}
        </div>
      )}

      {run.target && (
        <>
          {election?.aggregated === false ? (
            <>
              <h3>{t('command_line')}</h3>
              <p>{t('no_final_proof_text')}</p>
            </>
          ) : (
            <>
              <h3>{t('final_proof')}</h3>
              <p>{t('final_proof_text')}</p>
            </>
          )}
          <pre className="command">{command(run.target.election, settings, t)}</pre>
        </>
      )}
    </section>
  );
}

/** The same check at a terminal, reading from the same addresses as this page. */
const command = (election, settings, t) =>
  `ETH_RPC_URL=${settings?.rpc ?? `<${t('node')}>`} verifier-cli election ${election} --admin-key <${t('admin_key_file')}>` +
  `${settings ? ` --gateway ${settings.gateway}` : ''} --recount`;

/** What the list says about the voter's ballot. From a link it is the list's word; from a signed receipt that the
 * list contradicts, it is evidence. */
function OwnNotice({ own, name, from }) {
  const t = useTranslations('own');
  if (own.error) return <ErrorNotice code={own.error} />;
  switch (own.own) {
    case 'counted':
      return <Notice kind="success">{t(`counted_${from}`, { choice: name(own.vote) })}</Notice>;
    case 'counted-differently':
      return (
        <Notice kind="danger" title={t('evidence')}>
          {t('counted_differently', { receipt: name(own.receipt), listed: name(own.listed) })}
        </Notice>
      );
    case 'missing':
      return from === 'receipt' ? (
        <Notice kind="danger" title={t('evidence')}>
          {t('missing_receipt')}
        </Notice>
      ) : (
        <Notice kind="warning">{t('missing_link')}</Notice>
      );
    default:
      return <Notice kind="warning">{t('unknown')}</Notice>;
  }
}

function Tally({ result, name }) {
  const t = useTranslations('verify');
  const format = useFormatter();
  const share = (part, whole) => (whole > 0 ? format.number(part / whole, { style: 'percent', maximumFractionDigits: 1 }) : '–');
  return (
    <>
      <table>
        <caption>{t('tally')}</caption>
        <thead>
          <tr>
            <th scope="col">{t('choice')}</th>
            <th scope="col" className="number">{t('votes')}</th>
            <th scope="col" className="number">{t('share')}</th>
          </tr>
        </thead>
        <tbody>
          {result.tally.map((votes, vote) => (
            <tr key={vote}>
              <th scope="row">
                {name(vote)}
                <progress max={Math.max(1, result.valid_ballots)} value={votes} aria-hidden="true" />
              </th>
              <td className="number">{format.number(votes)}</td>
              <td className="number">{share(votes, result.valid_ballots)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <dl>
        {['eligible', 'commitments', 'valid_ballots'].map((key) => (
          <div key={key}>
            <dt>{t(key)}</dt>
            <dd>{format.number(result[key])}</dd>
          </div>
        ))}
      </dl>
    </>
  );
}

const MARKS = { passed: '✓', failed: '✗', unchecked: '?', running: '…' };

function Checks({ checks }) {
  const t = useTranslations('check');
  const status = useTranslations('status');
  const problem = useTranslations('problem');
  return (
    <ul className="checks">
      {checks.map((c) => (
        <li key={c.id} className={c.state} data-check={c.id} data-state={c.state}>
          <span className="mark" aria-hidden="true">
            {MARKS[c.state]}
          </span>
          <div>
            <strong>{t.has(c.id) ? t(c.id) : c.id}</strong>
            {c.problem && <small>{problem.has(c.problem) ? problem(c.problem) : c.problem}</small>}
            {c.detail && <small lang="en">{c.detail}</small>}
            {c.total > 0 && <progress max={c.total} value={c.done} aria-label={status('progress', { done: c.done, total: c.total })} />}
          </div>
          <span className="state">{status(c.state)}</span>
        </li>
      ))}
    </ul>
  );
}
