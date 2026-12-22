// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The setup page. Everything it shows comes from the server's status answers, which hold no secret; values are
// put on the page with textContent only. A secret typed here is sent once, in a POST to this computer, and the
// input is emptied right after, whether the save worked or not. A wallet key is looked at here first
// (key-check.js): something that is not a key is named next to its field and never sent.

import { readKey } from './key-check.js';
import { fill, MESSAGES } from './messages.js';

let lang = (localStorage.getItem('setup-lang') ?? (navigator.language.startsWith('tr') ? 'tr' : 'en')) === 'tr' ? 'tr' : 'en';
let m = MESSAGES[lang];
let csrf = null;
let current = null; // the last status answer
let lastBalances = null;
let flash = null; // {kind, text, key?} shown in the field `key`, or above the groups
const opened = new Set(); // the folded parts the person opened; the page is drawn again after every save

const app = document.getElementById('app');

/** Creates an element with attributes and children (strings become text nodes). */
function el(tag, attrs = {}, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null || v === false) continue;
    if (k === 'class') e.className = v;
    else if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else e.setAttribute(k, v === true ? '' : v);
  }
  for (const c of children.flat()) if (c !== null && c !== undefined) e.append(typeof c === 'string' ? document.createTextNode(c) : c);
  return e;
}

function showOnly(text, kind = 'bad') {
  app.replaceChildren(el('div', { class: `notice ${kind}` }, text));
}

async function call(method, path, body) {
  const headers = { 'content-type': 'application/json' };
  if (csrf) headers['x-csrf-token'] = csrf;
  const res = await fetch(path, { method, headers, body: body === undefined ? undefined : JSON.stringify(body), credentials: 'same-origin', cache: 'no-store' });
  const data = await res.json().catch(() => ({}));
  if (res.status === 401) {
    // No session yet and no link: the page was opened without the terminal's link.
    showOnly(data.error === 'link' ? m.link_used : csrf ? m.session_over : m.need_link);
    throw new Error('stop');
  }
  return { ok: res.ok, status: res.status, data };
}

const labelOf = (key) => m.fields[key]?.[0] ?? key;

/** The text of an error answer: the page's own text for a known mistake, the server's (value-free) reason, else the code's message. */
function errorText(data) {
  if (Array.isArray(data.problems) && data.problems.length) {
    return data.problems.map((p) => `${labelOf(p.key)}: ${m.key_errors[p.code] ?? p.reason}`).join('; ');
  }
  return m.errors[data.error] ?? m.errors.internal;
}

/** A part that can be folded; it stays as the person left it when the page is drawn again. */
function fold(id, summary, ...children) {
  const d = el('details', { class: 'fold', id, open: opened.has(id) }, el('summary', {}, summary), ...children.flat());
  d.addEventListener('toggle', () => (d.open ? opened.add(id) : opened.delete(id)));
  return d;
}

function badge(s) {
  if (s.problem) return el('span', { class: 'badge problem' }, m.problem);
  return el('span', { class: `badge ${s.set ? 'set' : 'unset'}` }, s.set ? m.set : m.unset);
}

async function submit(key, value, { replace = false } = {}) {
  const r = await call('POST', '/api/save', { values: { [key]: value }, replace: replace ? [key] : [] });
  if (r.ok) {
    const wallet = r.data.status.groups.flatMap((g) => g.fields).find((f) => f.key === key)?.address;
    const text = r.data.changed.length ? fill(m.saved, { keys: r.data.changed.map(labelOf).join(', ') }) : m.nothing_changed;
    flash = { kind: 'good', key, text: wallet ? `${text} ${m.compare_address}` : text };
    current = r.data.status;
    render();
    loadBalances();
  } else {
    flash = { kind: 'bad', key, text: fill(m.error, { reason: errorText(r.data) }) };
    render();
  }
}

