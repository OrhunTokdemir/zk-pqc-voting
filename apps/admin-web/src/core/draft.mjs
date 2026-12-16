// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The wizard's form as plain data: what is wrong with each step, and the request it becomes. The limits are
// those of crates/core/src/manifest.rs and crates/api/src/images.rs (the tests compare them); the server
// checks everything again and has the last word.

import { parseLocal, toLocal } from './times.mjs';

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

/** A new form at `now` (Unix seconds), with a schedule that can be used as it is: whole hours, three days. */
export function emptyForm(now) {
  const hour = 3_600;
  const start = Math.ceil(now / hour) * hour;
  const after = (hours) => toLocal(start + hours * hour);
  return {
    name: '',
    candidates: [emptyCandidate(), emptyCandidate()],
    blank_vote: true,
    min_age: '18',
    max_age: '',
    provinces: [],
    max_voters: '1024',
    registration_cutoff: after(24),
    preparation_start: after(24),
    preparation_end: after(48),
    voting_start: after(48),
    voting_end: after(72),
  };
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

/** Problems of the five times: each must be there, in order, and the first must lie ahead. */
function scheduleProblems(form, now) {
  const times = TIMES.map((key) => parseLocal(form[key]));
  if (times.includes(null)) return [{ code: 'time_missing', values: {} }];
  const out = [];
  const [cutoff, start, end, open, close] = times;
  if (cutoff <= now) out.push({ code: 'cutoff_past', values: {} });
  if (cutoff > start) out.push({ code: 'preparation_early', values: {} });
  if (start >= end) out.push({ code: 'preparation_order', values: {} });
  if (end > open) out.push({ code: 'voting_early', values: {} });
  if (open >= close) out.push({ code: 'voting_order', values: {} });
  return out;
}

/** What keeps `step` of the form from being finished: `[{ code, values }]`, empty when it is in order. */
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
  };
}
