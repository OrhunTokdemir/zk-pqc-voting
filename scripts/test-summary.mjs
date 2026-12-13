#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Turns test output into a Markdown table for the GitHub job summary ($GITHUB_STEP_SUMMARY): tests grouped
// by the file they live in, with readable names and pass / fail / skipped. The names come from the tests
// themselves, so this never drifts from the code; what each file checks and why is in docs/TESTS.md, and
// the one-line "Özet" of each file is shown next to it.
//
// Usage:
//   node scripts/test-summary.mjs --title "Rust tests" cargo <cargo test log>
//   node scripts/test-summary.mjs --title "Node tests" node  <jsonl from scripts/test-reporter.mjs>
//   node scripts/test-summary.mjs --title "Contracts" forge <output of `forge test --json`, run in contracts/>
//   node scripts/test-summary.mjs --title "End to end" devtool <summary.json of a devtool run (make e2e)>
// The Markdown goes to stdout; CI appends it to $GITHUB_STEP_SUMMARY. The exit code is 0 even when tests
// failed: the test step itself fails the job, this step only explains it.

import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { basename, dirname, join, posix, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const CATALOG = 'docs/TESTS.md';

const ICON = { pass: '✅', fail: '❌', skip: '⏭️' };

// --- cargo test output -------------------------------------------------------------------------------

/** Removes the terminal colour codes (CI sets CARGO_TERM_COLOR=always). */
export function stripAnsi(text) {
  // eslint-disable-next-line no-control-regex
  return text.replace(/\x1b\[[0-9;]*[A-Za-z]/g, '');
}

/**
 * The workspace packages from `cargo metadata`: name, directory relative to the repo root, and the
 * names of their targets (to find the package of an integration test binary).
 */
export function loadPackages(root = ROOT) {
  let meta;
  try {
    const out = execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1', '--offline'], {
      cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'], maxBuffer: 64 * 1024 * 1024,
    });
    meta = JSON.parse(out);
  } catch {
    return [];
  }
  return meta.packages.map((p) => ({
    name: p.name,
    dir: relative(root, dirname(p.manifest_path)).split('\\').join('/'),
    targets: p.targets.map((t) => ({ name: t.name.replaceAll('-', '_'), kinds: t.kind })),
  }));
}

/**
 * Which package a test binary belongs to, from the path cargo prints after "Running":
 * the build directory names the package (`target/debug/build/<package>/…`); in the older layout
 * (`target/debug/deps/<target>-<hash>`) the target name is looked up instead.
 */
export function packageOf(binaryPath, kind, packages) {
  const segments = binaryPath.split('/');
  const byDir = packages.find((p) => segments.includes(p.name));
  if (byDir) return byDir;
  const target = basename(binaryPath).replace(/-[0-9a-f]{8,}$/, '');
  const wanted = kind === 'tests' ? ['test'] : ['lib', 'rlib', 'bin', 'proc-macro'];
  const hits = packages.filter((p) => p.targets.some((t) => t.name === target && t.kinds.some((k) => wanted.includes(k))));
  return hits.length === 1 ? hits[0] : null;
}

/**
 * The source file of a unit test: the test's module path (`mldsa::tests::x`) is matched against the
 * files under the crate root, longest module path first (`src/mldsa/tests.rs`, `src/mldsa/tests/mod.rs`,
 * `src/mldsa.rs`, …). Returns the file and how many module segments it accounts for.
 */
export function unitTestFile(crateRoot, modules, exists = (f) => existsSync(join(ROOT, f))) {
  const name = basename(crateRoot);
  const base = ['lib.rs', 'main.rs', 'mod.rs'].includes(name) ? posix.dirname(crateRoot) : crateRoot.replace(/\.rs$/, '');
  for (let i = modules.length; i > 0; i -= 1) {
    const path = modules.slice(0, i).join('/');
    for (const f of [`${base}/${path}.rs`, `${base}/${path}/mod.rs`]) if (exists(f)) return { file: f, used: i };
  }
  return { file: crateRoot, used: 0 };
}

/** A readable test name: inner modules (except `tests`) joined with "›", underscores as spaces. */
export function readable(segments) {
  return segments.filter((s) => s !== 'tests').map((s) => s.replaceAll('_', ' ')).join(' › ') || '(unnamed)';
}

/**
 * Parses `cargo test` output into records { file, name, status }. `packages` comes from loadPackages();
 * `exists` lets the tests fake the file system.
 */
