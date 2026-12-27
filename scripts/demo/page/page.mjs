// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The page of `make demo`: asks the local server for the state every two seconds and shows it.

import { TEXTS } from './texts.mjs';

const $ = (id) => document.getElementById(id);
let language = navigator.language.startsWith('tr') ? 'tr' : 'en';
let last = null;
/** The balances of the chosen networks' wallets: `null` while they are read, `false` when that failed. */
let wallets = null;
/** The choice `wallets` belongs to, and the question the form shows. */
let walletsOf = '';
let shown = null;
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

function status({ state, voter, elections, signing, networks, question, declined, outage }) {
  if (question) return t('state_question');
  if (outage) return t('state_outage');
  if (declined) return t(declined === 'timeout' ? 'state_no_answer' : 'state_declined');
  if (state === 'starting' && live(networks)) return t('state_starting_live');
  if (state !== 'running' || elections.length > 0) return t(`state_${state}`);
  return t(voter && signing === 'panel' ? 'state_waiting' : 'state_preparing_voters');
}

/** The form's choice of networks. */
const chosen = () => {
  const form = new FormData($('setup'));
  const arweave = form.get('arweave') ?? 'local';
  // The tick for Sepolia is locked then, and a locked field is not part of the form's data.
  return { ethereum: arweave === 'arweave-mainnet' ? 'sepolia' : form.get('ethereum') ?? 'local', arweave };
};
const live = ({ ethereum, arweave }) => ethereum !== 'local' || arweave !== 'local';
/** On Arweave's main network the records stay for good. */
const permanent = ({ arweave }) => arweave === 'arweave-mainnet';
/** `key`, or its wording for a permanent election. */
const wording = (key, networks) => (permanent(networks) ? `${key}_permanent` : key);

/** What a permanent election leaves no choice about (scripts/demo/run.mjs, `options`), and the tick to give back. */
const FIXED = { signing: 'automatic', profile: 'babybear4' };
let ticked = null;
function lock() {
  const { elements } = $('setup');
  const on = permanent(chosen());
  if (on !== (ticked !== null)) {
    const sepolia = elements.ethereum.checked;
    elements.ethereum.checked = on || ticked;
    ticked = on ? sepolia : null;
  }
  elements.ethereum.disabled = on;
  for (const [name, value] of Object.entries(FIXED)) {
    for (const radio of elements[name]) {
      if (on && radio.value === value) radio.checked = true;
      radio.disabled = on && radio.value !== value;
    }
  }
  // The person votes as well: one place of the 64 is theirs, and the free allowance may leave fewer.
  elements.voters.max = on ? Math.max(2, wallets?.permanent?.voters ?? 63) : 64;
}

/** Whether the chosen wallets do not allow a start; without an answer the script still checks before it sends anything. */
function blocked() {
  if (!wallets) return false;
  if (Object.values(wallets).includes(null)) return true;
  const { permanent: account } = wallets;
  return Boolean(account) && (account.noCredits === false || (account.voters !== null && account.voters < 2));
}

/**
 * A decimal text with at most `places` places, cut and not rounded: a balance never looks larger than it is. An amount
 * too small for them is `<0.000001`, never 0.
 */
const short = (text, places) => {
  const [whole, part = ''] = text.split('.');
  const kept = part.slice(0, places).replace(/0+$/, '');
  const tiny = !kept && /^0*$/.test(whole) && /[1-9]/.test(part);
  const number = tiny ? `<0.${'1'.padStart(places, '0')}` : kept ? `${whole}.${kept}` : whole;
  return language === 'tr' ? number.replace('.', ',') : number;
};
/** `amount`, a whole number of the smallest unit as text, in units of 10^`decimals`. */
const units = (amount, decimals, places) => {
  const digits = amount.padStart(decimals + 1, '0');
  return short(`${digits.slice(0, -decimals)}.${digits.slice(-decimals)}`, places);
};
const megabytes = (bytes) => new Intl.NumberFormat(language, { maximumFractionDigits: 1 }).format(bytes / 1e6);

/** Replaces the entries of `list` only when they differ, so that a marked address stays marked between two polls. */
function fill(list, entries) {
  const next = document.createElement('dl');
  next.append(...entries);
  if (next.innerHTML !== list.innerHTML) list.replaceChildren(...next.childNodes);
}

/** The wallets as the entries of a list: name and address, then each balance. */
function walletRows() {
  if (!wallets) return [];
  const balance = (value, unit) => (value === null ? `${unit}: ${t('unread')}` : `${value} ${unit}`);
  return Object.entries(wallets).map(([name, w]) => {
    const entry = document.createElement('div');
    entry.append(row('dt', t(`wallet_${name}`)));
    if (!w) {
      entry.append(row('dd', t('wallet_missing'), 'missing'));
      return entry;
    }
    const free = w.freeBytes === null ? `${t('free')}: ${t('unread')}` : `${t('free')}: ${megabytes(w.freeBytes)} MB`;
    const amounts = {
      sepolia: () => [balance(w.eth && short(w.eth, 6), 'SepoliaETH')],
      solana: () => [balance(w.sol && short(w.sol, 4), 'devnet SOL'), balance(w.turboWinc && units(w.turboWinc, 12, 4), t('credits')), free],
      permanent: () => [free],
    }[name]();
    const address = document.createElement('dd');
    address.append(row('code', w.address));
    entry.append(address, ...amounts.map((a) => row('dd', a, 'amount')));
    if (name === 'permanent') {
      if (w.noCredits === false) entry.append(row('dd', t('has_credits'), 'missing'));
      if (w.voters !== null) entry.append(row('dd', w.voters < 2 ? t('no_room') : t('room').replace('{most}', w.voters), w.voters < 2 ? 'missing' : ''));
    }
    return entry;
  });
}

