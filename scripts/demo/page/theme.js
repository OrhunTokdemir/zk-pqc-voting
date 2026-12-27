// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Light or dark, for the two pages that are served without a build: the demo and the setup page have the same copy of
// this file (scripts/test/ui-colors.test.mjs). The other pages do the same in apps/voter-web/src/ui/theme.mjs.
//
// The page follows the device until the switch (`#theme`) is pressed; then the root element carries `data-theme` and
// the stylesheet goes by it. It is no module and stands in the <head>, so a kept choice applies before anything is
// drawn. Storage may be switched off; then a choice lasts until the page is closed.
(() => {
  const root = document.documentElement;
  const device = matchMedia('(prefers-color-scheme: dark)');
  const isDark = () => (root.dataset.theme ?? (device.matches ? 'dark' : 'light')) === 'dark';
  try {
    const kept = localStorage.getItem('theme');
    if (kept === 'light' || kept === 'dark') root.dataset.theme = kept;
  } catch {
    // Follows the device.
  }
  document.addEventListener('DOMContentLoaded', () => {
    const button = document.getElementById('theme');
    const show = () => button.setAttribute('aria-checked', isDark());
    button.addEventListener('click', () => {
      const dark = !isDark();
      // Back at the device's own theme, the choice is forgotten and the page follows the device again.
      const own = dark !== device.matches;
      if (own) root.dataset.theme = dark ? 'dark' : 'light';
      else delete root.dataset.theme;
      try {
        if (own) localStorage.setItem('theme', root.dataset.theme);
        else localStorage.removeItem('theme');
      } catch {
        // Kept until the page is closed.
      }
      show();
    });
    device.addEventListener('change', show);
    show();
  });
})();
