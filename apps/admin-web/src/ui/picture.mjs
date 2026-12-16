// SPDX-License-Identifier: MIT OR Apache-2.0
//
// A candidate's picture as it goes into a draft. The browser draws the chosen file anew, small enough for
// the server: whatever else was in the file (place, camera, name) stays on this computer.

import { LIMITS } from '../core/draft.mjs';

/** Longest side of the drawn picture, in pixels. */
const SIDE = 512;
/** JPEG qualities to try, best first, until the picture is small enough. */
const QUALITIES = [0.9, 0.8, 0.7, 0.55, 0.4, 0.25];

/**
 * @param file  what the person chose
 * @returns `{ bytes, data }`: the size and the base64 text of a JPEG under the server's limit
 * @throws  `picture_unreadable` or `picture_too_large`
 */
export async function shrink(file) {
  const source = await createImageBitmap(file).catch(() => {
    throw new Error('picture_unreadable');
  });
  const scale = Math.min(1, SIDE / Math.max(source.width, source.height));
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round(source.width * scale));
  canvas.height = Math.max(1, Math.round(source.height * scale));
  const context = canvas.getContext('2d');
  // JPEG has no transparency: without this, see-through parts would become black.
  context.fillStyle = '#fff';
  context.fillRect(0, 0, canvas.width, canvas.height);
  context.imageSmoothingQuality = 'high';
  context.drawImage(source, 0, 0, canvas.width, canvas.height);
  source.close();
  for (const quality of QUALITIES) {
    const blob = await new Promise((done) => canvas.toBlob(done, 'image/jpeg', quality));
    if (blob && blob.size < LIMITS.imageBytes) {
      const bytes = new Uint8Array(await blob.arrayBuffer());
      return { bytes: bytes.length, data: btoa(Array.from(bytes, (b) => String.fromCharCode(b)).join('')) };
    }
  }
  throw new Error('picture_too_large');
}
