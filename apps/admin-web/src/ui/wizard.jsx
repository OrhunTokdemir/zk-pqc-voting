// SPDX-License-Identifier: MIT OR Apache-2.0
'use client';

import { useEffect, useState } from 'react';
import { useFormatter, useTranslations } from 'use-intl';
import { ErrorNotice, Field, Notice, Screen, useNow } from '../../../voter-web/src/ui/parts.jsx';
import { PROFILES, STEPS, TIMES, LIMITS, copied, emptyCandidate, emptyForm, lacksPictures, planned, problems, request } from '../core/draft.mjs';
import { PARTS, PRESETS, UNITS, timesOf } from '../core/plan.mjs';
import { PROVINCES } from '../core/provinces.mjs';
import { parseLocal } from '../core/times.mjs';
import { Ballot, Voters } from './manifest.jsx';
import { usePanel } from './panel.jsx';
import { shrink } from './picture.mjs';
import { Portrait, Schedule } from './pieces.jsx';

const now = () => Math.floor(Date.now() / 1000);

/**
 * The content to copy for a new election: the draft it was made from, with its pictures. It stays after the
 * publication. An election that was not prepared in the panel has none; then its manifest is copied, which
 * names the pictures but does not hold them.
 */
async function source(ask, id) {
  try {
    return await ask(`/v1/admin/drafts/${id}`);
  } catch (e) {
    if (e.message !== 'not_found') throw e;
    const { manifest } = await ask(`/v1/admin/elections/${id}`);
    return { manifest, images: [] };
  }
}

/** A new election; `copy` is the id of the one whose content it starts with, if any. */
export function Wizard({ copy, ...rest }) {
  const t = useTranslations('wizard');
  const app = useTranslations('app');
  const { ask, session } = usePanel();
  const [from, setFrom] = useState(null);
  const [error, setError] = useState(null);
  useEffect(() => {
    let gone = false;
    if (copy) source(ask, copy).then((s) => gone || setFrom(s), (e) => gone || setError(e));
    return () => {
      gone = true;
    };
  }, [ask, copy]);
  if (!copy) return <Steps {...rest} start={() => emptyForm(now(), session?.trial ? 'quick' : 'day')} />;
  if (!from) {
    return (
      <Screen title={t('title')} back={rest.back} onBack={rest.onBack}>
        {error ? <ErrorNotice code={error.message} detail={error.detail} /> : <p aria-live="polite">{app('loading')}</p>}
      </Screen>
    );
  }
  const note = (
    <Notice>
      {t('copied', { name: from.manifest.name })}
      {lacksPictures(from.manifest, from.images) && <p>{t('copied_no_pictures')}</p>}
    </Notice>
  );
  return <Steps {...rest} start={() => copied(from.manifest, from.images)} note={note} />;
}

/**
 * A new election in three steps and a summary. Creating it makes a draft only: it is published by the
 * signature on the next screen, which shows the whole content again as the server completed it.
 */
function Steps({ start, note, back, onBack, onCreated }) {
  const t = useTranslations('wizard');
  const { ask } = usePanel();
  const [form, setForm] = useState(start);
  const [at, setAt] = useState(0);
  const [found, setFound] = useState([]);
  const [error, setError] = useState(null);
  const [sending, setSending] = useState(false);
  const step = STEPS[at];
  const set = (change) => {
    setForm((f) => ({ ...f, ...change }));
    // The list was about the form before this change.
    setFound([]);
  };
  const go = (next) => {
    setFound([]);
    setError(null);
    setAt(next);
  };

  async function next(event) {
    event.preventDefault();
    if (sending) return;
    if (step) {
      // The times follow from the plan at this moment, and stay as the summary shows them.
      const ready = step === 'schedule' ? planned(form, now()) : form;
      const wrong = problems(step, ready, now());
      setForm(ready);
      if (wrong.length > 0) setFound(wrong);
      else go(at + 1);
      return;
    }
    // Time has passed since the schedule was typed.
    const late = STEPS.findIndex((s) => problems(s, form, now()).length > 0);
    if (late >= 0) {
      go(late);
      setFound(problems(STEPS[late], form, now()));
      return;
    }
    setSending(true);
    setError(null);
    try {
      const { election_id: id } = await ask('/v1/admin/drafts', { body: request(form) });
      onCreated(id);
    } catch (e) {
      setError(e);
      setSending(false);
    }
  }

  return (
    <Screen title={t('title')} back={back} onBack={onBack}>
      <ol className="steps">
        {[...STEPS, 'summary'].map((s, i) => (
          <li key={s} aria-current={i === at ? 'step' : undefined}>
            {t(`step_${s}`)}
          </li>
        ))}
      </ol>
      {at === 0 && note}
      <form onSubmit={next} autoComplete="off" noValidate>
        {step === 'ballot' && <BallotStep form={form} set={set} />}
        {step === 'voters' && <VotersStep form={form} set={set} />}
        {step === 'schedule' && <ScheduleStep form={form} set={set} wrong={new Set(found.map((p) => p.field))} />}
        {!step && <Summary form={form} />}
        {found.length > 0 && (
          <Notice kind="danger" title={t('fix')}>
            <ul>
              {found.map((p) => (
                <li key={`${p.code}-${p.values.number ?? ''}`}>{t(`problem_${p.code}`, p.values)}</li>
              ))}
            </ul>
          </Notice>
        )}
        <ErrorNotice code={error?.message} detail={error?.detail} />
        <p className="actions">
          {at > 0 && (
            <button type="button" onClick={() => go(at - 1)}>
              {t('previous')}
            </button>
          )}
          <button type="submit" className="primary" disabled={sending} aria-busy={sending}>
            {t(step ? 'next' : 'create')}
          </button>
        </p>
      </form>
    </Screen>
  );
}

