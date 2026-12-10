#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// make check-workflows: enforces the GitHub Actions rules of this project on every workflow file, so that
// nobody has to review them by eye. zizmor and actionlint run next to it (Makefile, guard.yml).
//
//  1. No secret references: the only allowed one is secrets.GITHUB_TOKEN (no `secrets: inherit` either).
//  2. No dangerous triggers: pull_request_target, workflow_run, issue_comment, repository_dispatch.
//  3. Least privilege: top-level `permissions: {contents: read}`; job-level permissions only for jobs in
//     JOB_PERMISSIONS (with a reason).
//  4. Every `uses:` pinned to a full 40-character commit SHA, with the version tag in a trailing comment.
//  5. actions/checkout always with `persist-credentials: false`.
//  6. GitHub-hosted runners only: standard labels; no self-hosted, groups or expressions in runs-on.
//  7. Profile lock: ETH_PROFILE=anvil and ARWEAVE_PROFILE=arlocal; no real-network profile anywhere.
//  8. Artifact and cache paths from an allowlist; never .env (except .env.example/.env.ci), secrets/, data/.
//  9. Log safety: no `set -x`, `env`, `printenv`, `docker compose config`, `docker inspect`, `bash -x`.
// 10. (self-test) scripts/test/check-workflows.test.mjs runs good and bad example workflows.
// Also: every job has `timeout-minutes`.
//
// Usage: node scripts/check-workflows.mjs [files...]   (default: .github/workflows/*.yml|yaml)
//        node scripts/check-workflows.mjs --list-actions   (the actions used, for the repo allowlist)

import { readdirSync, readFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parse } from 'yaml';

const FORBIDDEN_TRIGGERS = ['pull_request_target', 'workflow_run', 'issue_comment', 'repository_dispatch'];

export const ALLOWED_RUNNERS = new Set([
  'ubuntu-latest', 'ubuntu-24.04', 'ubuntu-22.04', 'ubuntu-24.04-arm', 'ubuntu-22.04-arm',
  'windows-latest', 'windows-2025', 'windows-2022', 'macos-latest', 'macos-15', 'macos-14',
]);

/** "<workflow file>:<job id>" → { permissions, reason }. Job-level permissions must match exactly. */
export const JOB_PERMISSIONS = {};

const ARTIFACT_ACTIONS = /^actions\/(upload-artifact|download-artifact|cache(\/save|\/restore)?)$/;
const ALLOWED_PATHS = [
  /^reports(\/|$)/, /^test-results(\/|$)/, /^target(\/|$)/, /^tools\/arlocal\/node_modules(\/|$)/,
  /^node_modules(\/|$)/, /^~\/\.cargo\/(registry|git|bin)(\/|$)/, /^~\/\.npm(\/|$)/, /^~\/\.rustup(\/|$)/,
];
const FORBIDDEN_PATH = /(^|\/)(\.env(?!\.example$|\.ci$)[^/]*|secrets|data)(\/|$)/;
const CATCH_ALL = /^(\.\/?|\*+(\/\*+)*)$/;
const REAL_PROFILES = /\b(sepolia|mainnet|turbo-dev|arweave-mainnet|anvil-fork)\b/i;
const LOG_UNSAFE = [
  [/(^|[\s;&|(])set\s+-[a-zA-Z]*x/m, '`set -x` prints every command with its expanded values'],
  [/set\s+-o\s+xtrace/, '`set -o xtrace`'],
  [/(^|[;&|(]\s*|\n\s*|^\s*)env\s*($|[;&|)\n])/m, 'bare `env` prints the whole environment'],
  [/\bprintenv\b/, '`printenv`'],
  [/docker([\s-]+)compose\b[^\n]*\bconfig\b/, '`docker compose config` prints interpolated values'],
  [/\bdocker\s+(container\s+)?inspect\b/, '`docker inspect` shows container environment'],
];

const SHA_REF = /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_./-]+@[0-9a-f]{40}$/;
const DOCKER_REF = /^docker:\/\/[^@\s]+@sha256:[0-9a-f]{64}$/;

const isObj = (x) => x !== null && typeof x === 'object' && !Array.isArray(x);

function triggers(on) {
  if (typeof on === 'string') return [on];
  if (Array.isArray(on)) return on.map(String);
  if (isObj(on)) return Object.keys(on);
  return [];
}

