// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The wizard's form as plain data: what is wrong with each step, and the request it becomes. The limits are
// those of crates/core/src/manifest.rs and crates/api/src/images.rs (the tests compare them); the server
// checks everything again and has the last word.

import { blankPlan, emptyPlan, timesOf, wrongParts } from './plan.mjs';
import { parseLocal } from './times.mjs';

export const LIMITS = {
  candidates: 255,
  name: 200,
  description: 2_000,
  age: 150,
  /** Depth of the trees; 2^depth voters at most. */
  depth: 10,
  imageBytes: 100_000,
  imagesBytes: 2_000_000,
};

/** The wizard's steps before the summary, in their order. */
export const STEPS = ['ballot', 'voters', 'schedule'];
/** The schedule's times in the order they must follow. */
export const TIMES = ['registration_cutoff', 'preparation_start', 'preparation_end', 'voting_start', 'voting_end'];

/** An empty candidate. `key` only tells React which row is which. `image` is `{ bytes, data, url }` or `null`. */
export const emptyCandidate = () => ({ key: crypto.randomUUID(), name: '', description: '', image: null });

/** The proof profiles a draft can ask for (docs/proof-profiles.md), with their names. BabyBear⁴ comes first: the default. */
export const PROFILES = { babybear4: 'BabyBear⁴', babybear8: 'BabyBear⁸' };

/**
 * The proof profile of a manifest or a draft request: `{ key, group }`. A manifest has it as serde writes
 * `ProofProfile` (`{ babybear4: { group_size } }` or `'babybear8'`); a draft request only names it, and the
 * server adds BabyBear⁴'s group size (`group` is then `null`).
 */
export function profileOf(profile) {
  if (profile === 'babybear8') return { key: 'babybear8', group: null };
  return { key: 'babybear4', group: profile?.babybear4?.group_size ?? null };
}

/** A new form at `now` (Unix seconds), with a schedule that can be used as it is: that of `preset` (plan.mjs). */
export function emptyForm(now, preset) {
  const plan = emptyPlan(now, preset);
  return {
    name: '',
    candidates: [emptyCandidate(), emptyCandidate()],
    blank_vote: true,
    min_age: '18',
    max_age: '',
    provinces: [],
    max_voters: '1024',
    proof_profile: 'babybear4',
    /** How the schedule was chosen; the five times below are what counts. */
    plan,
    ...timesOf(plan, now),
  };
}

/**
 * A form with the content of another election: everything but its schedule, which must be chosen anew.
 *
 * @param manifest  a draft's or a published election's
 * @param images    the pictures that are at hand, `[{ number, data }]`
 */
export function copied(manifest, images) {
  const { min_age: min, max_age: max, provinces } = manifest.voter_criteria;
  const picture = (number) => {
    const data = images.find((i) => i.number === number)?.data;
    return data ? { bytes: atob(data).length, data } : null;
  };
  return {
    name: manifest.name,
    candidates: manifest.candidates.map((c) => ({ ...emptyCandidate(), name: c.name, description: c.description, image: picture(c.number) })),
    blank_vote: manifest.blank_vote,
    min_age: String(min),
    max_age: max === null ? '' : String(max),
    provinces: [...provinces],
    max_voters: String(2 ** manifest.tree_depth),
    proof_profile: profileOf(manifest.proof_profile).key,
    plan: blankPlan(),
    ...Object.fromEntries(TIMES.map((key) => [key, ''])),
  };
}

/** Whether a picture the manifest names is missing from `images`. */
export const lacksPictures = (manifest, images) => manifest.candidates.some((c) => c.image && !images.some((i) => i.number === c.number));

/** The form with the five times its plan gives at `now`; unchanged if they are typed or cannot be worked out. */
export function planned(form, now) {
  const times = form.plan.by === 'lengths' ? timesOf(form.plan, now) : null;
  return times ? { ...form, ...times } : form;
}

/** The smallest tree depth that holds `voters` voters. */
export const depthFor = (voters) => Math.max(1, Math.ceil(Math.log2(voters)));

/** Characters as the server counts them: code points. */
const length = (text) => [...text].length;
/** What the manifest keeps of typed text: no surrounding spaces, and line ends as `\n`. */
const clean = (text) => text.replace(/\r\n?/g, '\n').trim();
/** Whether `text` has a control character that the manifest refuses. */
const hasControl = (text) => /[^\P{Cc}\n]/u.test(text);
/** A whole number typed into a field, or `null`. */
const whole = (text) => (/^\d{1,9}$/.test(text.trim()) ? Number(text) : null);

