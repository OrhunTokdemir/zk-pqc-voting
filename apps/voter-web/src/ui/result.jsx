// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useEffect, useState } from 'react';
import { useFormatter, useTranslations } from 'use-intl';
import { useDevice } from './device.jsx';
import { useChoiceName, VerifyLink } from './elections.jsx';
import { CandidateImage, ImageProblem, useCandidateImages } from './images.jsx';
import { Code, ErrorNotice, Notice, Screen } from './parts.jsx';

/**
 * The survey after the result, for the owner of a counted ballot: was it counted as cast? The answer goes
 * through the relay with a proof that only this device can make; the first answer stands, and the server
 * publishes only the totals. Nothing of it is stored on the device.
 */
function Survey({ id }) {
  const t = useTranslations('survey');
  const { call } = useDevice();
  const [state, setState] = useState({ running: false, outcome: null, error: null });
  async function send(answer) {
    setState({ running: true, outcome: null, error: null });
    try {
      setState({ running: false, outcome: await call('survey', id, answer), error: null });
    } catch (e) {
      setState({ running: false, outcome: null, error: e.message });
    }
  }
  const { running, outcome, error } = state;
  return (
    <section className="survey">
      <h2>{t('title')}</h2>
      <p>{t('question')}</p>
      <p>
        <small>{t('private')}</small>
      </p>
      {outcome ? (
        <Notice kind={outcome.answer === 'dispute' ? 'warning' : 'success'}>
          {outcome.first ? t(`answered_${outcome.answer}`) : t('already', { answer: t(`name_${outcome.answer}`) })}
        </Notice>
      ) : (
        // Both answers look the same: the page must not lean towards one of them.
        <p className="actions">
          <button type="button" disabled={running} onClick={() => send('confirm')}>
            {t('confirm')}
          </button>
          <button type="button" disabled={running} onClick={() => send('dispute')}>
            {t('dispute')}
          </button>
        </p>
      )}
      {running && <p aria-live="polite">{t('sending')}</p>}
      <ErrorNotice code={error} />
    </section>
  );
}

/** The signed result (checked by the core before it comes here) and where the election is published. */
export function Result({ id, onBack }) {
  const t = useTranslations('result');
  const kind = useTranslations('kind');
  const format = useFormatter();
  const name = useChoiceName();
  const { call, elections } = useDevice();
  const [result, setResult] = useState(null);
  const [publication, setPublication] = useState(null);
  const [errors, setErrors] = useState({});
  const election = elections?.find((e) => e.id === id);
  useCandidateImages(election);
  useEffect(() => {
    const failed = (what) => (e) => setErrors((all) => ({ ...all, [what]: e.message }));
    call('result', id).then(setResult, failed('result'));
    call('publication', id).then(setPublication, failed('publication'));
  }, [id]);
  if (!election) return null;
  const { ethereum, arweave, ballot } = election;
  // In a BabyBear⁸ election the item of kind `aggregate-proof` is the signed result without a proof
  // (docs/proof-profiles.md): it is named for what it holds.
  const itemKind = (k) => (k === 'aggregate-proof' && election.proof_profile === 'babybear8' ? 'result-packet' : k);
  const share = (part, whole) => (whole > 0 ? format.number(part / whole, { style: 'percent', maximumFractionDigits: 1 }) : '–');

  return (
    <Screen title={t('title')} back={election.name} onBack={onBack}>
      <ErrorNotice code={errors.result} />
      {!result && !errors.result && <p aria-live="polite">{t('loading')}</p>}
      {result && (
        <>
          <Notice kind="success">{t('signed')}</Notice>
          {result.valid_ballots === 0 && <Notice kind="warning">{t('no_valid_ballots')}</Notice>}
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
                    <div className="candidate">
                      <CandidateImage election={election} vote={vote} />
                      <div>
                        {name(election, vote)}
                        <progress max={Math.max(1, result.valid_ballots)} value={votes} aria-hidden="true" />
                        <ImageProblem election={election} vote={vote} />
                      </div>
                    </div>
                  </th>
                  <td className="number">{format.number(votes)}</td>
                  <td className="number">{share(votes, result.valid_ballots)}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <dl>
            {[['eligible', result.eligible], ['commitments', result.commitments], ['valid_ballots', result.valid_ballots]].map(
              ([key, value]) => (
                <div key={key}>
                  <dt>{t(key)}</dt>
                  <dd>{format.number(value)}</dd>
                </div>
              ),
            )}
            <div>
              <dt>{t('turnout')}</dt>
              <dd>{share(result.valid_ballots, result.eligible)}</dd>
            </div>
          </dl>
          {/* A BabyBear⁸ election has no aggregate proof: the count is checked ballot by ballot. */}
          <p>{t(election.proof_profile === 'babybear8' ? 'not_verified_here_recount' : 'not_verified_here')}</p>
        </>
      )}
      {(ballot.step === 'counted' || ballot.step === 'other') && (
        <Notice title={t('check_title')}>
          <p>{t('check')}</p>
          <VerifyLink id={id} />
        </Notice>
      )}
      {result && election.phase === 'final' && (ballot.step === 'counted' || ballot.step === 'other') && <Survey id={id} />}

      <h2>{t('publication')}</h2>
      <ErrorNotice code={errors.publication} />
      {publication && (
        <>
          <p>{t(publication.on_ethereum ? 'on_ethereum' : 'not_on_ethereum', { profile: ethereum.profile, chain: String(ethereum.chain_id) })}</p>
          <details>
            <summary>{t('contracts')}</summary>
            <dl>
              <div>
                <dt>{t('institution')}</dt>
                <dd><Code>{ethereum.institution}</Code></dd>
              </div>
              {Object.entries(ethereum.contracts).map(([contract, address]) => (
                <div key={contract}>
                  <dt>{contract}</dt>
                  <dd><Code>{address}</Code></dd>
                </div>
              ))}
            </dl>
          </details>
          <details>
            <summary>{t('items', { profile: arweave.profile })}</summary>
            <dl>
              {publication.items.map((item) => (
                <div key={`${item.kind}-${item.sha256}`}>
                  <dt>{kind.has(itemKind(item.kind)) ? kind(itemKind(item.kind)) : item.kind}</dt>
                  <dd>
                    {item.arweave_id ? <Code>{item.arweave_id}</Code> : t('not_uploaded')}
                    <small>SHA-256: <Code>{item.sha256}</Code></small>
                  </dd>
                </div>
              ))}
              {/* Many items each: only how many are there. */}
              {['ballot_proofs', 'layer_proofs'].filter((key) => publication[key].total > 0).map((key) => (
                <div key={key}>
                  <dt>{t(key)}</dt>
                  <dd>{t('uploaded', { uploaded: publication[key].uploaded, total: publication[key].total })}</dd>
                </div>
              ))}
            </dl>
          </details>
        </>
      )}
    </Screen>
  );
}