function BallotStep({ form, set }) {
  const t = useTranslations('wizard');
  const { candidates } = form;
  const change = (i, values) => set({ candidates: candidates.map((c, j) => (j === i ? { ...c, ...values } : c)) });
  /** Swaps candidate `i` with the one before it. */
  const up = (i) => set({ candidates: candidates.toSpliced(i - 1, 2, candidates[i], candidates[i - 1]) });
  return (
    <>
      <Field label={t('name')} value={form.name} onChange={(e) => set({ name: e.target.value })} />
      <h2>{t('candidates')}</h2>
      <p>{t('order')}</p>
      {candidates.map((c, i) => (
        <CandidateFields
          key={c.key}
          number={i + 1}
          candidate={c}
          change={(values) => change(i, values)}
          up={i > 0 ? () => up(i) : null}
          remove={candidates.length > 1 ? () => set({ candidates: candidates.toSpliced(i, 1) }) : null}
        />
      ))}
      {candidates.length < LIMITS.candidates && (
        <button type="button" onClick={() => set({ candidates: [...candidates, emptyCandidate()] })}>
          {t('add')}
        </button>
      )}
      <label className="check">
        <input type="checkbox" checked={form.blank_vote} onChange={(e) => set({ blank_vote: e.target.checked })} /> {t('blank')}
      </label>
    </>
  );
}

function CandidateFields({ number, candidate, change, up, remove }) {
  const t = useTranslations('wizard');
  const [error, setError] = useState(null);
  async function choose(event) {
    const [file] = event.target.files;
    // The same file can be chosen again after an error.
    event.target.value = '';
    if (!file) return;
    setError(null);
    try {
      change({ image: await shrink(file) });
    } catch (e) {
      setError(e);
    }
  }
  return (
    <fieldset className="box">
      <legend>{t('candidate', { number })}</legend>
      <div className="candidate">
        <Portrait data={candidate.image?.data} />
        <div>
          <Field label={t('candidate_name')} value={candidate.name} onChange={(e) => change({ name: e.target.value })} />
          <div className="field">
            <label htmlFor={`d-${candidate.key}`}>{t('description')}</label>
            <textarea id={`d-${candidate.key}`} rows={2} value={candidate.description} onChange={(e) => change({ description: e.target.value })} />
          </div>
          <Field label={t('picture')} hint={t('picture_hint')} type="file" accept="image/*" onChange={choose} />
          <ErrorNotice code={error?.message} />
          <p className="actions">
            {candidate.image && (
              <button type="button" onClick={() => change({ image: null })}>
                {t('picture_remove')}
              </button>
            )}
            {up && (
              <button type="button" onClick={up}>
                {t('up')}
              </button>
            )}
            {remove && (
              <button type="button" onClick={remove}>
                {t('remove')}
              </button>
            )}
          </p>
        </div>
      </div>
    </fieldset>
  );
}

function VotersStep({ form, set }) {
  const t = useTranslations('wizard');
  const format = useFormatter();
  const chosen = new Set(form.provinces);
  const toggle = (code) => set({ provinces: chosen.has(code) ? form.provinces.filter((p) => p !== code) : [...form.provinces, code] });
  return (
    <>
      <div className="side-by-side">
        <Field label={t('min_age')} hint={t('age_hint')} inputMode="numeric" value={form.min_age} onChange={(e) => set({ min_age: e.target.value })} />
        <Field label={t('max_age')} hint={t('max_age_hint')} inputMode="numeric" value={form.max_age} onChange={(e) => set({ max_age: e.target.value })} />
      </div>
      <Field
        label={t('max_voters')}
        hint={t('max_voters_hint', { most: 2 ** LIMITS.depth })}
        inputMode="numeric"
        value={form.max_voters}
        onChange={(e) => set({ max_voters: e.target.value })}
      />
      {/* The proof profile is signed with the rest: it decides the voters' proofs, how the count is proved and what
          a verifier downloads (docs/proof-profiles.md). */}
      <fieldset>
        <legend>{t('proof_profile')}</legend>
        {Object.entries(PROFILES).map(([key, name]) => (
          <label key={key} className="check">
            <input type="radio" name="proof_profile" checked={form.proof_profile === key} onChange={() => set({ proof_profile: key })} /> {name}
            <small>{t(`profile_${key}`)}</small>
          </label>
        ))}
      </fieldset>
      <fieldset>
        <legend>{t('provinces')}</legend>
        <p>{form.provinces.length === 0 ? t('provinces_all') : t('provinces_chosen', { count: form.provinces.length })}</p>
        <div className="provinces">
          {PROVINCES.map((name, i) => (
            <label key={name} className="check">
              <input type="checkbox" checked={chosen.has(i + 1)} onChange={() => toggle(i + 1)} /> {format.number(i + 1)} {name}
            </label>
          ))}
        </div>
      </fieldset>
    </>
  );
}

