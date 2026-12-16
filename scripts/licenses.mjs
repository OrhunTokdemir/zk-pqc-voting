#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// npm license check (`make licenses`, CI). Rust crates are checked by cargo-deny (deny.toml).
//
// Policy (docs/decisions.md):
// - Main workspace (package-lock.json): every installed package's license must be in ALLOWED. Packages that
//   are reachable ONLY from services/arweave-writer may also be GPL/LGPL-3.0 (Turbo SDK chain); that
//   service's distributed bundle is GPL-3.0 as a whole.
// - EXCEPTIONS: single packages approved by name, each for its one license.
// - tools/arlocal (ArLocal, local/CI test tool, never distributed): inventory only, never fails.
// - Our own packages (root and workspaces) must declare "MIT OR Apache-2.0".
//
// Usage: node scripts/licenses.mjs [--root <dir>]

import { existsSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const PROJECT_LICENSE = 'MIT OR Apache-2.0';

/** Allowed everywhere. BlueOak-1.0.0 added 2026-12-11 (decision log). */
export const ALLOWED = new Set([
  'MIT', 'Apache-2.0', 'BSD-2-Clause', 'BSD-3-Clause', 'ISC', '0BSD', 'Unlicense', 'CC0-1.0', 'Zlib',
  'Unicode-3.0', 'MPL-2.0', 'BlueOak-1.0.0',
]);

/** Additionally allowed for packages reachable only from GPL_WORKSPACES. */
export const COPYLEFT = new Set(['GPL-3.0-only', 'GPL-3.0-or-later', 'LGPL-3.0-only', 'LGPL-3.0-or-later']);
export const GPL_WORKSPACES = new Set(['services/arweave-writer']);

/**
 * Packages whose package.json has no license field: what their own LICENSE file says. Ask before adding.
 * Approved 2026-12-13 (docs/decisions.md, "Faz 8", "Lisanslar ve sürümler"); both only in the Turbo SDK chain
 * of services/arweave-writer.
 */
export const OVERRIDES = {
  // LICENSE: GNU GPL version 3 (reachable only from arweave-writer, where GPL is allowed).
  'arweave-stream-tx': 'GPL-3.0-only',
  // LICENSE.md: "free and unencumbered software released into the public domain" (the Unlicense text).
  'text-encoding-utf-8': 'Unlicense',
};

/** sharp's builds per platform that contain libvips (LGPL); sharp itself is Apache-2.0. */
const SHARP_LIBVIPS = [
  ...['darwin-arm64', 'darwin-x64', 'linux-arm', 'linux-arm64', 'linux-ppc64', 'linux-riscv64', 'linux-s390x',
    'linux-x64', 'linuxmusl-arm64', 'linuxmusl-x64'].map((p) => `@img/sharp-libvips-${p}`),
  ...['win32-arm64', 'win32-ia32', 'win32-x64', 'wasm32'].map((p) => `@img/sharp-${p}`),
];

/**
 * Package name → the one license it may have besides ALLOWED. Approved 2026-12-16 (docs/decisions.md, "Faz 9",
 * "Next.js'in lisansları"): Next.js installs them, the static files we publish contain neither. Full names, no
 * patterns: a new package with one of these licenses needs its own decision.
 */
export const EXCEPTIONS = new Map([
  ['caniuse-lite', 'CC-BY-4.0'],
  ...SHARP_LIBVIPS.map((name) => [name, 'LGPL-3.0-or-later']),
]);

const ALIASES = { 'GPL-3.0': 'GPL-3.0-only', 'LGPL-3.0': 'LGPL-3.0-only', 'Apache 2.0': 'Apache-2.0', Apache2: 'Apache-2.0' };
const normalize = (l) => ALIASES[l] ?? l;

/** "MIT", "(MIT OR Apache-2.0)", "MIT AND ISC" → allowed by `allowed`? (OR: any; AND: all.) */
export function licenseAllowed(expr, allowed = ALLOWED) {
  if (typeof expr !== 'string' || !expr.trim()) return false;
  const e = expr.replace(/[()]/g, '').trim();
  if (/ OR /i.test(e)) return e.split(/ OR /i).some((x) => licenseAllowed(x, allowed));
  if (/ AND /i.test(e)) return e.split(/ AND /i).every((x) => licenseAllowed(x, allowed));
  return allowed.has(normalize(e));
}

function licenseOf(entry, name) {
  const l = entry.license;
  if (typeof l === 'string') return l;
  if (Array.isArray(l)) return l.map((x) => (typeof x === 'string' ? x : x?.type)).filter(Boolean).join(' OR ');
  if (l && typeof l === 'object' && typeof l.type === 'string') return l.type;
  return OVERRIDES[name] ?? null;
}

const nameOf = (loc) => loc.slice(loc.lastIndexOf('node_modules/') + 'node_modules/'.length);

/** Node-style lookup of dependency `name` from package location `from` inside a v2/v3 lockfile. */
export function resolveDep(packages, from, name) {
  let loc = from;
  for (;;) {
    const cand = `${loc ? `${loc}/` : ''}node_modules/${name}`;
    if (packages[cand]) return packages[cand].link ? packages[cand].resolved : cand;
    if (!loc) return null;
    const i = loc.lastIndexOf('/node_modules/');
    loc = i >= 0 ? loc.slice(0, i) : '';
  }
}

/**
 * Walks the dependency graph from every importer (root "" and each workspace) and returns each installed
 * package with the set of importers it is reachable from.
 */
export function analyzeLock(lock) {
  const packages = lock.packages ?? {};
  const importers = Object.keys(packages).filter((k) => k === '' || (!k.includes('node_modules/') && !packages[k].link));
  const reach = new Map(); // location → Set(importer)
  const problems = [];
  for (const imp of importers) {
    const seen = new Set([imp]);
    const queue = [imp];
    while (queue.length) {
      const loc = queue.shift();
      const e = packages[loc] ?? {};
      const isImporter = loc === imp;
      const optional = new Set([
        ...Object.keys(e.optionalDependencies ?? {}),
        ...Object.entries(e.peerDependenciesMeta ?? {}).filter(([, m]) => m?.optional).map(([n]) => n),
      ]);
      const deps = new Set([
        ...Object.keys(e.dependencies ?? {}),
        ...Object.keys(e.optionalDependencies ?? {}),
        ...Object.keys(e.peerDependencies ?? {}),
        ...(isImporter ? Object.keys(e.devDependencies ?? {}) : []),
      ]);
      for (const d of deps) {
        const target = resolveDep(packages, loc, d);
        if (!target) {
          if (!optional.has(d)) problems.push(`${imp || '(root)'}: cannot resolve ${d} (needed by ${loc || '(root)'})`);
          continue;
        }
        if (target.includes('node_modules/')) {
          if (!reach.has(target)) reach.set(target, new Set());
          reach.get(target).add(imp);
        }
        if (!seen.has(target)) {
          seen.add(target);
          queue.push(target);
        }
      }
    }
  }
  const pkgs = [...reach.entries()].map(([loc, imps]) => {
    const name = packages[loc].name ?? nameOf(loc);
    return { location: loc, name, version: packages[loc].version, license: licenseOf(packages[loc], name), importers: imps };
  });
  return { importers, packages: pkgs, problems };
}

/** Applies the main-workspace policy; returns the list of violations. */
export function checkPolicy(pkgs) {
  const bad = [];
  for (const p of pkgs) {
    if (licenseAllowed(p.license)) continue;
    if (EXCEPTIONS.has(p.name) && licenseAllowed(p.license, new Set([...ALLOWED, EXCEPTIONS.get(p.name)]))) continue;
    const onlyGpl = [...p.importers].every((i) => GPL_WORKSPACES.has(i));
    if (onlyGpl && licenseAllowed(p.license, new Set([...ALLOWED, ...COPYLEFT]))) continue;
    bad.push(`${p.name}@${p.version}: ${p.license ?? 'no license field'} (used by ${[...p.importers].map((i) => i || '(root)').join(', ')})`);
  }
  return bad;
}

function tally(pkgs) {
  const m = new Map();
  for (const p of pkgs) m.set(p.license ?? '(none)', (m.get(p.license ?? '(none)') ?? 0) + 1);
  return [...m.entries()].sort((a, b) => b[1] - a[1]).map(([l, n]) => `${n} ${l}`).join(', ');
}

export function run({ root, out = console.log } = {}) {
  const problems = [];

  // Our own packages.
  const lock = JSON.parse(readFileSync(join(root, 'package-lock.json'), 'utf8'));
  const own = Object.keys(lock.packages).filter((k) => k === '' || (!k.includes('node_modules/') && !lock.packages[k].link));
  for (const k of own) {
    const pj = JSON.parse(readFileSync(join(root, k, 'package.json'), 'utf8'));
    if (pj.license !== PROJECT_LICENSE) problems.push(`${k || '(root)'}/package.json: license must be "${PROJECT_LICENSE}"`);
  }

  const main = analyzeLock(lock);
  problems.push(...main.problems, ...checkPolicy(main.packages));
  out(`npm (main workspace): ${main.packages.length} packages: ${tally(main.packages)}`);

  const toolLock = join(root, 'tools', 'arlocal', 'package-lock.json');
  if (existsSync(toolLock)) {
    const tool = analyzeLock(JSON.parse(readFileSync(toolLock, 'utf8')));
    out(`tools/arlocal (not distributed, inventory only): ${tool.packages.length} packages: ${tally(tool.packages)}`);
  }

  if (problems.length) {
    out(`\nLicense check FAILED (${problems.length}):\n${problems.map((p) => `  ${p}`).join('\n')}`);
    out('A license outside the allowlist needs the project owner\'s decision (docs/decisions.md) before it is added.');
  } else {
    out('License check passed.');
  }
  return { problems };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const i = process.argv.indexOf('--root');
  const root = i > 0 ? resolve(process.argv[i + 1]) : resolve(dirname(fileURLToPath(import.meta.url)), '..');
  const { problems } = run({ root });
  process.exit(problems.length ? 1 : 0);
}
