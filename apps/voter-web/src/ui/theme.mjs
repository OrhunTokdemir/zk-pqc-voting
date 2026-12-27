// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Light or dark. A page follows the device until the reader presses the switch in the top bar (top.jsx). From then on
// the root element carries `data-theme`, and globals.css turns that into the `color-scheme` by which every
// `light-dark()` colour is chosen. The demo and the setup page, which have no build, do the same in their theme.js.

/** Where the choice is kept, `light` or `dark`. Nothing is kept while the page follows the device. */
const STORAGE_KEY = 'theme';

/**
 * The script in the <head> of every page: it applies the kept choice before anything is drawn, so that a page never
 * flashes in the other theme first. The Content-Security-Policy allows it by its digest (scripts/headers.mjs).
 * Storage may be switched off; then the page follows the device.
 */
export const EARLY = `try{const t=localStorage.getItem('${STORAGE_KEY}');if(t==='light'||t==='dark')document.documentElement.dataset.theme=t}catch{}`;

const device = () => matchMedia('(prefers-color-scheme: dark)');

/** Whether the page is dark now. */
export const isDark = () => (document.documentElement.dataset.theme ?? (device().matches ? 'dark' : 'light')) === 'dark';

/** Makes the page dark or light. Back at the device's own theme, the choice is forgotten and the page follows again. */
export function setDark(dark) {
  const theme = dark ? 'dark' : 'light';
  const own = dark !== device().matches;
  if (own) document.documentElement.dataset.theme = theme;
  else delete document.documentElement.dataset.theme;
  try {
    if (own) localStorage.setItem(STORAGE_KEY, theme);
    else localStorage.removeItem(STORAGE_KEY);
  } catch {
    // Kept until the page is closed.
  }
}

/** Calls `changed` whenever the device changes its theme, for example in the evening. Returns the way to stop it. */
export function onDeviceChange(changed) {
  const query = device();
  query.addEventListener('change', changed);
  return () => query.removeEventListener('change', changed);
}