/** The input of a wallet key: says what was pasted while it is still here. */
function walletForm(def, s, label) {
  const input = el('input', { type: 'password', autocomplete: 'off', spellcheck: 'false', 'aria-label': label, name: `f-${def.key.toLowerCase()}` });
  const hint = el('div', { class: 'hint', role: 'status' });
  const say = (kind, text) => { hint.className = `hint ${kind}`; hint.textContent = text; };
  const look = () => {
    if (input.value === '') return say('', '');
    const r = readKey(def.wallet, input.value);
    if (r.ok) return say('good', m.key_ok);
    // A recovery phrase opens every account of the wallet: it does not stay in the field either.
    if (r.code === 'phrase') input.value = '';
    return say('bad', m.key_errors[r.code]);
  };
  input.addEventListener('input', look);
  const form = el('form', { autocomplete: 'off' }, input, el('button', { type: 'submit' }, s.set ? m.replace : m.save));
  form.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const r = readKey(def.wallet, input.value);
    if (!r.ok) {
      if (r.code === 'empty') say('bad', m.key_errors.empty);
      else look();
      return;
    }
    input.value = '';
    say('', '');
    if (s.set && !confirm(m.confirm_replace)) return;
    await submit(def.key, r.key, { replace: s.set });
  });
  const guide = m.guides[def.key];
  return [form, hint, fold(`guide-${def.key}`, guide.title, el('ol', {}, guide.steps.map((step) => el('li', {}, step))))];
}

function fieldRow(def, s) {
  const [label, help] = m.fields[def.key] ?? [def.key, ''];
  const state = el('div', { class: 'state' }, badge(s));
  if (s.problem === 'legacy') state.append(' ', m.legacy_field);
  else if (s.problem) state.append(' ', el('span', { class: 'reason' }, s.problem));
  if (s.address) state.append(el('div', {}, `${m.address}: `, el('span', { class: 'mono' }, s.address)));

  let form;
  if (def.kind === 'wallet' && def.file) {
    // The JWK file is read here and sent once; the input is emptied afterwards.
    const input = el('input', { type: 'file', accept: '.json,application/json', 'aria-label': label });
    form = el('form', { autocomplete: 'off' }, input);
    input.addEventListener('change', async () => {
      const file = input.files?.[0];
      input.value = '';
      if (!file) return;
      if (s.set && !confirm(m.confirm_replace)) return;
      const text = await file.text();
      await submit(def.key, text, { replace: s.set });
    });
  } else if (def.kind === 'wallet') {
    form = walletForm(def, s, label);
  } else if (def.secret) {
    const input = el('input', { type: 'password', autocomplete: 'off', spellcheck: 'false', 'aria-label': label, name: `f-${def.key.toLowerCase()}` });
    const clearBtn = def.optional && s.set ? el('button', { type: 'button', class: 'secondary', onclick: async () => { if (confirm(m.confirm_clear)) await submit(def.key, ''); } }, m.clear) : null;
    form = el('form', { autocomplete: 'off' }, input, el('button', { type: 'submit' }, m.save), clearBtn);
    form.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const v = input.value;
      input.value = '';
      if (v) await submit(def.key, v);
    });
  } else if (def.choices) {
    const select = el('select', { 'aria-label': label }, def.choices.map((c) => el('option', { value: c, selected: c === s.value }, c)));
    form = el('form', { autocomplete: 'off' }, select, el('button', { type: 'submit' }, m.save));
    form.addEventListener('submit', (ev) => { ev.preventDefault(); submit(def.key, select.value); });
  } else {
    const input = el('input', { type: 'text', autocomplete: 'off', spellcheck: 'false', 'aria-label': label, value: s.value ?? '' });
    form = el('form', { autocomplete: 'off' }, input, el('button', { type: 'submit' }, m.save));
    form.addEventListener('submit', (ev) => { ev.preventDefault(); submit(def.key, input.value.trim()); });
  }
  return el('div', { class: 'field' },
    el('div', {}, el('span', { class: 'name' }, label), el('span', { class: 'key' }, def.key)),
    el('div', {}, state,
      flash?.key === def.key ? el('div', { class: `notice ${flash.kind}`, role: 'status' }, flash.text) : null,
      help ? el('div', { class: 'help' }, help) : null, form));
}

