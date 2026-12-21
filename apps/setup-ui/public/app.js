// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The setup page. Everything it shows comes from the server's status answers, which hold no secret; values are
// put on the page with textContent only. A secret typed here is sent once, in a POST to this computer, and the
// input is emptied right after, whether the save worked or not.

import { fill, MESSAGES } from './messages.js';

let lang = (localStorage.getItem('setup-lang') ?? (navigator.language.startsWith('tr') ? 'tr' : 'en')) === 'tr' ? 'tr' : 'en';
let m = MESSAGES[lang];
let csrf = null;
let current = null; // the last status answer
let lastBalances = null;
let flash = null; // {kind, text} shown above the groups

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

/** The text of an error answer: the reasons the server gave (value-free), else the code's message. */
function errorText(data) {
  if (Array.isArray(data.problems) && data.problems.length) return data.problems.map((p) => `${p.key}: ${p.reason}`).join('; ');
  return m.errors[data.error] ?? m.errors.internal;
}

function badge(s) {
  if (s.problem) return el('span', { class: 'badge problem' }, m.problem);
  return el('span', { class: `badge ${s.set ? 'set' : 'unset'}` }, s.set ? m.set : m.unset);
}

async function submit(values, { replace = [] } = {}) {
  const r = await call('POST', '/api/save', { values, replace });
  if (r.ok) {
    flash = { kind: 'good', text: r.data.changed.length ? fill(m.saved, { keys: r.data.changed.join(', ') }) : m.nothing_changed };
    current = r.data.status;
    render();
    loadBalances();
  } else {
    flash = { kind: 'bad', text: fill(m.error, { reason: errorText(r.data) }) };
    render();
  }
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
      await submit({ [def.key]: text }, { replace: s.set ? [def.key] : [] });
    });
  } else if (def.secret) {
    const input = el('input', { type: 'password', autocomplete: 'off', spellcheck: 'false', 'aria-label': label, name: `f-${def.key.toLowerCase()}` });
    const clearBtn = def.optional && s.set ? el('button', { type: 'button', class: 'secondary', onclick: async () => { if (confirm(m.confirm_clear)) await submit({ [def.key]: '' }); } }, m.clear) : null;
    form = el('form', { autocomplete: 'off' }, input, el('button', { type: 'submit' }, def.kind === 'wallet' && s.set ? m.replace : m.save), clearBtn);
    form.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const v = input.value;
      input.value = '';
      if (!v) return;
      if (def.kind === 'wallet' && s.set && !confirm(m.confirm_replace)) return;
      await submit({ [def.key]: v }, { replace: def.kind === 'wallet' && s.set ? [def.key] : [] });
    });
  } else if (def.choices) {
    const select = el('select', { 'aria-label': label }, def.choices.map((c) => el('option', { value: c, selected: c === s.value }, c)));
    form = el('form', { autocomplete: 'off' }, select, el('button', { type: 'submit' }, m.save));
    form.addEventListener('submit', (ev) => { ev.preventDefault(); submit({ [def.key]: select.value }); });
  } else {
    const input = el('input', { type: 'text', autocomplete: 'off', spellcheck: 'false', 'aria-label': label, value: s.value ?? '' });
    form = el('form', { autocomplete: 'off' }, input, el('button', { type: 'submit' }, m.save));
    form.addEventListener('submit', (ev) => { ev.preventDefault(); submit({ [def.key]: input.value.trim() }); });
  }
  return el('div', { class: 'field' },
    el('div', {}, el('span', { class: 'name' }, label), el('span', { class: 'key' }, def.key)),
    el('div', {}, state, help ? el('div', { class: 'help' }, help) : null, form));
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
  if (flash) parts.push(el('div', { class: `notice ${flash.kind}`, role: 'status' }, flash.text));
  for (const g of s.groups) {
    const [title, help] = m.groups[g.id];
    parts.push(el('section', { id: `group-${g.id}` }, el('h2', {}, title), el('p', { class: 'help' }, help),
      g.fields.map((f) => fieldRow({ key: f.key, ...f.def }, f)),
      g.devkeys.length ? devkeysTable(g) : null));
  }
  parts.push(balancesSection());
  app.replaceChildren(...parts);
}

async function loadBalances() {
  const r = await call('GET', '/api/balances');
  if (r.ok) {
    lastBalances = r.data;
    render();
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
