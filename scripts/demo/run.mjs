// SPDX-License-Identifier: MIT OR Apache-2.0
//
// One mock election at a time: starts scripts/e2e with the chosen options and the panel next to it, follows
// what they print, and stops them. Only the public settings of .env.e2e, development keys, Anvil and ArLocal:
// the script refuses everything else.

import { spawn } from 'node:child_process';
import { readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';

/** Seconds the registration stays open, and what is added to the preparation and to the voting for people. */
export const LENGTHS = {
  short: { register: 180, extra: 60 },
  medium: { register: 300, extra: 240 },
  long: { register: 600, extra: 900 },
};
/** Fake voters a run may have: one proof of each runs on this computer. */
export const VOTERS = { least: 2, most: 64 };
/** One of eight fake voters for each way to cheat; every attempt has to be refused. */
const CHEATING = ['--invalid', '12.5%', '--double', '12.5%', '--race', '12.5%', '--wrong-root', '12.5%', '--unsigned', '12.5%'];
/** The proof profiles a run may prove in (docs/proof-profiles.md); the first is devtool's default. */
export const PROFILES = ['babybear4', 'babybear8'];
/** devtool's lines when its fake voters cannot take part in an election from the panel, and when they can. */
const REFUSED = 'devtool: sahte seçmenler bu oylamaya katılamaz: ';
const ACCEPTED = 'devtool: sahte seçmenler bu oylamaya katılıyor: ';
/** Longest wait for a new login link of the panel. */
const LINK_WAIT = 10_000;
/** Lines of output kept for the page when something fails. */
const KEPT = 30;

/** The options of scripts/e2e for what the page asked for, or an `Error` whose message is the reason. */
export function options({ voters, length, signing, cheating, profile } = {}) {
  if (!Number.isInteger(voters) || voters < VOTERS.least || voters > VOTERS.most) throw new Error('voters');
  if (signing !== 'panel' && signing !== 'automatic') throw new Error('signing');
  if (typeof cheating !== 'boolean' || (cheating && voters < 8)) throw new Error('cheating');
  if (!PROFILES.includes(profile)) throw new Error('profile');
  const wide = profile === 'babybear8';
  const out = ['--demo', '--voters', String(voters), ...(cheating ? CHEATING : []), '--profile', profile];
  // In the panel the person decides what the election is like, its schedule included. The fake voters
  // prove in `profile`: they take part in an election of that profile only.
  if (signing === 'panel') return [...out, '--guest', '10', '--panel'];
  if (!Object.hasOwn(LENGTHS, length)) throw new Error('length');
  const { register, extra } = LENGTHS[length];
  // A BabyBear⁸ election aggregates nothing, so it has no group size.
  return [...out, '--guest', String(extra), '--register', String(register), '--candidates', '3', ...(wide ? [] : ['--group-size', '8'])];
}

/** The JSON of `file` if it was written after `since` (milliseconds); an earlier run left the other ones. */
function fresh(file, since) {
  try {
    return statSync(file).mtimeMs >= since ? JSON.parse(readFileSync(file, 'utf8')) : null;
  } catch {
    return null;
  }
}

export class Demo {
  /** `root` is the repository, `votingServer` its origin. `start` is replaced by the tests. */
  constructor({ root, votingServer, start = spawn }) {
    Object.assign(this, { root, votingServer, spawn: start });
    this.reset();
  }

  reset() {
    /** idle → starting → running → finished, or failed; stopping on the way back to idle. */
    this.state = 'idle';
    this.signing = null;
    this.startedAt = 0;
    this.lines = [];
    /** Why devtool's fake voters cannot take part in the last election from the panel; `null` if they can. */
    this.refused = null;
    this.services = null;
    this.panel = null;
    /** The functions waiting for the panel's next link. */
    this.links = [];
  }

  get busy() {
    return this.services !== null;
  }

  /** Starts a run. Throws when one is running or the request is not valid. */
  begin(request) {
    const args = options(request);
    if (this.busy) throw new Error('busy');
    this.reset();
    this.state = 'starting';
    this.signing = request.signing;
    this.lang = request.lang === 'en' ? 'en' : 'tr';
    this.startedAt = Date.now();
    // Its own process group, so that stopping also reaches a build that is still running.
    const child = this.spawn(join(this.root, 'scripts/e2e'), args, {
      cwd: this.root,
      env: { ...process.env, ZKV_CONFIG: 'e2e' },
      stdio: ['pipe', 'pipe', 'pipe'],
      detached: true,
    });
    this.services = child;
    child.stdin.on('error', () => {});
    for (const stream of [child.stdout, child.stderr]) createInterface({ input: stream }).on('line', (line) => this.heard(line));
    this.ended = new Promise((done) => {
      child.once('error', () => done(1));
      child.once('close', (code) => done(code ?? 1));
    }).then((code) => {
      this.services = null;
      this.closePanel();
      if (this.state === 'stopping') this.reset();
      else if (this.state !== 'finished' || code !== 0) this.state = 'failed';
      else this.reset();
    });
  }

  /** One line of the script or of devtool. */
  heard(line) {
    this.lines = [...this.lines, line].slice(-KEPT);
    if (line.startsWith(REFUSED)) this.refused = line.slice(REFUSED.length);
    if (line.startsWith(ACCEPTED)) this.refused = null;
    if (this.state === 'starting' && line === 'e2e: the mock election runs') {
      this.state = 'running';
      this.openPanel();
    }
    if (this.state === 'running' && line === 'e2e: the mock election is finished') this.state = 'finished';
  }

  /** The panel with the development key, which needs no password. */
  openPanel() {
    const child = this.spawn(join(this.root, 'target/release/admin-cli'), ['--dev-seed', '--yes', '--lang', this.lang, 'panel'], {
      cwd: this.root,
      env: { ...process.env, ZKV_CONFIG: 'e2e' },
      stdio: ['pipe', 'pipe', 'pipe'],
      // Ctrl-C at the terminal is for the demo, which then stops the panel itself.
      detached: true,
    });
    this.panel = child;
    child.stdin.on('error', () => {});
    child.once('error', () => {});
    child.once('close', () => {
      if (this.panel === child) this.panel = null;
    });
    createInterface({ input: child.stderr }).on('line', (line) => this.heard(line));
    createInterface({ input: child.stdout }).on('line', (line) => {
      const [link] = /http:\/\/\S+#login=[0-9a-f]{64}/.exec(line) ?? [];
      // The link is for the browser only; nothing else of the panel's output is kept.
      if (link) for (const give of this.links.splice(0)) give(link);
    });
  }

  closePanel() {
    this.panel?.kill('SIGINT');
    this.panel = null;
  }

  /** A new login link, as if somebody pressed Enter at the panel's terminal. `null` without a panel. */
  async link() {
    if (!this.panel) return null;
    let timer;
    const given = new Promise((give) => {
      this.links.push(give);
      timer = setTimeout(() => {
        this.links = this.links.filter((g) => g !== give);
        give(null);
      }, LINK_WAIT);
    });
    this.panel.stdin.write('\n');
    const link = await given;
    clearTimeout(timer);
    return link;
  }

  /** Stops everything and waits until it is gone. */
  async stop() {
    if (!this.busy) {
      this.reset();
      return;
    }
    const finished = this.state === 'finished';
    this.state = 'stopping';
    this.closePanel();
    this.services.stdin.end();
    // After the election the script only waits for that line; it then stops the services itself.
    if (!finished) {
      try {
        process.kill(-this.services.pid, 'SIGTERM');
      } catch {
        // It ended in the meantime.
      }
    }
    await this.ended;
  }

  /** The elections on the voting server: public data, the newest schedule first. */
  async elections() {
    try {
      const answer = await fetch(`${this.votingServer}/v1/elections`, { signal: AbortSignal.timeout(2_000) });
      const { elections } = await answer.json();
      return elections.map(({ manifest: { manifest }, phase, preparation_end: early }) => ({
        id: manifest.election_id,
        name: manifest.name,
        // A BabyBear⁸ election is counted by checking every ballot proof, without aggregation.
        wide: manifest.proof_profile === 'babybear8',
        phase,
        schedule: { ...manifest.schedule, preparation_end: early?.statement.ends_at ?? manifest.schedule.preparation_end },
      }));
    } catch {
      return [];
    }
  }

  /** The id of the last election whose result is announced, for the verifier page; `null` before. */
  async finished() {
    return (await this.elections()).filter((e) => e.phase === 'final').at(-1)?.id ?? null;
  }

  /** What the page shows. */
  async view() {
    const up = this.state === 'running' || this.state === 'finished';
    const run = join(this.root, 'data/e2e/run');
    const guest = up ? fresh(join(run, 'guest.json'), this.startedAt) : null;
    const summary = this.state === 'finished' ? fresh(join(run, 'summary.json'), this.startedAt) : null;
    return {
      state: this.state,
      signing: this.signing,
      panel: this.panel !== null,
      // A made-up account of this run's e-Devlet stand-in.
      voter: guest && { identity: guest.identity, password: guest.password },
      elections: up ? await this.elections() : [],
      checks: summary?.checks.map(({ name, ok, detail }) => ({ name, ok, detail })) ?? [],
      lines: this.state === 'failed' ? this.lines : [],
      refused: this.state === 'running' ? this.refused : null,
    };
  }
}
