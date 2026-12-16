// SPDX-License-Identifier: MIT OR Apache-2.0
//
// One step of the writer's loop: take the oldest upload job, run it, then complete it or count a failed
// attempt (queue.mjs). Used by `main.mjs run` and, one job at a time, by the tests.

import { take } from './queue.mjs';
import { UPLOAD_KIND, errorKindOf, uploadJob } from './upload.mjs';

/**
 * Takes and handles one `arweave_upload` job. Returns null when the queue has none, otherwise
 * `{ job, item, ok: true, ...uploadJob result }` or `{ job, item, ok: false, errorKind, failed }`.
 * @param {import('pg').Pool} pool
 * @param {{profile:string, publisher:object, transport:object}} ctx
 */
export async function processOne(pool, ctx) {
  const job = await take(pool, [UPLOAD_KIND]);
  if (!job) return null;
  const item = job.payload?.item;
  let result;
  try {
    result = await uploadJob(job, ctx);
  } catch (e) {
    const errorKind = errorKindOf(e);
    const { failed } = await job.retry(errorKind);
    return { job: job.id, item, ok: false, errorKind, failed };
  }
  await job.complete();
  return { job: job.id, item, ok: true, ...result };
}
