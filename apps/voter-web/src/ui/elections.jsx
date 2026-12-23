// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';
//
// The list of elections and one election: preparation, the ballot, the receipt. What is possible follows
// from the election's phase (the server's) and the two steps stored on this device.

import { useEffect, useState } from 'react';
import { useTranslations } from 'use-intl';
import { useDevice } from './device.jsx';
import { CandidateImage, ImageProblem, useCandidateImages } from './images.jsx';
import { ActionForm, Code, ErrorNotice, Notice, saveFile, Screen, Time, useNow } from './parts.jsx';
import { grouped, nextDate, preparation } from '../core/groups.mjs';

/** The proof profiles' names (docs/proof-profiles.md), by the device's `proof_profile`. */
export const PROFILE_NAMES = { babybear4: 'BabyBear⁴', babybear8: 'BabyBear⁸' };

/** The steps that make or send a proof: in a BabyBear⁸ election they take longer (larger proofs, two buckets). */
const PROOF_STEPS = new Set(['permit_proof', 'permit', 'ballot_proof', 'ballot']);

/** The name of choice `vote`: a candidate, or the blank vote after the last one. */
export function useChoiceName() {
  const t = useTranslations('election');
  return (election, vote) => election.candidates[vote]?.name ?? t('blank');
}

export function Elections({ open, go }) {
  const t = useTranslations('elections');
  const phase = useTranslations('phase');
  const { elections, refused, loadElections, status } = useDevice();
  const group = useTranslations('group');
  const now = useNow();
  const [error, setError] = useState(null);
  useEffect(() => {
    loadElections().catch((e) => setError(e.message));
    // Once when the screen opens; the button asks again.
  }, []);
  return (
    <Screen title={t('title')}>
      {!status.registered && (
        <Notice kind="warning" title={t('not_registered')}>
          <p>{t('not_registered_text')}</p>
          <button type="button" className="primary" onClick={() => go('register')}>
            {t('register')}
          </button>
        </Notice>
      )}
      <ErrorNotice code={error} />
      {refused > 0 && <Notice kind="danger">{t('refused', { count: refused })}</Notice>}
      {elections === null && !error && <p aria-live="polite">{t('loading')}</p>}
      {elections?.length === 0 && <p>{t('none')}</p>}
      {grouped(elections ?? [], now).map(([key, all]) => (
        <section key={key}>
          <h2>{group(key)}</h2>
          <ul className="cards">
            {all.map((e) => (
              <li key={e.id}>
                <button type="button" className="card" onClick={() => open(e.id)}>
                  <strong>{e.name}</strong>
                  <span className={`phase ${e.phase}`}>{phase(e.phase)}</span>
                  <NextStep election={e} now={now} />
                  <NextDate election={e} now={now} />
                </button>
              </li>
            ))}
          </ul>
        </section>
      ))}
      <ActionForm
        plain
        submit={t('refresh')}
        onSubmit={async () => {
          setError(null);
          await loadElections();
        }}
      />
    </Screen>
  );
}

/** One sentence: what the voter can do now, or what happened. */
function NextStep({ election, now }) {
  const t = useTranslations('next');
  const { phase, schedule, commitment, ballot } = election;
  if (election.changed_manifest) return <span>{t('changed')}</span>;
  if (ballot.step === 'counted') return <span>{t('counted')}</span>;
  if (ballot.step === 'other') return <span>{t('other')}</span>;
  if (ballot.step === 'cast') return <span>{t('waiting_receipt')}</span>;
  if (phase === 'preparation') {
    if (commitment.step === 'accepted') return <span>{t('prepared')}</span>;
    return <span>{t({ before: 'prepare_soon', running: 'prepare', over: 'prepare_over' }[preparation(schedule, now)])}</span>;
  }
  return <span>{t(phase)}</span>;
}

/** The next time of the schedule, with its name. */
function NextDate({ election, now }) {
  const t = useTranslations('election');
  const next = nextDate(election, now);
  return next ? (
    <small>
      {t(next.key)}: <Time seconds={next.at} />
    </small>
  ) : null;
}