/** Reads the balances again when the choice changed, or when `again`. Nothing is asked for a local election. */
async function readWallets(choice, again = false) {
  const key = JSON.stringify(choice);
  if (key === walletsOf && !again) return;
  walletsOf = key;
  wallets = null;
  render();
  if (!live(choice)) return;
  let read = false;
  try {
    const answer = await fetch('/wallets', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: key });
    if (answer.ok) read = await answer.json();
  } catch {
    // Shown as "could not be read".
  }
  // Another choice was made meanwhile: its own answer is on the way.
  if (walletsOf !== key) return;
  wallets = read;
  render();
}

/** Minutes and seconds, `2:05`. */
const minutes = (seconds) => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;

/** The steps before the election: done, running (with its time) or still to come, and the programs' last line. */
function renderProgress(progress, waiting) {
  $('progress').hidden = !progress;
  if (!progress) return;
  const { steps, at, seconds, stepSeconds, line } = progress;
  const now = steps.indexOf(at);
  $('steps').replaceChildren(...steps.map((name, i) => {
    const running = i === now && !waiting;
    const entry = row('li', t(`step_${name}`), i < now ? 'done' : i > now ? '' : waiting ? 'waiting' : 'running');
    if (running) entry.append(row('span', ` ${minutes(stepSeconds)}`, 'time'));
    if (i === now) entry.setAttribute('aria-current', 'step');
    return entry;
  }));
  $('elapsed').textContent = t('elapsed').replace('{time}', minutes(seconds));
  // While the person is asked nothing runs, and the last line would say otherwise.
  $('last-line').textContent = waiting ? '' : line;
}

/** The open question: what it costs, the wallets and the time left. */
function renderQuestion(question) {
  $('question').hidden = !question;
  if (!question) {
    shown = null;
    return;
  }
  const { id, kind, until, shown: s } = question;
  if (shown !== id) {
    shown = id;
    // The balances as they are at the question, not as they were at the start.
    readWallets(last.networks, true);
  }
  const values = {
    sepolia: () => ({ cost: units(s.costWei, 18, 6), step: units(s.stepWei, 18, 6) }),
    'arweave-mainnet': () => ({ size: megabytes(s.bytes), free: megabytes(s.freeBytes) }),
  }[kind]?.() ?? { size: megabytes(s.bytes), credits: short(s.credits, 4), limit: short(s.limitCredits, 4), sol: short(s.sol, 4),
    // For the command: rounded up, and always with a dot.
    topup: String(Math.ceil(Number(s.sol) * 1000) / 1000) };
  $('allow').textContent = t(kind === 'arweave-mainnet' ? 'question_allow_permanent' : 'question_allow');
  $('question-title').textContent = t(`question_${kind}`);
  $('question-text').textContent = t(`question_${kind}_text`).replace(/\{(\w+)\}/g, (_, name) => values[name]);
  fill($('question-wallets'), walletRows());
  const left = Math.max(0, Math.round((until - Date.now()) / 1000));
  $('time-left').textContent = t('question_left').replace('{time}', minutes(left));
}

/** What the running election waits for: the person's signature, and the uploads before the count. */
function renderWaiting({ signature, uploads, joined, panel }) {
  $('signature').hidden = !signature;
  if (signature) {
    const { kind, name, start } = signature;
    const late = kind === 'voting_root' && Date.now() / 1000 >= start;
    $('signature-title').textContent = t(`sign_${kind}`);
    $('signature-text').textContent = t(late ? 'sign_voting_root_late' : `sign_${kind}_text`).replace('{name}', () => name).replace('{time}', clock(start));
    $('signature-open').hidden = !panel;
  }
  $('uploads').hidden = !uploads;
  if (uploads) {
    const { done, total, silent } = uploads;
    const bar = $('uploads-bar');
    bar.hidden = total === 0;
    Object.assign(bar, { max: Math.max(1, total), value: done });
    $('uploads-text').textContent = total === 0 ? '' : t('uploads').replace('{done}', done).replace('{total}', total);
    $('uploads-silent').hidden = !silent;
  }
  $('joined').hidden = !joined;
  $('joined').textContent = joined ? t('joined').replace('{name}', () => joined) : '';
}

const row = (tag, text, name = '') => Object.assign(document.createElement(tag), { textContent: text, className: name });

