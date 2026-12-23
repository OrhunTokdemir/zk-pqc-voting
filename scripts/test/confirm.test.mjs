// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The questions of scripts/e2e (scripts/lib/confirm.sh) on a real pseudo-terminal, made by `script` (util-linux):
// only the exact word is a yes, and keys pressed before the question was shown never become part of the answer. At the end:
// the same questions on the page of `make demo`, through a pipe.

import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { test } from 'node:test';
import { ROOT } from './helpers.mjs';

const ASK = 'confirm_word sepolia "Q: " && echo RESULT-yes || echo RESULT-no';
/** The question as it was before: a plain read. */
const PLAIN = 'read -r -p "Q: " a; [[ "$a" == sepolia ]] && echo RESULT-yes || echo RESULT-no';

/**
 * Runs `ask` in bash on a pseudo-terminal. `early` is typed while the script still "works"; then one of `answers` each
 * time the question appears. Resolves to the result and the number of questions.
 */
function ask({ early = '', answers = [], command = ASK }) {
  // The script says when it is working, waits for the early keys, and only then asks.
  const code = `set -euo pipefail; source scripts/lib/confirm.sh; echo WORKING; sleep 0.5; ${command}`;
  const child = spawn('script', ['-qec', `bash --norc -c '${code}'`, '/dev/null'], { cwd: ROOT, env: { ...process.env, SHELL: '/bin/bash' } });
  let out = '';
  let typed = false;
  let asked = 0;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => { child.kill('SIGKILL'); reject(new Error(`no answer: ${JSON.stringify(out)}`)); }, 10_000);
    child.on('error', reject);
    child.stdout.on('data', (d) => {
      out += d;
      if (!typed && out.includes('WORKING')) {
        typed = true;
        child.stdin.write(early);
      }
      while (asked < out.split('Q: ').length - 1) {
        const answer = answers[asked];
        asked += 1;
        if (answer !== undefined) child.stdin.write(answer);
      }
    });
    child.on('close', () => {
      clearTimeout(timer);
      resolve({ result: /RESULT-(yes|no)/.exec(out)?.[1], asked, out });
    });
  });
}

test('keys pressed before the question are not part of the answer', async () => {
  for (const early of ['', 'jl', '\n', 'ab\ncd', 'x'.repeat(1500)]) {
    const r = await ask({ early, answers: ['sepolia\n'] });
    assert.deepEqual([r.result, r.asked], ['yes', 1], JSON.stringify(early.slice(0, 10)));
  }
  // A plain read takes them: the reason for this file.
  assert.equal((await ask({ early: 'jl', answers: ['sepolia\n'], command: PLAIN })).result, 'no');
});

test('the word typed before its question was shown is not a yes', async () => {
  const r = await ask({ early: 'sepolia\n', answers: ['\n'] });
  assert.deepEqual([r.result, r.asked], ['no', 1]);
});

test('a wrong answer is shown and asked again, three times in all', async () => {
  const again = await ask({ answers: ['sepolia --allow-paid\n', '  sepolia \n'] });
  assert.deepEqual([again.result, again.asked], ['yes', 2]);
  assert.match(again.out, /That was sepolia\\ --allow-paid, not exactly 'sepolia'/);
  for (const wrong of ['Sepolia\n', 'sepoli\n', '*\n', 'sepolia2\n']) {
    const r = await ask({ answers: [wrong, wrong, wrong] });
    assert.deepEqual([r.result, r.asked], ['no', 3], wrong);
  }
});

test('Enter alone and the end of the input mean no', async () => {
  for (const answer of ['\n', '   \n', '\x04']) {
    const r = await ask({ answers: [answer] });
    assert.deepEqual([r.result, r.asked], ['no', 1], JSON.stringify(answer));
  }
});

/** Runs `confirm_page` with a wait of `wait` seconds; `answer` gets the question's number and the pipe. */
function askPage({ wait = 5, answer = () => {}, times = 1 }) {
  const once = 'confirm_page paid turbo-dev "{\\"a\\":1}" && echo RESULT-yes || echo RESULT-no';
  const code = `set -euo pipefail; source scripts/lib/confirm.sh; PAGE_WAIT=${wait}; ${Array(times).fill(once).join('; ')}`;
  const child = spawn('bash', ['--norc', '-c', code], { cwd: ROOT });
  child.stdin.on('error', () => {});
  let out = '';
  let seen = 0;
  child.stdout.on('data', (d) => {
    out += d;
    const asked = [...out.matchAll(/^e2e: question (\d+) paid turbo-dev \d+ \{"a":1\}$/gm)];
    for (; seen < asked.length; seen++) answer(Number(asked[seen][1]), child.stdin);
  });
  return new Promise((done, failed) => {
    child.on('error', failed);
    child.on('close', () => done({ results: out.match(/RESULT-\w+/g), said: out.match(/(?<=^e2e: answer \d )\w+/gm) }));
  });
}

test('on the page: only the word with its question\'s number is a yes', async () => {
  assert.deepEqual(await askPage({ answer: (n, pipe) => pipe.write(`turbo-dev\n7 turbo-dev\n${n} sepolia\n\n${n} turbo-dev\n`) }), { results: ['RESULT-yes'], said: ['yes'] });
  assert.deepEqual(await askPage({ answer: (n, pipe) => pipe.write(`${n} no\n`) }), { results: ['RESULT-no'], said: ['no'] });
  // The answer to the first question does not answer the second.
  const twice = await askPage({ times: 2, answer: (n, pipe) => pipe.write(n === 1 ? '1 turbo-dev\n1 turbo-dev\n' : '2 no\n') });
  assert.deepEqual(twice.said, ['yes', 'no']);
});

test('on the page: no answer in time and a closed page are a no', async () => {
  const early = Date.now();
  assert.deepEqual(await askPage({ wait: 1 }), { results: ['RESULT-no'], said: ['timeout'] });
  assert.ok(Date.now() - early >= 900);
  assert.deepEqual(await askPage({ answer: (_, pipe) => pipe.end() }), { results: ['RESULT-no'], said: ['closed'] });
});