export function Election({ id, onBack, openResult }) {
  const t = useTranslations('election');
  const phaseName = useTranslations('phase');
  const { elections, operations } = useDevice();
  const election = elections?.find((e) => e.id === id);
  useCandidateImages(election);
  if (!election) return null;
  const { phase, schedule, ballot } = election;
  const { step: running, error } = operations[id] ?? {};

  return (
    <Screen title={election.name} back={t('back')} onBack={onBack}>
      <p>
        <span className={`phase ${phase}`}>{phaseName(phase)}</span>
      </p>
      {election.changed_manifest ? (
        <Notice kind="danger" title={t('changed_title')}>{t('changed')}</Notice>
      ) : (
        <>
          {running ? <Progress step={running} wide={election.proof_profile === 'babybear8'} /> : <ErrorNotice code={error} />}
          {!running && <Step election={election} />}
          {(ballot.step === 'counted' || ballot.step === 'other') && <Receipt election={election} />}
          {phase === 'final' && (
            <button type="button" className="primary" onClick={openResult}>
              {t('result')}
            </button>
          )}
        </>
      )}
      <h2>{t('schedule')}</h2>
      <dl>
        {['registration_cutoff', 'preparation_start', 'preparation_end', 'voting_start', 'voting_end'].map((k) => (
          <div key={k}>
            <dt>{t(k)}</dt>
            <dd>
              <Time seconds={schedule[k]} />
              {k === 'preparation_end' && election.announced_preparation_end && (
                <small>
                  {t('ended_early')} <Time seconds={election.announced_preparation_end} />
                </small>
              )}
            </dd>
          </div>
        ))}
        <div>
          <dt>{t('proof_profile')}</dt>
          <dd data-profile={election.proof_profile}>
            {PROFILE_NAMES[election.proof_profile]}
            <small>{t(`profile_${election.proof_profile}`)}</small>
          </dd>
        </div>
        <div>
          <dt>{t('id')}</dt>
          <dd>
            <Code>{id}</Code>
          </dd>
        </div>
      </dl>
    </Screen>
  );
}

/** A running step. `wide`: the election is of the BabyBear⁸ profile, whose proofs are larger. */
function Progress({ step, wide }) {
  const t = useTranslations('progress');
  return (
    <div className="progress" role="status">
      <progress aria-label={t('running')} />
      <p>{t(step)}</p>
      {wide && PROOF_STEPS.has(step) && <small>{t('wide')}</small>}
      <small>{t('keep_open')}</small>
    </div>
  );
}

function Step({ election }) {
  const t = useTranslations('election');
  const reason = useTranslations('rejected');
  const { operate, status } = useDevice();
  const now = useNow();
  const { id, phase, schedule, commitment, ballot } = election;

  // A ballot that was sent and has no receipt yet is asked for first, also after the election closed.
  if (ballot.step === 'cast') {
    return (
      <Notice kind="warning" title={t('cast_title')}>
        <p>{t('cast')}</p>
        <button type="button" className="primary" onClick={() => operate('resumeBallot', id)}>
          {t('resume')}
        </button>
      </Notice>
    );
  }
  if (ballot.step === 'counted' || ballot.step === 'other') return null;
  if (phase === 'registration') return <p>{t(status.registered ? 'registration_done' : 'registration_open')}</p>;
  if (phase === 'preparation') {
    if (commitment.step === 'accepted') return <Notice kind="success">{t('prepared')}</Notice>;
    const when = preparation(schedule, now);
    if (when === 'before') {
      return (
        <p>
          {t('prepare_from')} <Time seconds={schedule.preparation_start} />
        </p>
      );
    }
    // A commitment that was sent in time may still wait for its answer.
    if (when === 'over' && (commitment.step === 'none' || commitment.step === 'rejected')) {
      return <Notice kind="warning">{t('prepare_over')}</Notice>;
    }
    return (
      <>
        {commitment.step === 'rejected' && <Notice kind="danger">{reason(commitment.reason)}</Notice>}
        <p>{t('prepare_text')}</p>
        <button type="button" className="primary" onClick={() => operate('prepare', id)}>
          {t(commitment.step === 'none' || commitment.step === 'rejected' ? 'prepare' : 'prepare_resume')}
        </button>
      </>
    );
  }
  if (phase === 'voting') {
    return (
      <>
        {ballot.step === 'rejected' && <Notice kind="danger">{reason(ballot.reason)}</Notice>}
        {commitment.step !== 'accepted' && <Notice kind="warning">{t('not_prepared')}</Notice>}
        <Ballot election={election} />
      </>
    );
  }
  return (
    <>
      <p>{t(phase === 'counting' ? 'counting' : 'no_ballot')}</p>
      <p>{t('find_text')}</p>
      <button type="button" onClick={() => operate('findBallot', id)}>
        {t('find')}
      </button>
    </>
  );
}

