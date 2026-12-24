// SPDX-License-Identifier: MIT OR Apache-2.0
//
// One step of the writer's loop: take the oldest upload job, run it, then complete it or count a failed
// attempt (queue.mjs). Used by `main.mjs run` and, one job at a time, by the tests. With `ctx.metrics`
// (metrics.mjs `writerMetrics`), each job's outcome is counted once it committed; with `ctx.notes` (progress.mjs) the
// panel's live view is told what happens.

import { ByteLimitError } from './funding.mjs';
import { kindLabel, profileLabel } from './metrics.mjs';
import { take } from './queue.mjs';
import { UPLOAD_KIND, errorKindOf, uploadJob } from './upload.mjs';

/**
 * Takes and handles one `arweave_upload` job. Returns null when the queue has none, otherwise
 * `{ job, item, ok: true, ...uploadJob result }` or `{ job, item, ok: false, errorKind, failed }`. An item that does
 * not fit the byte limit goes back to the queue unchanged, with `overLimit` (why): the writer stops there.
 * @param {import('pg').Pool} pool
 * @param {{profile:string, publisher:object, transport:object, byteLimit?:import('./funding.mjs').ByteLimit, metrics?:ReturnType<import('./metrics.mjs').writerMetrics>,
 *   notes?:import('./progress.mjs').Notes, onTrouble?:(what:object) => void}} ctx
 */
export async function processOne(pool, ctx) {
  const job = await take(pool, [UPLOAD_KIND]);
  if (!job) return null;
  const started = performance.now();
  const { metrics: m, notes } = ctx;
  const item = job.payload?.item;
  let result;
  try {
    result = await uploadJob(job, {
      ...ctx,
      onTrouble(what) {
        ctx.onTrouble?.(what);
        notes?.silent(item);
      },
    });
  } catch (e) {
    if (e instanceof ByteLimitError) {
      await job.abandon();
      notes?.atLimit(item);
      return { job: job.id, item, ok: false, errorKind: 'byte_limit', failed: false, overLimit: e.message };
    }
    const errorKind = errorKindOf(e);
    const { failed } = await job.retry(errorKind);
    notes?.failed(item, failed);
    m?.retries.add([UPLOAD_KIND]);
    m?.jobSeconds.observe([UPLOAD_KIND], (performance.now() - started) / 1000);
    return { job: job.id, item, ok: false, errorKind, failed };
  }
  await job.complete();
  if (!result.already) notes?.uploaded(item);
  const seconds = (performance.now() - started) / 1000;
  m?.jobSeconds.observe([UPLOAD_KIND], seconds);
  if (m && !result.already) {
    const labels = [profileLabel(ctx.profile), kindLabel(result.kind)];
    m.items.add(labels);
    m.dataItems.add(labels, result.sent);
    m.bytes.add(labels, result.bytes);
    m.winc.add(labels, Number(result.winc));
    m.seconds.observe(labels, seconds);
  }
  return { job: job.id, item, ok: true, ...result };
}
