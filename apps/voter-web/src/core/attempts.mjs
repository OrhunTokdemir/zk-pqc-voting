// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The growing wait after wrong PINs (docs/decisions.md, "Faz 9", "PIN kuralları"). It slows down someone
// who tries PINs in this browser. It does not protect a copied record: that is the PIN's length and
// Argon2id's cost. The secret is never deleted.

/** Wrong PINs before the first wait. */
export const FREE_ATTEMPTS = 5;
const FIRST_WAIT_MS = 30_000;
const LONGEST_WAIT_MS = 60 * 60_000;

export const NO_ATTEMPTS = Object.freeze({ failed: 0, until: 0 });

/** The state after one more wrong PIN at `now` (ms): 30 s at the fifth, doubling, at most an hour. */
export function afterWrongPin(attempts, now) {
  const failed = attempts.failed + 1;
  if (failed < FREE_ATTEMPTS) return { failed, until: 0 };
  // The exponent is capped too: 2^1000 is Infinity.
  const wait = FIRST_WAIT_MS * 2 ** Math.min(failed - FREE_ATTEMPTS, 10);
  return { failed, until: now + Math.min(wait, LONGEST_WAIT_MS) };
}

/** Milliseconds until the next try is allowed. A clock set back never waits longer than the longest wait. */
export function waitLeft(attempts, now) {
  return Math.min(Math.max(attempts.until - now, 0), LONGEST_WAIT_MS);
}