/** The choice, then a summary to confirm: a ballot cannot be changed or taken back. */
function Ballot({ election }) {
  const t = useTranslations('election');
  const name = useChoiceName();
  const { operate } = useDevice();
  const [chosen, setChosen] = useState(null);
  const [confirming, setConfirming] = useState(false);
  const choices = [
    ...election.candidates.map((c, vote) => ({ vote, name: `${c.number}. ${c.name}`, description: c.description })),
    ...(election.blank_vote ? [{ vote: election.candidates.length, name: t('blank') }] : []),
  ];
  if (confirming) {
    return (
      <section className="confirm">
        <h2>{t('confirm')}</h2>
        <div className="choice">
          <CandidateImage election={election} vote={chosen} />
          <p>
            {name(election, chosen)}
            <ImageProblem election={election} vote={chosen} />
          </p>
        </div>
        <Notice kind="warning">{t('confirm_warning')}</Notice>
        <div className="actions">
          <button type="button" className="primary" onClick={() => operate('vote', election.id, chosen)}>
            {t('send')}
          </button>
          <button type="button" onClick={() => setConfirming(false)}>
            {t('change')}
          </button>
        </div>
      </section>
    );
  }
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        setConfirming(true);
      }}
    >
      <fieldset>
        <legend>{t('choose')}</legend>
        {choices.map((c) => (
          <label key={c.vote} className="option">
            <input type="radio" name="vote" checked={chosen === c.vote} onChange={() => setChosen(c.vote)} required />
            <CandidateImage election={election} vote={c.vote} />
            <span>
              <strong>{c.name}</strong>
              {c.description && <small>{c.description}</small>}
              <ImageProblem election={election} vote={c.vote} />
            </span>
          </label>
        ))}
      </fieldset>
      <button type="submit" className="primary">
        {t('review')}
      </button>
    </form>
  );
}

function Receipt({ election }) {
  const t = useTranslations('receipt');
  const name = useChoiceName();
  const { call } = useDevice();
  const { id, ballot, phase } = election;
  // Another ballot counted instead of this device's, or one from another device before this one sent any.
  const instead = ballot.step === 'other' && ballot.sent !== null;

  async function download() {
    // The file's name does not tell which election it belongs to.
    saveFile('receipt.json', 'application/json', await call('receiptFile', id));
  }
  return (
    <section className="receipt">
      {instead ? (
        <Notice kind="danger" title={t('other_title')}>
          <p>{t('other')}</p>
          <p>{t('other_sent', { choice: name(election, ballot.sent) })}</p>
        </Notice>
      ) : ballot.step === 'other' ? (
        <Notice kind="warning" title={t('found_title')}>{t('found')}</Notice>
      ) : (
        <Notice kind="success" title={t('counted_title')}>{t('counted')}</Notice>
      )}
      <h2>{t('title')}</h2>
      <dl>
        <div>
          <dt>{t('vote')}</dt>
          <dd>{name(election, ballot.receipt.vote)}</dd>
        </div>
        <div>
          <dt>{t('nullifier')}</dt>
          <dd>
            <Code>{ballot.receipt.nullifier}</Code>
          </dd>
        </div>
      </dl>
      <Notice kind="warning">{t('shows_vote')}</Notice>
      <ActionForm submit={t('download')} onSubmit={download} />
      <p>{t(phase === 'final' ? 'check_now' : 'check_later')}</p>
      {phase === 'final' && <VerifyLink id={id} />}
    </section>
  );
}

/** The link to the verifier. The N_e is after the `#`: the browser does not send that part to the site. */
export function VerifyLink({ id }) {
  const t = useTranslations('receipt');
  const { call } = useDevice();
  const [link, setLink] = useState(null);
  useEffect(() => {
    call('verifyLink', id).then(setLink, () => {});
  }, [id]);
  if (!link) return null;
  return (
    <p>
      {link.url ? (
        <a href={link.url} target="_blank" rel="noopener noreferrer">
          {t('verify')}
        </a>
      ) : (
        <>
          {t('verify_later')} <Code>{link.fragment}</Code>
        </>
      )}
    </p>
  );
}
