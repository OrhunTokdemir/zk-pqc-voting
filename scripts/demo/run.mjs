// SPDX-License-Identifier: MIT OR Apache-2.0
//
// One mock election at a time: starts scripts/e2e with the chosen options and the panel next to it, follows
// what they print, and stops them. By default only the public settings of .env.e2e, development keys, Anvil and
// ArLocal. When the person chose a live network (networks.mjs), the script asks before anything is sent; this file
// shows its questions to the page and hands the page's answers back.

import { spawn } from 'node:child_process';
import { readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { layerOf, originsOf, PERMANENT } from './networks.mjs';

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
/** A question of the script (scripts/lib/confirm.sh, `confirm_page`): number, kind, word, seconds, what to show. */
const QUESTION = /^e2e: question (\d+) (sepolia|turbo-dev|arweave-mainnet|paid|limit) (sepolia|turbo-dev|arweave-mainnet) (\d+) (\{.*\})$/;
const ANSWERED = /^e2e: answer (\d+) (yes|no|timeout|closed)$/;
/** The script's line when it begins with something that takes a while. */
const STEP = /^e2e: step (network|room|build|estimate|uploads|services)$/;
/** The script's line when the write waits at its Sepolia limit. */
const AT_LIMIT = 'e2e: the Sepolia limit is reached; the write waits for the panel';
/** The script's line when turbo-dev does not work now: the run ends before anything is sent. */
const OUTAGE = 'e2e: turbo-dev is out of order; nothing was sent';
/** The script's line about the report it keeps of a permanent election: the election's id and the folder. */
const REPORT = /^e2e: kept ([0-9a-f]{56}) (reports\/[\w-]+)$/;
/** Longest wait for a new login link of the panel. */
const LINK_WAIT = 10_000;
/** Lines of output kept for the page when something fails, and how many of those before the services' logs. */
const KEPT = 30;
const CAUSE = 8;
/** The heading of a service's log, which the script prints after something failed. */
const LOG = '----- data/e2e/logs/';
/** The voting server's line when an election closes, and the writer's lines about the ballots' proofs and Turbo's silence. */
const QUEUED = /election ([0-9a-f]+): closed; (\d+) counted ballots queued for Arweave$/;
const UPLOADED = /^arweave-writer: item (\d+) \(ballot-proof\): /;
const SILENCE = /^arweave-writer: no answer from Turbo /;

/** The options of scripts/e2e for what the page asked for, or an `Error` whose message is the reason. */
export function options({ voters, length, signing, cheating, profile, ethereum, arweave } = {}) {
  layerOf({ ethereum, arweave }); // refuses an unknown network
  if (!Number.isInteger(voters) || voters < VOTERS.least || voters > VOTERS.most) throw new Error('voters');
  if (signing !== 'panel' && signing !== 'automatic') throw new Error('signing');
  if (typeof cheating !== 'boolean' || (cheating && voters < 8)) throw new Error('cheating');
  if (!PROFILES.includes(profile)) throw new Error('profile');
  const wide = profile === 'babybear8';
  // Permanent: only the election whose size was measured, with room for the person's own ballot, and nothing in it that a
  // person wrote (devtool, `check_permanent`, refuses the rest as well).
  const permanent = arweave === 'arweave-mainnet';
  if (permanent && voters >= PERMANENT.voters) throw new Error('voters');
  if (permanent && signing !== 'automatic') throw new Error('signing');
  if (permanent && wide) throw new Error('profile');
  const live = [...(ethereum === 'sepolia' ? ['--sepolia'] : []), ...(arweave === undefined || arweave === 'local' ? [] : [`--${arweave}`])];
  const out = ['--demo', ...live, '--voters', String(voters), ...(cheating ? CHEATING : []), '--profile', profile];
  // In the panel the person decides what the election is like, its schedule included. The fake voters
  // prove in `profile`: they take part in an election of that profile only.
  if (signing === 'panel') return [...out, '--guest', '10', '--panel'];
  if (!Object.hasOwn(LENGTHS, length)) throw new Error('length');
  const { register, extra } = LENGTHS[length];
  // A BabyBear⁸ election aggregates nothing, so it has no group size. A permanent one keeps devtool's own: every smaller
  // group adds files that its measured size does not count.
  return [...out, '--guest', String(extra), '--register', String(register), '--candidates', '3', ...(wide || permanent ? [] : ['--group-size', '8'])];
}

/**
 * How far the ballots' uploads are, from the lines of the voting server and of the writer: `done` of `total` ballots,
 * and whether the last thing the writer said is that Turbo did not answer. `null` when there is nothing to show.
 */
export function uploadsOf(server, writer) {
  const queued = new Map();
  for (const line of server.split('\n')) {
    const [, election, count] = QUEUED.exec(line) ?? [];
    if (election) queued.set(election, Number(count));
  }
  const items = new Set();
  let silent = false;
  for (const line of writer.split('\n')) {
    if (line === '') continue;
    silent = SILENCE.test(line);
    const [, item] = UPLOADED.exec(line) ?? [];
    if (item) items.add(item);
  }
  const total = [...queued.values()].reduce((sum, n) => sum + n, 0);
  return total > 0 || silent ? { done: Math.min(items.size, total), total, silent } : null;
}

/** What the script does before the election starts, in its order. */
export function stepsOf({ ethereum, arweave }) {
  const [first, uploads] = { 'turbo-dev': [['network'], ['uploads']], 'arweave-mainnet': [['room'], ['uploads']] }[arweave] ?? [[], []];
  return [...first, ...(ethereum === 'sepolia' ? ['build', 'estimate', ...uploads] : [...uploads, 'build']), 'services'];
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
  /**
   * `root` is the repository. `start` and `origins` (settings layer → the addresses of the applications) are
   * replaced by the tests.
   */
  constructor({ root, start = spawn, origins = (layer) => originsOf(root, layer) }) {
    Object.assign(this, { root, spawn: start, origins });
    this.reset();
  }

  reset() {
    /** idle → starting → running → finished, or failed; stopping on the way back to idle. */
    this.state = 'idle';
    this.signing = null;
    this.startedAt = 0;
    this.lines = [];
    /** The last lines before the services' logs: the program that failed said why there. */
    this.cause = [];
    /** What the script is busy with, and since when. */
    this.step = null;
    /** Why devtool's fake voters cannot take part in the last election from the panel; `null` if they can. */
    this.refused = null;
    /** The name of the election they take part in: the first one that fits. */
    this.joined = null;
    /** The run's settings layer, its applications' addresses, and where its records go. */
    this.layer = 'e2e';
    this.at = null;
    this.networks = { ethereum: 'local', arweave: 'local' };
    /** The script's open question; why a run ended when its last question was not answered with yes. */
    this.question = null;
    this.declined = null;
    /** The run ended because turbo-dev does not work now. */
    this.outage = false;
    /** The write waits at its Sepolia limit for the person at the panel. */
    this.atLimit = false;
    /** The election ran: what it uploaded by then stays, on a network where things stay. */
    this.ran = false;
    /** The report of a permanent election: `{ id, folder }`. */
    this.kept = null;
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
    const layer = layerOf(request);
    // Read before anything starts: broken settings are the request's failure.
    const at = this.origins(layer);
    this.reset();
    Object.assign(this, { layer, at, networks: { ethereum: request.ethereum ?? 'local', arweave: request.arweave ?? 'local' } });
    this.state = 'starting';
    this.signing = request.signing;
    this.lang = request.lang === 'en' ? 'en' : 'tr';
    this.startedAt = Date.now();
    // Its own process group, so that stopping also reaches a build that is still running.
    const child = this.spawn(join(this.root, 'scripts/e2e'), args, {
      cwd: this.root,
      env: { ...process.env, ZKV_CONFIG: layer },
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
      this.question = null;
      this.closePanel();
      if (this.state === 'stopping') this.reset();
      else if (this.state !== 'finished' || code !== 0) this.state = 'failed';
      else this.reset();
    });
  }

  /** One line of the script or of devtool. */
  heard(line) {
    const asked = QUESTION.exec(line);
    if (asked) {
      const [, id, kind, word, seconds, shown] = asked;
      try {
        this.question = { id: Number(id), kind, word, until: Date.now() + Number(seconds) * 1000, shown: JSON.parse(shown) };
      } catch {
        // Not a question this page can show: it stays unanswered, which is a no.
      }
      return;
    }
    const [, answered, answer] = ANSWERED.exec(line) ?? [];
    if (answered) {
      this.question = null;
      this.declined = answer === 'yes' ? null : answer;
      return;
    }
    const [, step] = STEP.exec(line) ?? [];
    if (step) {
      this.step = { name: step, since: Date.now() };
      return;
    }
    if (line === AT_LIMIT) this.atLimit = true;
    if (line === OUTAGE) this.outage = true;
    const [, id, folder] = REPORT.exec(line) ?? [];
    if (id) this.kept = { id, folder };
    if (line.startsWith(LOG) && this.cause.length === 0) {
      this.cause = this.lines.filter((l) => l.trim() !== '').slice(-CAUSE);
      this.lines = [];
    }
    this.lines = [...this.lines, line].slice(-KEPT);
    if (line.startsWith(REFUSED)) this.refused = line.slice(REFUSED.length);
    if (line.startsWith(ACCEPTED)) {
      this.refused = null;
      this.joined = line.slice(ACCEPTED.length);
    }
    if (this.state === 'starting' && line === 'e2e: the mock election runs') {
      this.state = 'running';
      this.ran = true;
      this.openPanel();
    }
    if (this.state === 'running' && line === 'e2e: the mock election is finished') this.state = 'finished';
  }

  /**
   * The person's answer to the open question: its word, or `no`. Anything else, and an answer to a question that is
   * not open, is an `Error` and reaches nothing.
   */
  answer({ id, word } = {}) {
    if (!this.question || this.question.id !== id) throw new Error('question');
    if (word !== this.question.word && word !== 'no') throw new Error('word');
    this.question = null;
    this.services.stdin.write(`${id} ${word}\n`);
  }

  /** The panel with the development key, which needs no password. */
  openPanel() {
    const child = this.spawn(join(this.root, 'target/release/admin-cli'), ['--dev-seed', '--yes', '--lang', this.lang, 'panel'], {
      cwd: this.root,
      env: { ...process.env, ZKV_CONFIG: this.layer },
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
    this.question = null;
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
      const answer = await fetch(`${this.at.voting}/v1/elections`, { signal: AbortSignal.timeout(2_000) });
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

  /**
   * The signature an election waits for, when the person is the administration: what is to be signed is there and its
   * signed version is not. The voting root matters most: without it the voting does not start. Public data only.
   */
  async signature(elections) {
    const there = async (path) => {
      const answer = await fetch(`${this.at.voting}/v1/elections/${path}`, { signal: AbortSignal.timeout(2_000) });
      // Only whether it is there counts, not the list of leaves in it.
      await answer.body?.cancel();
      return answer.ok;
    };
    for (const { id, name, phase, schedule } of elections) {
      const over = phase === 'preparation' && Date.now() / 1000 >= schedule.preparation_end;
      const [kind, path] = over ? ['voting_root', 'voting-tree'] : phase === 'counting' ? ['result', 'result'] : [];
      if (!kind) continue;
      try {
        if (!(await there(`${id}/${path}`)) && (await there(`${id}/${path}/draft`))) return { kind, name, start: schedule.voting_start };
      } catch {
        // The server did not answer; the page asks again in two seconds.
      }
    }
    return null;
  }

  /** The uploads of the running election; its services' logs are new in every run. */
  uploads() {
    const log = (name) => {
      try {
        return readFileSync(join(this.root, `data/e2e/logs/${name}.log`), 'utf8');
      } catch {
        return '';
      }
    };
    return uploadsOf(log('voting-server'), log('arweave-writer'));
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
    const elections = up ? await this.elections() : [];
    const byHand = this.state === 'running' && this.signing === 'panel';
    const summary = this.state === 'finished' ? fresh(join(run, 'summary.json'), this.startedAt) : null;
    return {
      state: this.state,
      signing: this.signing,
      panel: this.panel !== null,
      // A made-up account of this run's e-Devlet stand-in.
      voter: guest && { identity: guest.identity, password: guest.password },
      elections,
      signature: byHand ? await this.signature(elections) : null,
      uploads: this.state === 'running' ? this.uploads() : null,
      // Several elections in one run: the fake voters stay with the one they joined.
      joined: byHand && elections.length > 1 ? this.joined : null,
      checks: summary?.checks.map(({ name, ok, detail }) => ({ name, ok, detail })) ?? [],
      lines: this.state === 'failed' ? [...this.cause, ...this.lines] : [],
      refused: this.state === 'running' ? this.refused : null,
      networks: this.networks,
      // Before the election: the steps, the one it is at, whole seconds, and the programs' last line, so that a
      // person sees that a long step is still working.
      progress: this.state === 'starting' ? {
        steps: stepsOf(this.networks),
        at: this.step?.name ?? null,
        seconds: Math.floor((Date.now() - this.startedAt) / 1000),
        stepSeconds: this.step ? Math.floor((Date.now() - this.step.since) / 1000) : 0,
        line: this.lines.findLast((l) => l.trim() !== '')?.trim().slice(0, 160) ?? '',
      } : null,
      question: this.question && { ...this.question },
      declined: this.state === 'failed' ? this.declined : null,
      outage: this.state === 'failed' && this.outage,
      // Ended early on Arweave's main network: what was uploaded stays there.
      partial: this.state === 'failed' && this.ran && this.networks.arweave === 'arweave-mainnet',
      kept: this.state === 'finished' ? this.kept : null,
      atLimit: this.state === 'running' && this.atLimit,
    };
  }
}
