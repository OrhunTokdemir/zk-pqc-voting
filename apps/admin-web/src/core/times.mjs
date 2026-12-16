// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Times are shown and typed in Türkiye time on every computer, as `admin-cli` shows them before a signature
// (apps/admin-cli/src/text.rs): what was typed in the wizard can be compared with what is signed.

/** The zone for the screens. */
export const ZONE = 'Europe/Istanbul';
/** Türkiye has had one fixed offset since 2016: UTC+3. */
const OFFSET = 3 * 3_600;

/** The value of an `<input type="datetime-local">` as Unix seconds; `null` if it is empty or broken. */
export function parseLocal(text) {
  if (!/^\d{4}-\d\d-\d\dT\d\d:\d\d$/.test(text)) return null;
  const utc = Date.parse(`${text}:00Z`);
  return Number.isNaN(utc) ? null : utc / 1000 - OFFSET;
}

/** Unix seconds as the value of an `<input type="datetime-local">`. */
export const toLocal = (seconds) => new Date((seconds + OFFSET) * 1000).toISOString().slice(0, 16);
