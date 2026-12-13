// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The voting database's job queue, from Node. The protocol is crates/db/src/queue.rs, step by step:
//
// 1. Take:     BEGIN; SELECT ... FROM jobs WHERE NOT failed AND kind = ANY($1) ORDER BY id LIMIT 1
//              FOR UPDATE SKIP LOCKED; SAVEPOINT job_work. Two workers never get the same job.
// 2. Work:     the job's own writes go through the same connection, inside the same transaction.
// 3. Complete: DELETE the job; COMMIT. The work and the deletion become visible together, or not at all.
// 4. Retry:    ROLLBACK TO SAVEPOINT job_work (undoing the work's writes); attempts + 1, last_error = a fixed
//              lowercase word (never a message with data in it), failed after MAX_ATTEMPTS; COMMIT.
// 5. Crash:    PostgreSQL rolls the transaction back; the job is available again, unchanged.
//
// An idle worker waits for NOTIFY on `zkv_jobs_<schema>` (sent by a trigger when a job is added or released)
// and also polls every few seconds in case a notification was missed.

import pg from 'pg';

/** Failed attempts after which a job is marked `failed` (crates/db/src/queue.rs MAX_ATTEMPTS). */
export const MAX_ATTEMPTS = 5;
/** How long an idle worker sleeps at most before looking again. */
export const DEFAULT_POLL_MS = 5000;

/** Same rule as the `last_error` CHECK: 1–64 characters of a-z, 0-9, _, starting with a letter. */
export const isErrorKind = (s) => typeof s === 'string' && /^[a-z][a-z0-9_]{0,63}$/.test(s);

/**
 * Connection settings for `pg`. `search_path` is set at connection time, as crates/db does, so every query
 * sees the configured schema (e.g. `e2e`) without naming it.
 * @param {{host:string, port:number, user:string, database:string, schema:string}} db
 * @param {string} password
 */
export function connectionConfig(db, password) {
  return {
    host: db.host,
    port: db.port,
    user: db.user,
    database: db.database,
    password,
    options: `-c search_path=${db.schema}`,
    application_name: 'arweave-writer',
  };
}

/** A job taken from the queue. Holds its connection and open transaction until complete() or retry(). */
export class Job {
  #client;
  #done = false;

  constructor(client, row) {
    this.#client = client;
    this.id = Number(row.id);
    this.kind = row.kind;
    this.payload = row.payload;
    this.attempts = row.attempts;
  }

  /** The job's connection: queries here are part of the job's transaction. */
  get client() {
    return this.#client;
  }

  /** Deletes the job and commits its work. */
  async complete() {
    this.#finish();
    try {
      await this.#client.query('DELETE FROM jobs WHERE id = $1', [this.id]);
      await this.#client.query('COMMIT');
    } finally {
      this.#client.release();
    }
  }

  /**
   * Undoes the job's writes and counts a failed attempt under `errorKind` (a fixed word). Returns
   * `{ failed }`: true when that was the last allowed attempt.
   */
  async retry(errorKind) {
    if (!isErrorKind(errorKind)) throw new Error('error kind must be a fixed lowercase word');
    this.#finish();
    try {
      await this.#client.query('ROLLBACK TO SAVEPOINT job_work');
      const r = await this.#client.query(
        'UPDATE jobs SET attempts = attempts + 1, last_error = $2, failed = (attempts + 1 >= $3) WHERE id = $1 RETURNING failed',
        [this.id, errorKind, MAX_ATTEMPTS],
      );
      await this.#client.query('COMMIT');
      return { failed: r.rows[0].failed };
    } finally {
      this.#client.release();
    }
  }

  /** Gives the job back unchanged (as a crash would): nothing is counted. */
  async abandon() {
    if (this.#done) return;
    this.#done = true;
    try {
      await this.#client.query('ROLLBACK');
    } finally {
      this.#client.release();
    }
  }

  #finish() {
    if (this.#done) throw new Error('job already finished');
    this.#done = true;
  }
}

/** Takes the oldest ready job of `kinds`, or returns null. */
export async function take(pool, kinds) {
  const client = await pool.connect();
  try {
    await client.query('BEGIN');
    const r = await client.query(
      'SELECT id, kind, payload, attempts FROM jobs WHERE NOT failed AND kind = ANY($1) ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED',
      [kinds],
    );
    if (r.rows.length === 0) {
      await client.query('ROLLBACK');
      client.release();
      return null;
    }
    await client.query('SAVEPOINT job_work');
    return new Job(client, r.rows[0]);
  } catch (e) {
    client.release(true); // drop the connection: its transaction state is unknown
    throw e;
  }
}

/**
 * Wakes an idle worker on the queue's NOTIFY, or after `pollMs`. Holds one dedicated connection; if it
 * breaks, the waiter reconnects and meanwhile wakes on the poll only.
 */
export class Waiter {
  #config;
  #pollMs;
  #client = null;
  #wake = null;
  // A notification that came while nobody was waiting: the next wait() returns at once (like the permit of
  // tokio's Notify in the Rust waiter), so a job queued between an empty take() and wait() is not missed.
  #pending = false;
  #closed = false;

  constructor(config, pollMs = DEFAULT_POLL_MS) {
    this.#config = config;
    this.#pollMs = pollMs;
  }

  async start() {
    await this.#listen().catch(() => {}); // a failure here only means polling until the next try
    return this;
  }

  async #listen() {
    const client = new pg.Client(this.#config);
    client.on('error', () => this.#lost(client));
    client.on('end', () => this.#lost(client));
    await client.connect();
    // The channel name follows the schema the connection sees (search_path), as the trigger does.
    const { rows } = await client.query("SELECT 'zkv_jobs_' || current_schema() AS channel");
    const channel = rows[0].channel;
    if (!/^zkv_jobs_[a-z0-9_]{1,63}$/.test(channel)) throw new Error('unexpected channel name');
    client.on('notification', () => this.#notify());
    await client.query(`LISTEN "${channel}"`);
    this.#client = client;
  }

  #notify() {
    if (this.#wake) this.#wake();
    else this.#pending = true;
  }

  #lost(client) {
    if (this.#client === client) this.#client = null;
  }

  /** Resolves on a notification or after the poll interval. */
  async wait() {
    if (!this.#client && !this.#closed) await this.#listen().catch(() => {});
    if (this.#pending || this.#closed) {
      this.#pending = false;
      return;
    }
    await new Promise((resolve) => {
      const t = setTimeout(done, this.#pollMs);
      function done() {
        clearTimeout(t);
        resolve();
      }
      this.#wake = done;
    });
    this.#wake = null;
  }

  async close() {
    this.#closed = true;
    this.#wake?.();
    const c = this.#client;
    this.#client = null;
    await c?.end().catch(() => {});
  }
}
