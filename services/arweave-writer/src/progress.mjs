// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The writer's notes for the panel's live view (docs/decisions.md, "Panelde canlı izleme"): what was uploaded, that
// Turbo gives no answer, that an upload failed or stopped at a limit. The table and its words are described in
// crates/db/src/progress.rs.
//
// Notes are for a person who watches. They go through the pool and not through the job's transaction, so that they can be
// seen while an upload still waits; one that could not be written is lost and changes nothing.
//
// A note has a time, so nothing of a single ballot may be in it: ballot proofs are noted as "n of all" only.

/** The words this writer uses (`event` in crates/db/src/progress.rs). */
export const EVENTS = ['uploaded', 'silent', 'retry', 'failed', 'at_limit'];
/** The kinds an election has many of. Of these about every tenth part is noted, and the last one. */
const MANY = ['ballot-proof', 'layer-proof'];
const PARTS_NOTED = 10;

const ABOUT = `
  SELECT i.election_id, i.kind, count(*) FILTER (WHERE a.index_id IS NOT NULL)::int AS done, count(*)::int AS total
    FROM arweave_items i JOIN arweave_items a ON a.election_id = i.election_id AND a.kind = i.kind
   WHERE i.id = $1
   GROUP BY i.election_id, i.kind`;
const ADD = "INSERT INTO progress (election_id, step, event, item, done, total) VALUES ($1, 'arweave', $2, $3, $4, $5)";

/** One writer's notes. `item` is always the row of `arweave_items` that it is working on. */
export class Notes {
  #pool;
  /** The note before: they are written one after the other. */
  #before = Promise.resolve();
  /** The newest note says that Turbo is silent. */
  #silent = false;
  /** The next upload is noted whatever its number: the first of a run, and the first after a trouble, which it ends. */
  #due = true;

  constructor(pool) {
    this.#pool = pool;
  }

  /** An upload got no answer. Several in a row are one silence. */
  silent(item) {
    if (this.#silent) return;
    this.#trouble('silent', item);
    this.#silent = true;
  }

  /** An attempt failed; `final`: it is not tried again by itself. */
  failed(item, final) {
    this.#trouble(final ? 'failed' : 'retry', item);
  }

  /** The writer stops before this item, at the limit of what it may upload or spend. */
  atLimit(item) {
    this.#trouble('at_limit', item);
  }

  /** The item is uploaded and recorded. */
  uploaded(item) {
    const due = this.#due;
    this.#due = false;
    this.#silent = false;
    this.#write(async () => {
      const { rows: [row] } = await this.#pool.query(ABOUT, [item]);
      const many = MANY.includes(row.kind);
      const { done, total } = many ? row : { done: null, total: null };
      if (!many || due || done === total || done % Math.ceil(total / PARTS_NOTED) === 0) await this.#pool.query(ADD, [row.election_id, 'uploaded', row.kind, done, total]);
    });
  }

  /** Until every note given so far is written, or lost. */
  settled() {
    return this.#before;
  }

  #trouble(event, item) {
    this.#due = true;
    this.#silent = false;
    this.#write(async () => {
      const { rows: [row] } = await this.#pool.query(ABOUT, [item]);
      await this.#pool.query(ADD, [row.election_id, event, row.kind, null, null]);
    });
  }

  #write(note) {
    this.#before = this.#before.then(note).catch(() => {});
  }
}