/** Problems of the names, pictures and choices. */
function ballotProblems(form) {
  const out = [];
  const say = (code, values = {}) => out.push({ code, values });
  const check = (text, most, empty, long, values) => {
    if (empty && !text) say(empty, values);
    if (length(text) > most) say(long, { ...values, most });
    if (hasControl(text)) say('control_characters', { number: 0, ...values });
  };
  check(clean(form.name), LIMITS.name, 'name_missing', 'name_long', {});
  const names = form.candidates.map((c) => clean(c.name));
  form.candidates.forEach((c, i) => {
    const number = i + 1;
    check(names[i], LIMITS.name, 'candidate_missing', 'candidate_long', { number });
    check(clean(c.description), LIMITS.description, null, 'description_long', { number });
    if (names[i] && names.indexOf(names[i]) < i) say('candidate_twice', { number });
  });
  if (form.candidates.length + (form.blank_vote ? 1 : 0) < 2) say('choices_few');
  if (form.candidates.length === 0) say('candidates_none');
  if (form.candidates.length > LIMITS.candidates) say('candidates_many', { most: LIMITS.candidates });
  const bytes = form.candidates.reduce((sum, c) => sum + (c.image?.bytes ?? 0), 0);
  if (bytes > LIMITS.imagesBytes) say('pictures_large');
  return out;
}

/** Problems of the ages and the number of voters. */
function voterProblems(form) {
  const out = [];
  const [min, max, voters] = [whole(form.min_age), whole(form.max_age), whole(form.max_voters)];
  if (min === null || min > LIMITS.age) out.push({ code: 'min_age', values: { most: LIMITS.age } });
  if (form.max_age.trim() && (max === null || max > 255 || max < (min ?? 0))) out.push({ code: 'max_age', values: {} });
  const most = 2 ** LIMITS.depth;
  if (voters === null || voters < 1 || voters > most) out.push({ code: 'max_voters', values: { most } });
  return out;
}

/**
 * Problems of the five times: each must be there, in order, and the first must lie ahead. `field` is the
 * input to look at.
 */
function scheduleProblems(form, now) {
  if (form.plan.by === 'lengths') {
    const wrong = wrongParts(form.plan).map((field) => ({ code: `length_${field}`, field, values: {} }));
    if (form.plan.start === 'at' && parseLocal(form.plan.at) === null) wrong.unshift({ code: 'start_missing', field: 'at', values: {} });
    if (wrong.length > 0) return wrong;
    // The lengths keep the order; only the start can be wrong.
    if (parseLocal(form.registration_cutoff) > now) return [];
    return [{ code: form.plan.start === 'soon' ? 'moved' : 'cutoff_past', field: 'at', values: {} }];
  }
  const times = TIMES.map((key) => parseLocal(form[key]));
  if (times.includes(null)) return [{ code: 'time_missing', field: TIMES[times.indexOf(null)], values: {} }];
  const out = [];
  const say = (code, field) => out.push({ code, field, values: {} });
  const [cutoff, start, end, open, close] = times;
  if (cutoff <= now) say('cutoff_past', 'registration_cutoff');
  if (cutoff > start) say('preparation_early', 'preparation_start');
  if (start >= end) say('preparation_order', 'preparation_end');
  if (end > open) say('voting_early', 'voting_start');
  if (open >= close) say('voting_order', 'voting_end');
  return out;
}

/** What keeps `step` of the form from being finished: `[{ code, values, field? }]`, empty when it is in order. */
export function problems(step, form, now) {
  if (step === 'ballot') return ballotProblems(form);
  return step === 'voters' ? voterProblems(form) : scheduleProblems(form, now);
}

/** The body of `POST /v1/admin/drafts` (`zkv_api::admin::DraftRequest`) of a form without problems. */
export function request(form) {
  return {
    name: clean(form.name),
    candidates: form.candidates.map((c) => ({
      name: clean(c.name),
      description: clean(c.description),
      image: c.image?.data ?? null,
    })),
    blank_vote: form.blank_vote,
    voter_criteria: {
      min_age: whole(form.min_age),
      max_age: form.max_age.trim() ? whole(form.max_age) : null,
      provinces: [...form.provinces].sort((a, b) => a - b),
    },
    schedule: Object.fromEntries(TIMES.map((key) => [key, parseLocal(form[key])])),
    tree_depth: depthFor(whole(form.max_voters)),
    proof_profile: form.proof_profile,
  };
}