export function parseCargo(text, packages, exists) {
  const records = [];
  let ctx = null; // { kind: 'unit' | 'tests' | 'doc', pkg, root }
  for (const raw of stripAnsi(text).split(/\r?\n/)) {
    const line = raw.trim();
    let m = /^Running (unittests )?(\S+) \((.+)\)$/.exec(line);
    if (m) {
      const kind = m[1] ? 'unit' : 'tests';
      const pkg = packageOf(m[3], kind, packages);
      const root = pkg && pkg.dir ? `${pkg.dir}/${m[2]}` : m[2];
      ctx = { kind, pkg, root };
      continue;
    }
    m = /^Doc-tests (\S+)$/.exec(line);
    if (m) {
      const crate = m[1];
      ctx = { kind: 'doc', pkg: packages.find((p) => p.targets.some((t) => t.name === crate)) ?? null };
      continue;
    }
    m = /^test (.+?) \.\.\. (ok|FAILED|ignored)\b/.exec(line);
    if (!m || !ctx) continue;
    const status = m[2] === 'ok' ? 'pass' : m[2] === 'FAILED' ? 'fail' : 'skip';
    const full = m[1];
    if (ctx.kind === 'doc') {
      // Doc-tests are named "<file> - item (line 10)"; the file is relative to the package or, in a
      // workspace, to the workspace root.
      const [path, item = full] = full.split(' - ');
      const dir = ctx.pkg?.dir;
      const file = dir && !path.startsWith(`${dir}/`) ? `${dir}/${path}` : path;
      records.push({ file, name: `doc: ${item}`, status });
      continue;
    }
    const segments = full.split('::');
    const fn = segments.pop();
    if (ctx.kind === 'unit') {
      const { file, used } = unitTestFile(ctx.root, segments, exists);
      records.push({ file, name: readable([...segments.slice(used), fn]), status });
    } else {
      records.push({ file: ctx.root, name: readable([...segments, fn]), status });
    }
  }
  return records;
}

// --- node --test output ------------------------------------------------------------------------------

/** Parses the JSON lines of scripts/test-reporter.mjs. Nested tests are marked with "↳". */
export function parseNode(text) {
  const records = [];
  for (const line of text.split(/\r?\n/)) {
    if (!line.trim()) continue;
    let r;
    try {
      r = JSON.parse(line);
    } catch {
      continue;
    }
    records.push({ file: r.file, name: `${'↳ '.repeat(r.nesting ?? 0)}${r.name}`, status: r.status });
  }
  return records;
}

// --- forge test --json output ------------------------------------------------------------------------

/**
 * Parses `forge test --json`: an object keyed by "test/<File>.t.sol:<Contract>", each with its
 * test_results keyed by the test's signature. Paths become repo-relative (`contracts/test/…`); fuzz tests
 * are marked as such with their run count. Anything that is not that JSON gives no records.
 */
export function parseForge(text, dir = 'contracts') {
  let suites;
  try {
    suites = JSON.parse(text);
  } catch {
    return [];
  }
  if (!suites || typeof suites !== 'object') return [];
  const records = [];
  for (const [key, suite] of Object.entries(suites)) {
    const file = `${dir}/${key.split(':')[0]}`;
    for (const [signature, r] of Object.entries(suite?.test_results ?? {})) {
      const status = r.status === 'Success' ? 'pass' : r.status === 'Skipped' ? 'skip' : 'fail';
      const fn = signature.replace(/\(.*\)$/, '');
      const fuzz = r.kind?.Fuzz;
      const words = fn.replace(/^test(Fuzz)?_?/, '').replaceAll('_', ' ') || fn;
      const name = fuzz ? `fuzz: ${words} (${fuzz.runs} runs)` : words;
      records.push({ file, name: r.reason ? `${name} — ${r.reason}` : name, status });
    }
  }
  return records;
}

// --- devtool summary.json (make e2e) ----------------------------------------------------------------

/**
 * The end checks of a devtool run (`summary.json`, written by `scripts/e2e`): one record per check, under
 * the file `scripts/e2e` (its docs/TESTS.md entry says what the run checks). Anything else gives no records.
 */
export function parseDevtool(text, file = 'scripts/e2e') {
  let summary;
  try {
    summary = JSON.parse(text);
  } catch {
    return [];
  }
  if (!Array.isArray(summary?.checks)) return [];
  return summary.checks.map((c) => ({
    file,
    name: c.detail ? `${c.name} (${c.detail})` : String(c.name),
    status: c.ok === true ? 'pass' : 'fail',
  }));
}

// --- docs/TESTS.md -----------------------------------------------------------------------------------

