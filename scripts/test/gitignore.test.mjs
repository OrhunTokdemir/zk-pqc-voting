// SPDX-License-Identifier: MIT OR Apache-2.0
//
// .gitignore: everything that could hold a secret is ignored; sources and the committed templates are not.
// When you change .gitignore, update these lists.

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { test } from 'node:test';
import { RAW } from '../reports-raw.mjs';
import { ROOT } from './helpers.mjs';

const MUST_IGNORE = [
  'task.md', 'research_notes/x/notes.md',
  '.env', '.env.local', '.env.production', '.env.development.local', 'apps/voter-web/.env.local', 'services/x/.env',
  'foo.env', '.envrc',
  'secrets/dev/edevlet-mldsa.seed', 'secrets/dev/postgres_password', 'secrets/dev/ohttp-gateway.key',
  'x.jwk.json', 'mainnet-keystore', 'keystores/UTC--abc', 'my-keypair.json', 'id.json', 'key.json', 'wallet.json',
  'cert.pem', 'local.config.json', '.npmrc', '.pgpass', '.netrc',
  '.claude/settings.local.json', 'CLAUDE.local.md',
  'data/devtool/voters.json', 'data/arlocal/logs', 'db.dump', 'post-processing-1/x',
  'target/debug/a', 'node_modules/x/index.js', 'tools/arlocal/node_modules/arlocal/package.json',
  'apps/voter-web/.next/x', 'apps/voter-web/voter-config.json', 'apps/voter-web/public/voter/worker.mjs', 'out/a', 'out-compressed/a', 'contracts/out/X.json', 'contracts/cache/x',
  'contracts/broadcast/x.json', 'contracts/deployments/31337.json', 'crates/wasm/pkg/x.wasm', 'a.log',
  ...RAW.flatMap((f) => [`reports/x/${f}`, `reports/x/run/${f}`]),
];

const MUST_TRACK = [
  '.env.example', '.env.ci', '.env.e2e', 'apps/voter-web/.env.example',
  '.gitignore', '.gitleaks.toml', '.nvmrc', '.claude/settings.json', 'CLAUDE.md',
  'Cargo.toml', 'Cargo.lock', 'package.json', 'package-lock.json', 'tools/arlocal/package-lock.json',
  'reports/2026-12-11-anvil-arlocal-8oy/summary.md', 'reports/x/run.json', 'reports/x/raw.tar.gz', 'reports/x/stages.csv', 'reports/2026-12-18-babybear8-profil-karari.md', '.sqlx/query-a.json',
  'crates/chain/src/signer.rs', 'crates/pq-crypto/src/seed.rs', 'crates/core/src/key.rs',
  'crates/circuits/src/output.rs', 'crates/circuits/src/outputs/mod.rs', 'apps/setup-ui/src/envfile.mjs',
  'apps/voter-web/src/core/worker.mjs', 'apps/voter-web/browser/core.test.mjs',
  'deploy/docker-compose.yml', 'deploy/postgres/init/01-init.sh', 'docs/decisions.md',
  'scripts/keys-dev.mjs', 'scripts/tool-versions', '.github/workflows/ci.yml', 'LICENSE-MIT', 'LICENSE-APACHE',
  'contracts/deployments/11155111.json', 'contracts/src/SSTORE2Store.sol', 'contracts/lib/forge-std/src/Test.sol',
];

/** Paths (of the given list) that .gitignore ignores, checked without looking at the index. */
function ignored(paths) {
  const r = spawnSync('git', ['check-ignore', '--no-index', '--stdin'], { cwd: ROOT, input: paths.join('\n'), encoding: 'utf8' });
  assert.ok(r.status === 0 || r.status === 1, `git check-ignore failed: ${r.stderr}`);
  return new Set(r.stdout.split('\n').filter(Boolean));
}

test('.gitignore ignores every path that may hold a secret or build output', () => {
  const got = ignored(MUST_IGNORE);
  assert.deepEqual(MUST_IGNORE.filter((p) => !got.has(p)), []);
});

test('.gitignore keeps sources and committed templates tracked', () => {
  assert.deepEqual([...ignored(MUST_TRACK)], []);
});