/** A group's rows: the wallet first; where there is one, the settings that have a working default are folded. */
function groupRows(g) {
  const row = (f) => fieldRow({ key: f.key, ...f.def }, f);
  const wallets = g.fields.filter((f) => f.def.kind === 'wallet');
  const others = g.fields.filter((f) => f.def.kind !== 'wallet');
  if (!wallets.length || !others.length) return g.fields.map(row);
  return [...wallets.map(row), fold(`more-${g.id}`, m.more, others.map(row))];
}

/** What a run on the test networks needs, step by step, and the commands once everything is there. */
function testNetworksSection(s) {
  const fields = s.groups.flatMap((g) => g.fields);
  const ready = (key) => Boolean(fields.find((f) => f.key === key)?.address);
  const on = s.networks === 'test';
  const step = (done, ...text) => el('li', {}, el('span', { class: `badge ${done ? 'set' : 'unset'}` }, done ? m.done : m.todo), ' ', text);
  const choose = (networks, text, kind) => el('button', { type: 'button', class: kind, onclick: async () => {
    if (s.networks === 'custom' && !confirm(m.confirm_networks)) return;
    const r = await call('POST', '/api/networks', { networks });
    if (r.ok) {
      flash = { kind: 'good', text: m.networks_saved[networks] };
      current = r.data.status;
    } else flash = { kind: 'bad', text: fill(m.error, { reason: errorText(r.data) }) };
    render();
  } }, text);
  const wallets = ['SEPOLIA_PRIVATE_KEY_FILE', 'SOLANA_PRIVATE_KEY_FILE'];
  return el('section', { id: 'test-networks' },
    el('h2', {}, m.test_title), el('p', { class: 'help' }, m.test_help),
    el('ol', { class: 'steps' },
      step(ready(wallets[0]), el('a', { href: '#group-ethereum' }, labelOf(wallets[0]))),
      step(ready(wallets[1]), el('a', { href: '#group-solana' }, labelOf(wallets[1]))),
      step(on, `${m.networks[s.networks]} `, on ? choose('local', m.use_local, 'secondary') : choose('test', m.use_test))),
    on && wallets.every(ready)
      ? [el('p', {}, m.next), el('pre', { class: 'mono' }, m.commands.join('\n'))]
      : null);
}

function devkeysTable(group) {
  const rows = group.devkeys.map((d) => el('tr', {}, el('td', { class: 'mono' }, d.path ?? d.key), el('td', {}, m.devkeys[d.state])));
  const button = el('button', { type: 'button', onclick: async () => {
    const r = await call('POST', '/api/generate', { group: group.id });
    if (r.ok) {
      const made = r.data.results.filter((x) => x.status === 'created').map((x) => x.key);
      flash = { kind: 'good', text: made.length ? fill(m.generated, { keys: made.join(', ') }) : m.generated_none };
      current = r.data.status;
    } else flash = { kind: 'bad', text: fill(m.error, { reason: errorText(r.data) }) };
    render();
  } }, m.generate);
  return [el('table', {}, el('tr', {}, el('th', {}, m.devkey_file), el('th', {}, m.devkey_state)), rows),
    group.devkeys.some((d) => d.state === 'missing') ? el('p', {}, button) : null];
}