/** When the election starts and how long its parts last, with the dates that follow; or all five dates typed. */
function ScheduleStep({ form, set, wrong }) {
  const t = useTranslations('wizard');
  const { plan } = form;
  const change = (values) => set({ plan: { ...plan, ...values } });
  if (plan.by === 'dates') {
    return (
      <>
        <p>{t('zone')}</p>
        <TypedTimes form={form} set={set} wrong={wrong} />
        <button type="button" className="link" onClick={() => change({ by: 'lengths' })}>
          {t('by_lengths')}
        </button>
      </>
    );
  }
  return (
    <>
      <p>{t('presets')}</p>
      <p className="actions">
        {Object.entries(PRESETS).map(([key, preset]) => (
          <button key={key} type="button" onClick={() => change(preset)}>
            {t(`preset_${key}`)}
          </button>
        ))}
      </p>
      <fieldset>
        <legend>{t('start')}</legend>
        {['soon', 'at'].map((start) => (
          <label key={start} className="check">
            <input type="radio" name="start" checked={plan.start === start} onChange={() => change({ start })} /> {t(`start_${start}`)}
          </label>
        ))}
        {plan.start === 'at' && (
          <Field
            label={t('start_date')}
            hint={t('hint_registration_cutoff')}
            type="datetime-local"
            value={plan.at}
            aria-invalid={wrong.has('at')}
            onChange={(e) => change({ at: e.target.value })}
          />
        )}
      </fieldset>
      {PARTS.map((key) => (
        <Length key={key} name={key} length={plan[key]} wrong={wrong.has(key)} change={(values) => change({ [key]: { ...plan[key], ...values } })} />
      ))}
      <Planned plan={plan} />
      {/* The typed times begin with what the plan gives now. */}
      <button type="button" className="link" onClick={() => set({ ...planned(form, now()), plan: { ...plan, by: 'dates' } })}>
        {t('by_dates')}
      </button>
    </>
  );
}

/** A number and its unit. */
function Length({ name, length, wrong, change }) {
  const t = useTranslations('wizard');
  return (
    <div className="length">
      <Field
        label={t(`length_${name}`)}
        hint={t(`length_${name}_hint`)}
        inputMode="numeric"
        value={length.amount}
        aria-invalid={wrong}
        onChange={(e) => change({ amount: e.target.value })}
      />
      <select aria-label={t(`length_${name}_unit`)} value={length.unit} onChange={(e) => change({ unit: e.target.value })}>
        {Object.keys(UNITS).map((unit) => (
          <option key={unit} value={unit}>
            {t(`unit_${unit}`)}
          </option>
        ))}
      </select>
    </div>
  );
}

/** The dates the plan gives right now; they move along while it starts "as soon as possible". */
function Planned({ plan }) {
  const t = useTranslations('wizard');
  const times = timesOf(plan, useNow());
  return (
    <section className="box" aria-label={t('dates')}>
      <h2>{t('dates')}</h2>
      {times ? <Schedule schedule={Object.fromEntries(TIMES.map((key) => [key, parseLocal(times[key])]))} /> : <p>{t('dates_none')}</p>}
      <p>{t('zone')}</p>
    </section>
  );
}

function TypedTimes({ form, set, wrong }) {
  const t = useTranslations('wizard');
  const name = useTranslations('schedule');
  return TIMES.map((key) => (
    <Field
      key={key}
      label={name(key)}
      hint={t(`hint_${key}`)}
      type="datetime-local"
      value={form[key]}
      aria-invalid={wrong.has(key)}
      onChange={(e) => set({ [key]: e.target.value })}
    />
  ));
}

/** The request as it would be sent, through the same components that show a manifest. */
function Summary({ form }) {
  const t = useTranslations('wizard');
  const name = useTranslations('schedule');
  const manifestText = useTranslations('manifest');
  const draft = request(form);
  const candidates = draft.candidates.map((c, i) => ({ ...c, number: i + 1 }));
  const images = candidates.filter((c) => c.image).map((c) => ({ number: c.number, data: c.image }));
  return (
    <>
      <p>{t('summary')}</p>
      <p>
        <strong>{draft.name}</strong>
      </p>
      <Ballot manifest={{ ...draft, candidates }} images={images} />
      <h2>{manifestText('voters')}</h2>
      <Voters manifest={draft} />
      <h2>{name('title')}</h2>
      <Schedule schedule={draft.schedule} />
    </>
  );
}
