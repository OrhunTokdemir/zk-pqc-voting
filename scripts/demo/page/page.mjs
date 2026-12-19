// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The page of `make demo`: asks the local server for the state every two seconds and shows it.

import { TEXTS } from './texts.mjs';

const $ = (id) => document.getElementById(id);
let language = navigator.language.startsWith('tr') ? 'tr' : 'en';
let last = null;
const t = (key) => TEXTS[language][key];

/** Hours and minutes in Türkiye, like every other screen. */
const clock = (seconds) => new Date(seconds * 1000).toLocaleTimeString(language, { timeZone: 'Europe/Istanbul', hour: '2-digit', minute: '2-digit' });

/** The sentence for an election's phase and when it ends. */
function phase({ phase: name, schedule, wide }) {
  const now = Date.now() / 1000;
  const over = name === 'preparation' && now >= schedule.preparation_end;
  const end = { registration: 'registration_cutoff', preparation: over ? 'voting_start' : 'preparation_end', voting: 'voting_end' }[name];
  // A BabyBear⁸ election has no aggregation: its count checks every ballot proof.
  const key = over ? 'before_voting' : name === 'counting' && wide ? 'counting_recount' : name;
  return t(`phase_${key}`).replace('{time}', end ? clock(schedule[end]) : '');
}

function status({ state, voter, elections, signing }) {
  if (state !== 'running' || elections.length > 0) return t(`state_${state}`);
  return t(voter && signing === 'panel' ? 'state_waiting' : 'state_preparing_voters');
}

const row = (tag, text, name = '') => Object.assign(document.createElement(tag), { textContent: text, className: name });

function render() {
  document.documentElement.lang = language;
  document.title = t('title');
  for (const e of document.querySelectorAll('[data-text]')) e.textContent = t(e.dataset.text);
  for (const b of document.querySelectorAll('[data-language]')) b.setAttribute('aria-pressed', b.dataset.language === language);
  const byHand = new FormData($('setup')).get('signing') === 'panel';
  $('length-part').hidden = byHand;
  $('profile-panel').hidden = !byHand;
  if (!last) return;
  const { state, voter, elections, checks, lines, panel, signing, refused } = last;
  const up = state === 'running' || state === 'finished';
  $('setup').hidden = state !== 'idle';
  $('running').hidden = state === 'idle';
  if (state === 'idle') return;
  $('status').textContent = status(last);
  $('status').className = `status ${state}`;
  // devtool's own reason is in Turkish, as all its lines are.
  $('refused').hidden = !refused;
  $('refused').textContent = refused ? `${t('refused')} ${refused}` : '';
  $('elections').replaceChildren(...elections.flatMap((e) => [row('strong', e.name), row('p', phase(e))]));
  $('doors').hidden = !up;
  const finished = state === 'finished';
  const open = elections.length === 0 || elections.some((e) => e.phase === 'registration');
  $('admin-text').textContent = t(finished ? 'admin_done' : signing === 'panel' && elections.length > 0 ? 'admin_sign' : `admin_${signing}`);
  $('voter-text').textContent = t(finished ? 'voter_done' : open ? 'voter_text' : 'voter_later');
  document.querySelector('[href="/open/admin"]').hidden = !panel;
  document.querySelector('[href="/open/voter"]').hidden = !voter;
  $('verifier-text').textContent = t(finished ? 'verifier_text' : 'verifier_later');
  document.querySelector('[href="/open/verifier"]').hidden = !finished;
  $('account').hidden = !voter;
  $('identity').textContent = voter?.identity ?? '';
  $('password').textContent = voter?.password ?? '';
  $('checks').replaceChildren(...checks.map((c) => row('li', `${c.name} (${c.detail})`, c.ok ? 'ok' : 'wrong')));
  $('lines').textContent = lines.join('\n');
  $('lines').hidden = lines.length === 0;
  $('stop').disabled = state === 'stopping';
}

function problem(key) {
  $('problem').hidden = key === null;
  $('problem').textContent = key ? t(key) : '';
}

/** Asks the server; `false` if it refused or is gone. */
async function ask(path, body) {
  const options = body && { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) };
  try {
    const answer = await fetch(path, options);
    if (!answer.ok) {
      problem('problem');
      return;
    }
    last = await answer.json();
    problem(null);
  } catch {
    problem('lost');
  }
  render();
}

$('setup').addEventListener('change', render);
$('setup').addEventListener('submit', (event) => {
  event.preventDefault();
  ask('/start', {
    voters: $('voters').valueAsNumber,
    signing: new FormData($('setup')).get('signing'),
    length: $('length').value,
    cheating: $('cheating').checked,
    profile: new FormData($('setup')).get('profile'),
    lang: language,
  });
});
$('stop').addEventListener('click', () => {
  last = { ...last, state: 'stopping' };
  render();
  ask('/stop', {});
});
for (const b of document.querySelectorAll('[data-copy]')) {
  b.addEventListener('click', async () => {
    await navigator.clipboard.writeText($(b.dataset.copy).textContent);
    b.textContent = t('copied');
  });
}
for (const b of document.querySelectorAll('[data-language]')) {
  b.addEventListener('click', () => {
    language = b.dataset.language;
    render();
  });
}
render();
await ask('/state');
// One question at a time: a slow answer must not be overtaken.
for (;;) {
  await new Promise((done) => setTimeout(done, 2_000));
  if (document.visibilityState === 'visible') await ask('/state');
}