function balancesSection() {
  const b = lastBalances;
  const rows = [];
  const value = (v) => (v === null || v === undefined ? m.unread : v);
  if (b?.sepolia) rows.push([m.fields.SEPOLIA_PRIVATE_KEY_FILE[0], b.sepolia.address, `${m.sepolia_balance}: ${value(b.sepolia.eth)} SepoliaETH`]);
  if (b?.solana) rows.push([m.fields.SOLANA_PRIVATE_KEY_FILE[0], b.solana.address, `${m.sol_balance}: ${value(b.solana.sol)} · ${m.turbo_credit}: ${value(b.solana.turboWinc)}`]);
  if (b?.arweave) rows.push([m.fields.ARWEAVE_JWK_FILE[0], b.arweave.address, '']);
  return el('section', { id: 'balances' },
    el('h2', {}, m.balances), el('p', { class: 'help' }, m.balances_help),
    rows.length
      ? el('table', {}, rows.map(([name, address, amounts]) => el('tr', {}, el('td', {}, name), el('td', { class: 'mono' }, address), el('td', {}, amounts))))
      : el('p', {}, b ? m.no_wallets : '…'),
    el('p', {}, el('button', { type: 'button', class: 'secondary', onclick: () => loadBalances() }, m.refresh)));
}

function render() {
  document.documentElement.lang = lang;
  document.getElementById('title').textContent = m.title;
  document.getElementById('lang').textContent = m.other_lang;
  document.getElementById('quit').textContent = m.close;
  if (!current) return;
  const s = current;
  const parts = [el('p', {}, m.intro)];
  const config = s.source === '.env' ? fill(m.config_env, { mode: s.envMode }) : m.config_none;
  parts.push(el('p', { class: 'status-line' }, config, ' · ', fill(m.profiles, s.profiles)));
  if (s.envMode && s.envMode !== '600') parts.push(el('div', { class: 'notice' }, m.config_mode_bad));
  if (s.legacy.length) {
    parts.push(el('div', { class: 'notice' }, fill(m.legacy, { keys: s.legacy.join(', ') }), ' ',
      el('button', { type: 'button', onclick: async () => {
        const r = await call('POST', '/api/migrate', {});
        if (r.ok) {
          const text = [r.data.moved.length ? fill(m.migrated, { keys: r.data.moved.join(', ') }) : '',
            ...r.data.skipped.map((x) => fill(m.migrate_skipped, x))].filter(Boolean).join(' ');
          flash = { kind: r.data.skipped.length ? 'bad' : 'good', text: text || m.nothing_changed };
          current = r.data.status;
          loadBalances();
        } else flash = { kind: 'bad', text: fill(m.error, { reason: errorText(r.data) }) };
        render();
      } }, m.migrate)));
  }
  if (flash && !flash.key) parts.push(el('div', { class: `notice ${flash.kind}`, role: 'status' }, flash.text));
  parts.push(testNetworksSection(s));
  for (const g of s.groups) {
    const [title, help] = m.groups[g.id];
    parts.push(el('section', { id: `group-${g.id}` }, el('h2', {}, title), el('p', { class: 'help' }, help),
      groupRows(g),
      g.devkeys.length ? devkeysTable(g) : null));
  }
  parts.push(balancesSection());
  app.replaceChildren(...parts);
}

async function loadBalances() {
  const r = await call('GET', '/api/balances');
  if (r.ok) {
    lastBalances = r.data;
    // Only this section: drawing the whole page again would empty a field someone is typing in.
    document.getElementById('balances')?.replaceWith(balancesSection());
  }
}

document.getElementById('lang').addEventListener('click', () => {
  lang = lang === 'tr' ? 'en' : 'tr';
  m = MESSAGES[lang];
  localStorage.setItem('setup-lang', lang);
  render();
});

document.getElementById('quit').addEventListener('click', async () => {
  if (csrf) await call('POST', '/api/quit', {}).catch(() => {});
  csrf = null;
  showOnly(m.closed, 'good');
});

async function start() {
  render();
  // The terminal's link: `#login=<token>`. The fragment is removed from the address at once.
  const token = /^#login=([0-9a-f]{64})$/.exec(location.hash)?.[1] ?? null;
  if (token) history.replaceState(null, '', '/');
  try {
    const r = token ? await call('POST', '/api/login', { token }) : await call('GET', '/api/session');
    csrf = r.data.csrf;
    const st = await call('GET', '/api/status');
    current = st.data;
    render();
    await loadBalances();
  } catch (e) {
    if (e.message !== 'stop') showOnly(m.errors.internal);
  }
}

start();
