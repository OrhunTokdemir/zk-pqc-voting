// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The theme switch, checked the same way on all five pages: the voter application, the panel, the verifier, the demo
// and the setup page. The colours are read from the page as drawn, not from the stylesheet.

import assert from 'node:assert/strict';

/** `--bg` of the shared colours, light and dark, as a browser reports it. */
const LIGHT = 'rgb(246, 245, 250)';
const DARK = 'rgb(30, 26, 43)';

/** `page` shows any screen, with nothing chosen yet; `name` is the switch's label in the page's language. */
export async function checkThemeSwitch(page, name) {
  const theme = page.getByRole('switch', { name, exact: true });
  /** The switch stands at `on`, the page has the background `colour`, and `kept` is what the browser remembers. */
  const shows = async (on, colour, kept) => {
    await page.getByRole('switch', { name, exact: true, checked: on }).waitFor();
    const seen = await page.evaluate(() => [getComputedStyle(document.body).backgroundColor, localStorage.getItem('theme')]);
    assert.deepEqual(seen, [colour, kept]);
  };
  // What the root element says when the document is read but no module has run yet: a choice that comes later would
  // let the page flash in the other theme.
  await page.addInitScript(() => {
    document.addEventListener('readystatechange', () => {
      if (document.readyState === 'interactive') window.themeAtFirst = document.documentElement.dataset.theme ?? null;
    });
  });

  // Without a choice the page goes with the device, also when the device changes while the page is open.
  await page.emulateMedia({ colorScheme: 'light' });
  await shows(false, LIGHT, null);
  await page.emulateMedia({ colorScheme: 'dark' });
  await shows(true, DARK, null);

  // A choice holds against the device, and after the page is loaded again.
  await page.emulateMedia({ colorScheme: 'light' });
  await theme.click();
  await shows(true, DARK, 'dark');
  await page.reload();
  await shows(true, DARK, 'dark');
  assert.equal(await page.evaluate(() => window.themeAtFirst), 'dark');
  await page.emulateMedia({ colorScheme: 'dark' });
  await theme.click();
  await shows(false, LIGHT, 'light');

  // Back at the device's theme, nothing is kept.
  await theme.click();
  await shows(true, DARK, null);
  await page.emulateMedia({ colorScheme: null });
}