function render() {
  document.documentElement.lang = language;
  document.title = t('title');
  lock();
  for (const e of document.querySelectorAll('[data-text]')) e.textContent = t(e.dataset.text);
  for (const b of document.querySelectorAll('[data-language]')) b.setAttribute('aria-pressed', b.dataset.language === language);
  const byHand = new FormData($('setup')).get('signing') === 'panel';
  // Of the running election once there is one: the form is hidden then.
  const networks = last && last.state !== 'idle' ? last.networks : chosen();
  $('languages').setAttribute('aria-label', t('language'));
  $('banner').textContent = t(live(networks) ? wording('banner_live', networks) : 'banner');
  $('voters-hint').textContent = t(wording('voters_hint', chosen()));
  $('permanent').hidden = !permanent(chosen());
  // A BabyBear⁸ election has no aggregate proof: only the signed result goes to Ethereum.
  $('network-ethereum').textContent = t(new FormData($('setup')).get('profile') === 'babybear8' ? 'network_ethereum_wide' : 'network_ethereum');
  $('wallets').hidden = !live(networks);
  $('wallets-state').textContent = wallets === null ? t('wallets_reading') : wallets === false ? t('wallets_failed') : t(wording('wallets_test', networks));
  fill($('wallet-list'), walletRows());
  $('start').disabled = live(networks) && blocked();
  $('length-part').hidden = byHand;
  $('profile-panel').hidden = !byHand;
  if (!last) return;
  const { state, voter, elections, checks, lines, panel, signing, refused, question, declined, outage, partial, kept, atLimit, progress } = last;
  const up = state === 'running' || state === 'finished';
  $('setup').hidden = state !== 'idle';
  $('running').hidden = state === 'idle';
  if (state === 'idle') return;
  $('status').textContent = status(last);
  $('status').className = `status ${question ? 'asking' : state}`;
  $('at-limit').hidden = !atLimit;
  renderProgress(progress, Boolean(question));
  renderQuestion(question);
  renderWaiting(last);
  // devtool's own reason is in Turkish, as all its lines are.
  $('refused').hidden = !refused;
  $('refused').textContent = refused ? `${t('refused')} ${refused}` : '';
  $('partial').hidden = !partial;
  $('kept').hidden = !kept;
  $('kept').textContent = kept ? t('kept').replace('{id}', kept.id).replace('{folder}', kept.folder) : '';
  $('elections').replaceChildren(...elections.flatMap((e) => [row('strong', e.name), row('p', phase(e))]));
  $('doors').hidden = !up;
  const finished = state === 'finished';
  const open = elections.length === 0 || elections.some((e) => e.phase === 'registration');
  $('admin-text').textContent = t(finished ? 'admin_done' : signing === 'panel' && elections.length > 0 ? 'admin_sign' : `admin_${signing}`);
  $('voter-text').textContent = t(finished ? 'voter_done' : open ? 'voter_text' : 'voter_later');
  $('open-admin').hidden = !panel;
  document.querySelector('[href="/open/voter"]').hidden = !voter;
  $('verifier-text').textContent = t(!finished ? 'verifier_later' : live(networks) ? wording('verifier_text_live', networks) : 'verifier_text');
  document.querySelector('[href="/open/verifier"]').hidden = !finished;
  $('account').hidden = !voter;
  $('identity').textContent = voter?.identity ?? '';
  $('password').textContent = voter?.password ?? '';
  $('checks').replaceChildren(...checks.map((c) => row('li', `${c.name} (${c.detail})`, c.ok ? 'ok' : 'wrong')));
  $('lines').textContent = lines.join('\n');
  // After a no, or when the test network is down, the sentence above says why it ended.
  $('lines').hidden = lines.length === 0 || Boolean(declined) || outage;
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

$('setup').addEventListener('change', () => {
  render();
  readWallets(chosen());
});
$('wallets-again').addEventListener('click', () => readWallets(chosen(), true));
$('setup').addEventListener('submit', (event) => {
  event.preventDefault();
  ask('/start', {
    voters: $('voters').valueAsNumber,
    signing: new FormData($('setup')).get('signing'),
    length: $('length').value,
    cheating: $('cheating').checked,
    profile: new FormData($('setup')).get('profile'),
    ...chosen(),
    lang: language,
  });
});
const answer = (word) => {
  const id = last.question?.id;
  if (id === undefined) return;
  last = { ...last, question: null };
  render();
  ask('/answer', { id, word });
};
$('question').addEventListener('submit', (event) => {
  event.preventDefault();
  // The server and the script take the network's name for a yes: a yes to one network never fits another's question.
  if (last.question) answer(last.question.word);
});
$('decline').addEventListener('click', () => answer('no'));
$('stop').addEventListener('click', () => {
  // What was uploaded stays on Arweave for good and its share of the free allowance does not come back.
  if (last.state === 'running' && permanent(last.networks) && !window.confirm(t('stop_permanent'))) return;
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
// A browser may keep the ticks of an earlier visit.
readWallets(chosen());
await ask('/state');
// One question at a time: a slow answer must not be overtaken.
for (;;) {
  await new Promise((done) => setTimeout(done, 2_000));
  if (document.visibilityState === 'visible') await ask('/state');
}
