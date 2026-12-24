// SPDX-License-Identifier: MIT OR Apache-2.0
//
// docs/api.md and docs/database.md must not drift from the code. Everything here only reads source files: no
// service, database or build is needed, so it runs in CI's node job.
//
// - docs/api.md: the endpoints of every server, the error codes with their HTTP status, the paths that the OHTTP
//   gateway forwards, the ports and the configurable limits, in both directions (missing and stale entries).
// - docs/database.md: the tables and columns that the migrations leave behind, and in the ER diagrams the
//   entities, their attributes, primary and foreign keys, unique columns and relations.
// - The panel's page (apps/admin-web) requests only paths that the panel's local server answers. A missing one
//   once broke the report page: the page and admin-api had it, the panel's fixed list did not.
//
// The readers below know how this repository writes its routes and migrations, nothing more. What they do not
// understand is an error, never skipped, so a new way of writing one of them fails here and not silently.

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { parseSchema } from '../lib/envfile.mjs';
import { ROOT } from './helpers.mjs';

const read = (path) => readFileSync(join(ROOT, path), 'utf8');
const sorted = (values) => [...values].sort();
/** The tracked and new files matching `patterns`. */
const files = (...patterns) =>
  execFileSync('git', ['ls-files', '--cached', '--others', '--exclude-standard', '-z', '--', ...patterns], { cwd: ROOT, encoding: 'utf8' })
    .split('\0')
    .filter(Boolean);

const API = read('docs/api.md');
const DATABASE = read('docs/database.md');
const SETTINGS = parseSchema(read('.env.example'));

// ---------------------------------------------------------------------------------------------------------------
// Readers
// ---------------------------------------------------------------------------------------------------------------

/** The part of `text` from the first occurrence of `from` up to the next `to` (or the end). */
function between(text, from, to) {
  const start = text.indexOf(from);
  assert.notEqual(start, -1, `not found: ${from}`);
  const rest = text.slice(start + from.length);
  if (to === undefined) return rest;
  const end = rest.indexOf(to);
  assert.notEqual(end, -1, `not found after ${from}: ${to}`);
  return rest.slice(0, end);
}

/** The text inside the parenthesis that opens at `open`. String literals may contain parentheses. */
function parenthesis(text, open) {
  let depth = 0;
  for (let i = open; i < text.length; i += 1) {
    if (text[i] === '"') {
      i = text.indexOf('"', i + 1); // no route has an escaped quote
      assert.notEqual(i, -1, 'unterminated string');
    } else if (text[i] === '(') depth += 1;
    else if (text[i] === ')') {
      depth -= 1;
      if (depth === 0) return text.slice(open + 1, i);
    }
  }
  throw new Error('unbalanced parenthesis');
}