function deepEqual(a, b) {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** Checks one workflow (text + file name). Returns a list of "file[:where]: rule N: message". */
export function checkWorkflow(text, file) {
  const errs = [];
  const err = (where, rule, msg) => errs.push(`${file}${where ? `:${where}` : ''}: rule ${rule}: ${msg}`);
  let wf;
  try {
    wf = parse(text);
  } catch (e) {
    return [`${file}: not valid YAML (${e.message.split('\n')[0]})`];
  }
  if (!isObj(wf)) return [`${file}: not a workflow`];
  const lines = text.split(/\r?\n/);

  // 1. Secret references (raw text, so that no expression form slips through).
  for (const m of text.matchAll(/secrets\s*(?:\.\s*([A-Za-z_][A-Za-z0-9_-]*)|\[\s*['"]?([^'"\]]+)['"]?\s*\])/g)) {
    const name = m[1] ?? m[2];
    if (name !== 'GITHUB_TOKEN') err('', 1, `secret reference secrets.${name} (only secrets.GITHUB_TOKEN is allowed)`);
  }
  if (/toJSON\(\s*secrets\s*\)/.test(text)) err('', 1, 'toJSON(secrets) exposes every secret');
  if (/^\s*secrets\s*:\s*inherit\b/m.test(text)) err('', 1, '`secrets: inherit` passes every secret');

  // 2. Triggers.
  for (const t of triggers(wf.on)) if (FORBIDDEN_TRIGGERS.includes(t)) err('on', 2, `forbidden trigger ${t}`);

  // 3. Top-level permissions.
  if (!deepEqual(wf.permissions, { contents: 'read' })) err('permissions', 3, 'top level must be exactly `permissions: { contents: read }`');

  const envChecks = (envObj, where) => {
    if (!isObj(envObj)) return;
    for (const [k, v] of Object.entries(envObj)) {
      if (k === 'ETH_PROFILE' && v !== 'anvil') err(where, 7, 'ETH_PROFILE must be anvil');
      if (k === 'ARWEAVE_PROFILE' && v !== 'arlocal') err(where, 7, 'ARWEAVE_PROFILE must be arlocal');
      if (typeof v === 'string' && REAL_PROFILES.test(v)) err(where, 7, `${k} names a real-network profile`);
    }
  };
  const shellCheck = (shell, where) => {
    if (typeof shell === 'string' && /(^|\s)-[a-zA-Z]*x/.test(shell)) err(where, 9, '`shell` with -x traces commands');
  };
  envChecks(wf.env, 'env');
  shellCheck(wf.defaults?.run?.shell, 'defaults');

  const jobs = isObj(wf.jobs) ? wf.jobs : {};
  if (!Object.keys(jobs).length) err('jobs', 0, 'no jobs');
  for (const [jobId, job] of Object.entries(jobs)) {
    const jw = `jobs.${jobId}`;
    if (!isObj(job)) continue;

    // 3. Job-level permissions.
    if (job.permissions !== undefined) {
      const allowed = JOB_PERMISSIONS[`${basename(file)}:${jobId}`];
      if (!allowed) err(jw, 3, 'job-level permissions are only allowed for jobs listed in JOB_PERMISSIONS');
      else if (!deepEqual(job.permissions, allowed.permissions)) err(jw, 3, 'job permissions differ from JOB_PERMISSIONS');
    }

    // 6. Runners.
    if (job.uses === undefined) {
      const ro = job['runs-on'];
      const labels = typeof ro === 'string' ? [ro] : Array.isArray(ro) ? ro : null;
      if (!labels) err(jw, 6, 'runs-on must be a standard GitHub-hosted label (no groups)');
      else for (const l of labels) {
        if (typeof l !== 'string' || l.includes('${{')) err(jw, 6, 'runs-on must not use expressions');
        else if (!ALLOWED_RUNNERS.has(l)) err(jw, 6, `runner label "${l}" is not a standard GitHub-hosted runner`);
      }
      if (job['timeout-minutes'] === undefined) err(jw, 0, 'every job needs timeout-minutes');
    }

    // 4. Reusable workflow at job level.
    if (job.uses !== undefined) checkUses(job.uses, jw);
    if (job.secrets !== undefined) err(jw, 1, 'passing secrets to a reusable workflow is not allowed');

    envChecks(job.env, `${jw}.env`);
    shellCheck(job.defaults?.run?.shell, `${jw}.defaults`);

    const steps = Array.isArray(job.steps) ? job.steps : [];
    steps.forEach((step, i) => {
      if (!isObj(step)) return;
      const sw = `${jw}.steps[${i}]${step.name ? ` (${step.name})` : ''}`;
      envChecks(step.env, sw);
      shellCheck(step.shell, sw);
      if (typeof step.uses === 'string') {
        checkUses(step.uses, sw);
        const action = step.uses.split('@')[0];
        // 5. checkout.
        if (action === 'actions/checkout') {
          const pc = step.with?.['persist-credentials'];
          if (pc !== false && pc !== 'false') err(sw, 5, 'actions/checkout needs `persist-credentials: false`');
        }
        // 8. Artifact / cache paths.
        if (ARTIFACT_ACTIONS.test(action) && step.with?.path !== undefined) {
          for (const raw of String(step.with.path).split('\n')) {
            const p = raw.trim().replace(/^!/, '');
            if (!p) continue;
            if (FORBIDDEN_PATH.test(p) || CATCH_ALL.test(p)) err(sw, 8, `path "${p}" is not allowed (.env, secrets/, data/ or a catch-all)`);
            else if (!ALLOWED_PATHS.some((re) => re.test(p))) err(sw, 8, `path "${p}" is not in the artifact/cache allowlist`);
          }
        }
        // 7. Real profiles in inputs.
        if (isObj(step.with)) {
          for (const [k, v] of Object.entries(step.with)) {
            if (typeof v === 'string' && REAL_PROFILES.test(v) && !/^actions\//.test(action)) err(sw, 7, `input ${k} names a real-network profile`);
          }
        }
      }
      if (typeof step.run === 'string') {
        // 9. Log safety.
        for (const [re, why] of LOG_UNSAFE) if (re.test(step.run)) err(sw, 9, why);
        // 7. Profiles in scripts.
        for (const m of step.run.matchAll(/\b(ETH_PROFILE|ARWEAVE_PROFILE)=(\S+)/g)) {
          const want = m[1] === 'ETH_PROFILE' ? 'anvil' : 'arlocal';
          if (m[2].replace(/['"]/g, '') !== want) err(sw, 7, `${m[1]} must be ${want}`);
        }
        if (REAL_PROFILES.test(step.run)) err(sw, 7, 'script names a real-network profile');
      }
    });
  }

  function checkUses(uses, where) {
    if (uses.startsWith('./')) return;
    if (uses.startsWith('docker://')) {
      if (!DOCKER_REF.test(uses)) err(where, 4, `docker action must be pinned by sha256 digest: ${uses}`);
      return;
    }
    if (!SHA_REF.test(uses)) {
      err(where, 4, `uses must be pinned to a full commit SHA: ${uses}`);
      return;
    }
    const line = lines.find((l) => l.includes(uses));
    if (!line || !/#\s*\S/.test(line.slice(line.indexOf(uses) + uses.length))) err(where, 4, `pinned uses needs the version tag in a trailing comment: ${uses}`);
  }

  return errs;
}

export function listActions(texts) {
  const set = new Set();
  for (const t of texts) for (const m of t.matchAll(/uses:\s*([^\s#]+)/g)) if (!m[1].startsWith('./')) set.add(m[1].split('@')[0]);
  return [...set].sort();
}

function defaultFiles(root) {
  const dir = join(root, '.github', 'workflows');
  try {
    return readdirSync(dir).filter((f) => /\.ya?ml$/.test(f)).sort().map((f) => join(dir, f));
  } catch {
    return [];
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
  const args = process.argv.slice(2);
  const listMode = args.includes('--list-actions');
  const files = args.filter((a) => !a.startsWith('--'));
  const targets = files.length ? files.map((f) => resolve(f)) : defaultFiles(root);
  if (!targets.length) {
    console.error('check-workflows: no workflow files found');
    process.exit(1);
  }
  const texts = targets.map((f) => readFileSync(f, 'utf8'));
  if (listMode) {
    console.log(listActions(texts).join('\n'));
    process.exit(0);
  }
  const errs = targets.flatMap((f, i) => checkWorkflow(texts[i], f.startsWith(root) ? f.slice(root.length + 1) : f));
  if (errs.length) {
    console.error(errs.join('\n'));
    console.error(`\ncheck-workflows: ${errs.length} violation(s) in ${targets.length} file(s).`);
    process.exit(1);
  }
  console.log(`check-workflows: ${targets.length} workflow file(s) OK.`);
}
