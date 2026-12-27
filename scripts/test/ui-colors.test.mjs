// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The look of the five pages (voter app, panel, verifier, demo page, setup page). It only reads the stylesheets:
// no browser or build is needed, so it runs in CI's node job.
//
// - The pages without a shared build repeat the colour block and the theme switch; the copies must stay equal.
// - Every colour pair that carries text has a contrast of at least 4.5 : 1 in both themes (WCAG 2.2, 1.4.3), and
//   the edges of fields and the marks have at least 3 : 1 (1.4.11).
// - A colour is written only in that block, so the check above covers what the pages really use.
// - No stylesheet loads anything: no font, picture or other sheet, from this site or another.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { ROOT } from './helpers.mjs';

const SHARED = 'apps/voter-web/app/globals.css';
/** Served as they are, so each has its own copy of the colour block. */
const COPIES = ['scripts/demo/page/page.css', 'apps/setup-ui/public/app.css'];
/** These import SHARED and add their own parts. */
const PARTS = ['apps/admin-web/app/panel.css', 'apps/verifier-web/app/verifier.css'];

/** The stylesheet without its comments. */
const read = (path) => readFileSync(join(ROOT, path), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
/** The one `:root { … }` block of `css`. */
function rootBlock(path) {
  const blocks = read(path).match(/:root\s*\{[^}]*\}/g) ?? [];
  assert.equal(blocks.length, 1, `${path}: expected one :root block`);
  return blocks[0];
}
/** `{ name: [light, dark] }` of a colour block. A line that is not understood is an error. */
function colours(block) {
  const out = {};
  for (const line of block.slice(block.indexOf('{') + 1, -1).split(';').map((l) => l.trim()).filter(Boolean)) {
    if (line === 'color-scheme: light dark') continue;
    const m = line.match(/^--([a-z-]+):\s*light-dark\((#[0-9a-f]{6}), (#[0-9a-f]{6})\)$/);
    assert.ok(m, `not a colour of both themes: ${line}`);
    out[m[1]] = [m[2], m[3]];
  }
  return out;
}

/** WCAG's relative luminance and contrast ratio. */
function luminance(hex) {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(a, b) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** [foreground, backgrounds, smallest ratio] */
const PAIRS = [
  ['text', ['bg', 'panel', 'tint', 'danger-bg', 'warning-bg', 'success-bg'], 4.5],
  ['muted', ['bg', 'panel', 'danger-bg', 'warning-bg'], 4.5],
  ['link', ['bg', 'panel', 'tint', 'warning-bg'], 4.5],
  ['on-accent', ['accent'], 4.5],
  ['on-banner', ['banner'], 4.5],
  ['on-warning', ['warning'], 4.5],
  ['danger', ['bg', 'panel', 'danger-bg'], 4.5],
  ['success', ['bg', 'panel', 'success-bg'], 4.5],
  ['edge', ['bg', 'panel'], 3],
];

test('the contrast function gives the known values', () => {
  assert.equal(contrast('#000000', '#ffffff'), 21);
  assert.equal(contrast('#ffffff', '#ffffff'), 1);
  assert.equal(contrast('#777777', '#ffffff').toFixed(2), '4.48');
});

test('the three colour blocks are equal', () => {
  for (const path of COPIES) assert.deepEqual(colours(rootBlock(path)), colours(rootBlock(SHARED)), path);
});

test('every page can be made light or dark against the device', () => {
  for (const path of [SHARED, ...COPIES])
    for (const theme of ['light', 'dark']) assert.ok(read(path).includes(`:root[data-theme='${theme}'] { color-scheme: ${theme}; }`), `${path}: ${theme}`);
  const [demo, setup] = ['scripts/demo/page/theme.js', 'apps/setup-ui/public/theme.js'].map((path) => readFileSync(join(ROOT, path), 'utf8'));
  assert.equal(demo, setup);
});

test('every pair that carries text has enough contrast in both themes', () => {
  const c = colours(rootBlock(SHARED));
  for (const [front, backs, least] of PAIRS)
    for (const back of backs)
      for (const [i, theme] of ['light', 'dark'].entries()) {
        const ratio = contrast(c[front][i], c[back][i]);
        assert.ok(ratio >= least, `${front} on ${back}, ${theme}: ${ratio.toFixed(2)} < ${least}`);
      }
});

test('colours are written only in the colour block', () => {
  // The demo page's own banner has one fixed colour in both themes, so that it is never taken for a real page.
  const banner = '#5e5190';
  // The panel's only other colour is the shade behind an open dialog, which carries no text.
  const allowed = { 'scripts/demo/page/page.css': [banner, '#ffffff'], 'apps/admin-web/app/panel.css': ['rgb('] };
  assert.ok(contrast('#ffffff', banner) >= 4.5);
  for (const path of [SHARED, ...COPIES, ...PARTS]) {
    const rest = read(path).replace(/:root\s*\{[^}]*\}/, '');
    const found = rest.match(/#[0-9a-f]{3,8}\b(?=[^{}]*[;}])|\b(?:rgb|hsl|oklch|lab)a?\(/gi) ?? [];
    assert.deepEqual(found.filter((x) => !(allowed[path] ?? []).includes(x)), [], path);
  }
});

test('no stylesheet loads anything', () => {
  for (const path of [SHARED, ...COPIES, ...PARTS]) assert.doesNotMatch(read(path), /url\(|@import|@font-face|image-set\(/i, path);
});
