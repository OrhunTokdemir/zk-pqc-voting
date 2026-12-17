// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The signed result as files. They are made in the browser from what is on the screen, and only of a result the
// administration has signed: an unofficial count must not travel as a file.

/**
 * Text as one CSV field, always quoted. Names come from outside: spreadsheets would run a field that begins like
 * a formula, so such a field gets an apostrophe in front.
 */
const field = (text) => `"${(/^[=+\-@＝＋－＠]/.test(text) ? `'${text}` : text).replaceAll('"', '""')}"`;

/**
 * The votes per choice as a table for spreadsheets.
 *
 * Semicolons and a byte order mark: with them a spreadsheet set to Turkish opens the file into columns and
 * with the right letters by itself.
 *
 * @param words  the headings and the name of the blank vote: `{ number, choice, votes, blank }`
 */
export function resultCsv(manifest, tally, words) {
  const rows = tally.map((votes, i) => {
    const candidate = manifest.candidates[i];
    return [candidate?.number ?? '', field(candidate?.name ?? words.blank), votes];
  });
  const lines = [[words.number, words.choice, words.votes].map(field), ...rows];
  return String.fromCharCode(0xfeff) + lines.map((line) => `${line.join(';')}\r\n`).join('');
}

/** The result with its signature (`Signed<ElectionResult>`), exactly as the services exchange it. */
export const resultJson = (signed) => `${JSON.stringify(signed, null, 2)}\n`;

/** `result-<beginning of the election's id>.<ending>`. */
export const resultName = (id, ending) => `result-${id.slice(0, 8)}.${ending}`;