/** Map of test file → its one-line "**Özet:**" in the catalog. */
export function parseCatalog(markdown) {
  const out = new Map();
  let current = null;
  for (const line of markdown.split(/\r?\n/)) {
    const h = /^###\s+`([^`]+)`\s*$/.exec(line);
    if (h) {
      current = h[1];
      out.set(current, '');
      continue;
    }
    if (/^#{1,3}\s/.test(line)) current = null;
    const s = /^\*\*Özet:\*\*\s*(.+)$/.exec(line);
    if (s && current && !out.get(current)) out.set(current, s[1].trim());
  }
  return out;
}

/** GitHub's heading anchor for "`path`": lower case, punctuation other than - and _ removed. */
export function anchor(path) {
  return path.toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu, '').replace(/\s/g, '-');
}

// --- Markdown ----------------------------------------------------------------------------------------

const cell = (s) => String(s).replaceAll('|', '\\|').replaceAll('<', '&lt;').replaceAll('\n', ' ');

/**
 * The summary: totals, then one collapsible block per file (open when something failed) with a table of
 * its tests. `catalogUrl` points at docs/TESTS.md (absolute on GitHub, so that the links work).
 */
export function render(records, { title, catalog = new Map(), catalogUrl = CATALOG } = {}) {
  const lines = [`## ${title}`, ''];
  if (!records.length) {
    lines.push('Test çıktısı bulunamadı: testler çalışmadan önce bir adım (ör. derleme) başarısız olmuş olabilir. Ayrıntı iş günlüğündedir.', '');
    return lines.join('\n');
  }
  const count = (rs, s) => rs.filter((r) => r.status === s).length;
  const total = { pass: count(records, 'pass'), fail: count(records, 'fail'), skip: count(records, 'skip') };
  const parts = [`${ICON.pass} ${total.pass} geçti`, `${ICON.fail} ${total.fail} kaldı`, `${ICON.skip} ${total.skip} atlandı`];
  lines.push(`**${records.length} test** · ${parts.join(' · ')} · Her dosyanın neyi neden denetlediği: [${CATALOG}](${catalogUrl})`, '');
  if (total.skip) lines.push(`${ICON.skip} atlanan testler \`#[ignore]\` işaretlidir ve başka bir işte çalışır (PostgreSQL, zincir ya da ağır testler).`, '');

  // Files in the order they ran.
  const files = new Map();
  for (const r of records) {
    if (!files.has(r.file)) files.set(r.file, []);
    files.get(r.file).push(r);
  }
  for (const [file, rs] of files) {
    const failed = count(rs, 'fail');
    const skipped = count(rs, 'skip');
    const icon = failed ? ICON.fail : skipped === rs.length ? ICON.skip : ICON.pass;
    const summary = catalog.get(file);
    // A file missing from the catalog is flagged (the catalog test fails on it too, in the Node job).
    const missing = summary === undefined && catalog.size > 0;
    const about = summary ? ` — ${cell(summary)}` : missing ? ' — <i>docs/TESTS.md katalogunda yok</i>' : '';
    const tally = skipped === rs.length ? `${rs.length} atlandı` : `${count(rs, 'pass')}/${rs.length - skipped} geçti${skipped ? `, ${skipped} atlandı` : ''}`;
    const link = summary !== undefined ? `<a href="${catalogUrl}#${anchor(file)}"><code>${cell(file)}</code></a>` : `<code>${cell(file)}</code>`;
    lines.push(`<details${failed ? ' open' : ''}><summary>${icon} ${link} (${tally})${about}</summary>`, '');
    lines.push('| Test | Sonuç |', '|---|:---:|');
    for (const r of rs) lines.push(`| ${cell(r.name)} | ${ICON[r.status]} |`);
    lines.push('', '</details>', '');
  }
  return lines.join('\n');
}

// --- CLI ---------------------------------------------------------------------------------------------

function main(argv) {
  let title = 'Tests';
  const args = [];
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === '--title') title = argv[(i += 1)];
    else args.push(argv[i]);
  }
  const [format, input] = args;
  if (!['cargo', 'node', 'forge', 'devtool'].includes(format) || !input) {
    console.error('usage: test-summary.mjs [--title T] cargo|node|forge|devtool <file>');
    process.exit(2);
  }
  const text = existsSync(input) ? readFileSync(input, 'utf8') : '';
  const parse = { cargo: (t) => parseCargo(t, loadPackages()), node: parseNode, forge: parseForge, devtool: (t) => parseDevtool(t) }[format];
  const records = parse(text);
  const catalogPath = join(ROOT, CATALOG);
  const catalog = existsSync(catalogPath) ? parseCatalog(readFileSync(catalogPath, 'utf8')) : new Map();
  const { GITHUB_SERVER_URL: server, GITHUB_REPOSITORY: repo, GITHUB_SHA: sha } = process.env;
  const catalogUrl = server && repo && sha ? `${server}/${repo}/blob/${sha}/${CATALOG}` : CATALOG;
  process.stdout.write(`${render(records, { title, catalog, catalogUrl })}\n`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main(process.argv.slice(2));
