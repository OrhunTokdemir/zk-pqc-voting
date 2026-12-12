// SPDX-License-Identifier: MIT OR Apache-2.0
//
// A `node --test` reporter that writes one JSON line per finished test: which file it is in, its name,
// whether it passed. The built-in `spec` reporter shows names but not files, so the CI job summary
// (scripts/test-summary.mjs) reads these lines instead to group tests by file.
//
// It runs next to `spec`, never instead of it (see package.json and the Makefile):
//   node --test --test-reporter=spec --test-reporter-destination=stdout \
//               --test-reporter=./scripts/test-reporter.mjs --test-reporter-destination=<file> ...
// Locally the destination is a file in the temporary directory (Node fsyncs it, which /dev/null refuses);
// CI sets NODE_TEST_REPORT to a file under $RUNNER_TEMP.

import { relative, resolve } from 'node:path';

// The repo root, so that the file paths in the report match the paths in docs/TESTS.md.
const ROOT = resolve(import.meta.dirname, '..');

/** Turns one `test:pass` / `test:fail` event into the record we keep, or null for suites. */
export function record(type, data) {
  // `describe` blocks also send pass/fail events; their tests are reported on their own.
  if (data.details?.type === 'suite') return null;
  let status = type === 'test:pass' ? 'pass' : 'fail';
  // Skipped and todo tests arrive as "pass" events with a flag.
  if (data.skip !== undefined && data.skip !== false) status = 'skip';
  else if (data.todo !== undefined && data.todo !== false && status === 'pass') status = 'skip';
  return {
    // Events from a test file carry its absolute path; keep it relative to the repo root.
    file: data.file ? relative(ROOT, data.file) : '(unknown file)',
    name: data.name,
    nesting: data.nesting ?? 0,
    status,
    ms: Math.round(data.details?.duration_ms ?? 0),
  };
}

/** The reporter itself: node passes the stream of test events, we yield output text. */
export default async function* jsonLines(source) {
  for await (const event of source) {
    if (event.type !== 'test:pass' && event.type !== 'test:fail') continue;
    const r = record(event.type, event.data);
    if (r) yield `${JSON.stringify(r)}\n`;
  }
}