/** `source` without its line comments and its test module. */
const rustCode = (source) => source.split(/^#\[cfg\(test\)\]/m)[0].replace(/^\s*\/\/.*$/gm, '');

/** The endpoints (`GET /v1/…`) that the `.route(path, methods)` calls in Rust code declare. */
function rustRoutes(source) {
  const code = rustCode(source);
  const found = [];
  for (const { index } of code.matchAll(/\.route\(/g)) {
    const call = parenthesis(code, index + '.route'.length);
    const path = /^\s*"([^"]+)"\s*,/.exec(call);
    assert.ok(path, `a route without a literal path: ${call.trim().slice(0, 80)}`);
    const handlers = call.slice(path[0].length);
    // `/v1/{*rest}` with `routing::any` is the panel's own "not found".
    if (/\bany\(/.test(handlers)) {
      assert.match(handlers, /not_found/, `an any() route that answers something: ${path[1]}`);
      continue;
    }
    const methods = new Set();
    for (const [, method] of handlers.matchAll(/\b(get|post)\(/g)) methods.add(method.toUpperCase());
    // The panel's macros for the reads it passes on.
    if (/\bread(_election)?!\(/.test(handlers)) methods.add('GET');
    assert.doesNotMatch(handlers, /\b(put|delete|patch|head|options|on)\(/, `a method this test does not know: ${path[1]}`);
    assert.ok(methods.size > 0, `no method found for ${path[1]}`);
    for (const method of methods) found.push(`${method} ${path[1]}`);
  }
  assert.ok(found.length > 0, 'no route found');
  return found;
}

/** The rows of every Markdown table in `text`, as arrays of cells. Header and ruler rows are left out. */
function rows(text) {
  const lines = text.split('\n');
  const cells = (line) => line.slice(1, line.lastIndexOf('|')).split(' | ').map((c) => c.trim());
  return lines
    .filter((line, i) => line.startsWith('|') && !/^\|[-|: ]+\|$/.test(line) && !/^\|[-|: ]+\|$/.test(lines[i + 1] ?? ''))
    .map((line) => cells(line));
}

/** The endpoints listed in the first column of the tables in `text`. */
const listed = (text) =>
  rows(text)
    .map(([first]) => /^`((?:GET|POST) [^`]+)`$/.exec(first)?.[1])
    .filter(Boolean);

/** Same entries in both, none twice. `where` names the document's part. */
function same(documented, actual, where) {
  assert.deepEqual(sorted(documented), sorted(actual), `${where} and the code differ (+ code, - document)`);
}

// ---------------------------------------------------------------------------------------------------------------
// docs/api.md
// ---------------------------------------------------------------------------------------------------------------

const EDEVLET = 'services/edevlet-mock/src/lib.rs';
const PANEL = ['apps/admin-cli/src/panel/mod.rs', 'apps/admin-cli/src/panel/proxy.rs'];

/** Each server: where its endpoints are declared, and the part of docs/api.md that lists them. */
const SERVERS = {
  'voting-server': {
    code: () => rustRoutes(read('services/voting-server/src/lib.rs')),
    doc: () => between(API, '\n## 4. ', '\n## 5. '),
  },
  'edevlet-mock, identified': {
    code: () => rustRoutes(between(read(EDEVLET), 'pub fn identified_router', '\npub fn anonymous_router')),
    doc: () => between(API, '**Kimlikli dinleyici:**', '**Kimliksiz dinleyici:**'),
  },
  'edevlet-mock, anonymous': {
    code: () => rustRoutes(between(read(EDEVLET), 'pub fn anonymous_router')),
    doc: () => between(API, '**Kimliksiz dinleyici:**', '\n## 6. '),
  },
  relay: {
    code: () => rustRoutes(read('services/relay-mock/src/relay.rs')),
    doc: () => between(API, '**Aktarıcı (`relay-mock`):**', '**Ağ geçidi (`ohttp-gateway`):**'),
  },
  'ohttp-gateway': {
    code: () => rustRoutes(read('services/relay-mock/src/gateway.rs')),
    doc: () => between(API, '**Ağ geçidi (`ohttp-gateway`):**', '\n## 7. '),
  },
  'admin-api': {
    code: () => rustRoutes(read('services/admin-api/src/lib.rs')),
    doc: () => between(API, '\n## 7. ', '\n## 8. '),
  },
  'the panel': {
    code: () => PANEL.flatMap((f) => rustRoutes(read(f))),
    doc: () => between(API, '\n## 8. ', '\n## 9. '),
  },
  metrics: {
    code: () => rustRoutes(read('crates/net/src/metrics.rs')),
    doc: () => between(API, '**Metrikler.**', '**Sahte oylama sayfası**'),
  },
  demo: {
    code: () => demoRoutes(read('scripts/demo/server.mjs')),
    doc: () => between(API, '**Sahte oylama sayfası**', '**Kurulum sayfası**'),
  },
  'setup-ui': {
    code: () => setupRoutes(read('apps/setup-ui/src/server.mjs')),
    doc: () => between(API, '**Kurulum sayfası**', '\n## 10. '),
  },
};

/** The Rust files whose routes the table above covers. */
const COVERED = [
  'services/voting-server/src/lib.rs',
  EDEVLET,
  'services/relay-mock/src/relay.rs',
  'services/relay-mock/src/gateway.rs',
  'services/admin-api/src/lib.rs',
  ...PANEL,
  'crates/net/src/metrics.rs',
];

/** `make demo`'s page: every path it compares with, and its list of POSTs (`CHANGES`), which are answered only there. */
function demoRoutes(source) {
  const paths = new Set([...source.matchAll(/path === '(\/[^']+)'/g), ...source.matchAll(/path !== '(\/[^']+)'/g)].map((m) => m[1]));
  const posts = /const CHANGES = \[([^\]]+)\]/.exec(source);
  assert.ok(posts && source.includes("method === 'POST' && CHANGES.includes(path)"), 'the POST paths of the demo page were not found');
  const isPost = new Set([...posts[1].matchAll(/'(\/[^']+)'/g)].map((m) => m[1]));
  return [...new Set([...paths, ...isPost])].map((p) => `${isPost.has(p) ? 'POST' : 'GET'} ${p}`);
}

/** The setup page: `/api/login` stands before the session check, every other path names its method. */
function setupRoutes(source) {
  const found = [];
  for (const [, before, path] of source.matchAll(/if \(([^\n]*?)path === '(\/api\/[^']+)'/g)) {
    if (path === '/api/login') found.push('POST /api/login');
    else if (before === '!post && ') found.push(`GET ${path}`);
    else if (before === 'post && ') found.push(`POST ${path}`);
    else assert.fail(`the method of ${path} is not clear: ${before}`);
  }
  assert.equal(found.length, new Set(source.match(/'\/api\/[a-z-]+'/g)).size, 'a path of the setup page was not read');
  return found;
}

for (const [name, { code, doc }] of Object.entries(SERVERS)) {
  test(`docs/api.md lists exactly the endpoints of ${name}`, () => same(listed(doc()), code(), `docs/api.md (${name})`));
}

test('every Rust file that declares routes is covered above', () => {
  // Integration tests start small servers of their own.
  const declaring = files('*.rs').filter((f) => !/\/tests\//.test(f) && /\.route\(/.test(rustCode(read(f))));
  same(COVERED, declaring, 'COVERED in this test');
});

test('docs/api.md lists exactly the paths that the OHTTP gateway forwards', () => {
  const code = read('services/relay-mock/src/gateway.rs');
  const targets = { voting: 'VOTING_PATHS', edevlet: 'EDEVLET_PATHS' };
  const table = rows(between(API, '**İçteki istek**', '**Dolgu')).map(([target, paths]) => [target.replaceAll('`', ''), paths]);
  same(table.map(([target]) => target), Object.keys(targets), 'the gateway targets');
  for (const [target, paths] of table) {
    const list = between(code, `pub const ${targets[target]}:`, '];').split('=')[1];
    same([...paths.matchAll(/`([^`]+)`/g)].map((m) => m[1]), [...list.matchAll(/"([^"]+)"/g)].map((m) => m[1]), `the gateway paths of ${target}`);
  }
});

test('docs/api.md lists exactly the error codes with their HTTP status', () => {
  const code = read('crates/api/src/lib.rs');
  const names = [...between(code, 'pub enum ErrorCode {', '\n}').matchAll(/^\s*([A-Z]\w+),$/gm)].map((m) => m[1]);
  const status = new Map();
  for (const [, variants, number] of between(code, 'fn http_status', '\n    }').matchAll(/^\s*((?:Self::\w+(?: \| )?)+) => (\d+),$/gm)) {
    for (const [, variant] of variants.matchAll(/Self::(\w+)/g)) status.set(variant, number);
  }
  const snake = (name) => name.replace(/(?<!^)[A-Z]/g, (c) => `_${c}`).toLowerCase();
  same(
    rows(between(API, '\n## 2. ', '\n## 3. ')).map(([word, http]) => `${word.replaceAll('`', '')} ${http}`),
    names.map((n) => `${snake(n)} ${status.get(n)}`),
    'the error codes of docs/api.md',
  );
});

test('docs/api.md lists every port with its default', () => {
  const ports = new Map(rows(between(API, '\n## 11. ')).map(([, key, value]) => [key.replaceAll('`', ''), value]));
  // Two are not a *_PORT setting: the panel's (inside its address) and the demo page's (a flag).
  assert.equal(ports.get('ADMIN_PANEL_URL'), new URL(SETTINGS.get('ADMIN_PANEL_URL').example).port);
  assert.equal(ports.get('--port'), /port: \{ type: 'string', default: '(\d+)' \}/.exec(read('scripts/demo/server.mjs'))?.[1]);
  ports.delete('ADMIN_PANEL_URL');
  ports.delete('--port');
  // ADMIN_WEB_PORT is read by no program, as the document says; if one starts to, this fails.
  const readers = files('*.rs', '*.mjs', '*.js', '*.sh', '*.yml', 'Makefile', 'scripts/e2e').filter((f) => f !== 'scripts/test/api-docs.test.mjs');
  assert.deepEqual(readers.filter((f) => read(f).includes('ADMIN_WEB_PORT')), [], 'ADMIN_WEB_PORT is read now: list it in docs/api.md');
  const settings = [...SETTINGS.values()].filter((s) => s.key.endsWith('_PORT') && s.key !== 'ADMIN_WEB_PORT');
  same([...ports].map((p) => p.join(' ')), settings.map((s) => `${s.key} ${s.example}`), 'the ports of docs/api.md');
});

test('docs/api.md lists the configurable limits with their defaults', () => {
  const documented = rows(API)
    .map(([key, value]) => [/^`([A-Z][A-Z_]+)`$/.exec(key)?.[1], value])
    .filter(([key]) => key);
  const settings = [...SETTINGS.values()].filter((s) => /_RATE_(BURST|PER_MINUTE)$|^SESSION_\w+_SECONDS$/.test(s.key));
  same(documented.map((d) => d.join(' ')), settings.map((s) => `${s.key} ${s.example}`), 'the limits of docs/api.md');
});

test("the panel's server answers every path that its page requests", () => {
  // `${id}` and the other parameters become one segment; so do `{election_id}` and `{id}` of the routes.
  const shape = (path) => path.replace(/\$?\{[^}]*\}/g, '*');
  const served = new Set(SERVERS['the panel'].code().map((r) => shape(r.split(' ')[1])));
  const requested = [];
  for (const file of files('apps/admin-web/src/**')) {
    const code = read(file).replace(/^\s*(\/\/|\/?\*).*$/gm, '');
    // The audit page adds its query with an expression; the path ends there.
    for (const [, path] of code.matchAll(/['"`](\/v1\/(?:\$\{\w+\}|[^'"`$?\s])*)/g)) requested.push([file, shape(path)]);
  }
  assert.ok(requested.length > 10, 'the requests of the panel page were not found');
  assert.deepEqual(requested.filter(([, path]) => !served.has(path)), [], 'requested by the page, not answered by the panel');
});

// ---------------------------------------------------------------------------------------------------------------
// docs/database.md
// ---------------------------------------------------------------------------------------------------------------

/** Splits at commas outside parentheses and string literals. */
function clauses(text) {
  const parts = [''];
  let depth = 0;
  let quoted = false;
  for (const c of text) {
    if (c === "'") quoted = !quoted;
    else if (!quoted && c === '(') depth += 1;
    else if (!quoted && c === ')') depth -= 1;
    if (c === ',' && depth === 0 && !quoted) parts.push('');
    else parts[parts.length - 1] += c;
  }
  return parts.map((p) => p.trim()).filter(Boolean);
}

/** Splits a migration at the semicolons outside `$$ … $$` bodies and string literals. */
function statements(sql) {
  const parts = [''];
  let body = false;
  let quoted = false;
  for (let i = 0; i < sql.length; i += 1) {
    if (!quoted && sql.startsWith('$$', i)) {
      body = !body;
      i += 1;
    } else if (!body && sql[i] === "'") {
      quoted = !quoted;
      parts[parts.length - 1] += "'";
    } else if (!body && !quoted && sql[i] === ';') parts.push('');
    else if (!body) parts[parts.length - 1] += sql[i];
  }
  return parts.map((p) => p.trim()).filter(Boolean);
}

/** The schema that the migrations of `database` leave: table → { columns: Map(name → type), pk, fk, uk }. */
function schema(database) {
  const dir = `crates/db/migrations/${database}`;
  const tables = new Map();
  const names = (list) => list.split(',').map((n) => n.trim());

  /** One column or table constraint of `table`. */
  function add(table, clause) {
    const text = clause.replace(/^CONSTRAINT \w+\s+/, '');
    let m;
    if (/^CHECK\b/.test(text)) return;
    if ((m = /^PRIMARY KEY \(([^)]+)\)$/.exec(text))) {
      names(m[1]).forEach((n) => table.pk.add(n));
    } else if ((m = /^FOREIGN KEY \((\w+)\) REFERENCES (\w+)/.exec(text))) {
      table.fk.set(m[1], m[2]);
    } else {
      m = /^([a-z]\w*)\s+([a-z]+)/.exec(text);
      assert.ok(m, `a clause this test does not know: ${clause}`);
      table.columns.set(m[1], m[2]);
      if (/\bPRIMARY KEY\b/.test(text)) table.pk.add(m[1]);
      if (/\bUNIQUE\b/.test(text)) table.uk.add(m[1]);
      const reference = /\bREFERENCES (\w+)/.exec(text);
      if (reference) table.fk.set(m[1], reference[1]);
    }
  }

  for (const file of readdirSync(join(ROOT, dir)).sort()) {
    const sql = read(`${dir}/${file}`).replace(/--.*$/gm, '');
    for (const statement of statements(sql)) {
      let m;
      if ((m = /^CREATE TABLE (\w+) \(([\s\S]*)\)$/.exec(statement))) {
        const table = { columns: new Map(), pk: new Set(), fk: new Map(), uk: new Set() };
        clauses(m[2]).forEach((c) => add(table, c));
        tables.set(m[1], table);
      } else if ((m = /^DROP TABLE (\w+)$/.exec(statement))) {
        assert.ok(tables.delete(m[1]), `dropped but never created: ${m[1]}`);
      } else if ((m = /^ALTER TABLE (\w+)\s+([\s\S]*)$/.exec(statement))) {
        const table = tables.get(m[1]);
        for (const change of clauses(m[2])) {
          if (/^DROP CONSTRAINT \w+$/.test(change)) continue; // only CHECKs so far; none of them is read here
          assert.match(change, /^ADD\b/, `${file}: a change this test does not know: ${change}`);
          add(table, change.replace(/^ADD (COLUMN )?/, ''));
        }
      } else {
        assert.match(statement, /^(CREATE (UNIQUE )?INDEX|DROP INDEX|CREATE FUNCTION|CREATE TRIGGER|DO)\b/, `${file}: a statement this test does not know`);
      }
    }
  }
  return tables;
}

/** The part of docs/database.md about `database`. */
const section = (database) => (database === 'voting' ? between(DATABASE, '\n## `voting` veritabanı', '\n## `edevlet` veritabanı') : between(DATABASE, '\n## `edevlet` veritabanı'));

/** table → documented column names, from the `### table` sections. */
function documentedTables(text) {
  const tables = new Map();
  for (const part of text.split(/^### /m).slice(1)) {
    const columns = rows(part).flatMap(([first]) => [...first.matchAll(/`(\w+)`/g)].map((m) => m[1]));
    if (columns.length === 0) continue; // a heading that groups the tables after it
    tables.set(/^\w+/.exec(part)[0], columns);
  }
  return tables;
}

for (const database of ['voting', 'edevlet']) {
  test(`docs/database.md lists exactly the tables and columns of ${database}`, () => {
    const actual = schema(database);
    const documented = documentedTables(section(database));
    same(documented.keys(), actual.keys(), `the tables of ${database}`);
    for (const [name, columns] of documented) same(columns, actual.get(name).columns.keys(), `${database}.${name}`);
  });

  test(`the ER diagram of ${database} has the tables, keys and relations of the migrations`, () => {
    const actual = schema(database);
    const diagram = between(section(database), '```mermaid\nerDiagram\n', '```');
    const entities = new Map([...diagram.matchAll(/^ {4}(\w+) \{\n([\s\S]*?)^ {4}\}/gm)].map((m) => [m[1], m[2]]));
    same(entities.keys(), actual.keys(), `the entities of ${database}`);
    for (const [name, body] of entities) {
      const table = actual.get(name);
      const attributes = body.trim().split('\n').map((l) => /^\s*(\w+) (\w+)(?: ([A-Z, ]+))?$/.exec(l));
      assert.ok(attributes.every(Boolean), `an attribute of ${name} was not read`);
      for (const [, type, column, marks = ''] of attributes) {
        assert.equal(type, table.columns.get(column), `the type of ${name}.${column}`);
        const expected = [table.pk.has(column) && 'PK', table.fk.has(column) && 'FK', table.uk.has(column) && 'UK'].filter(Boolean);
        assert.equal(marks, expected.join(', '), `the keys of ${name}.${column}`);
      }
      // Other columns may be left out of the diagram, a key may not.
      const shown = new Set(attributes.map((a) => a[2]));
      assert.deepEqual([...table.pk, ...table.fk.keys(), ...table.uk].filter((c) => !shown.has(c)), [], `keys missing from ${name}`);
    }
    // A foreign key that is the whole primary key allows at most one row per parent (`o|`), any other many (`o{`).
    const expected = [...actual].flatMap(([name, t]) => [...t.fk].map(([column, parent]) => `${parent} ||--${t.pk.size === 1 && t.pk.has(column) ? 'o|' : 'o{'} ${name}`));
    same([...diagram.matchAll(/^ {4}(\w+ \|\|--o[|{] \w+) : "/gm)].map((m) => m[1]), expected, `the relations of ${database}`);
    assert.equal((diagram.match(/--/g) ?? []).length, expected.length, 'a relation of the diagram was not read');
  });
}

test('docs/database.md names every migration', () => {
  const [voting, edevlet] = ['voting', 'edevlet'].map((d) => readdirSync(join(ROOT, 'crates/db/migrations', d)).map((f) => f.slice(0, 4)));
  const table = rows(between(DATABASE, '# Veritabanı şeması', '\n## Genel yapı'));
  same(table.filter((r) => r[1]).map((r) => r[0]), voting, 'the voting migrations');
  same(table.filter((r) => r[2]).map((r) => r[0]), edevlet, 'the edevlet migrations');
});
