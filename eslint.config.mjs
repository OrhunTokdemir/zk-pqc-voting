// SPDX-License-Identifier: MIT OR Apache-2.0
//
// ESLint flat config for the repo scripts, the Node services (services/arweave-writer) and the plain
// JavaScript of the web apps.

import js from '@eslint/js';
import globals from 'globals';

export default [
  {
    ignores: ['**/node_modules/**', 'target/**', 'data/**', 'secrets/**', 'apps/*/public/**', '!apps/setup-ui/public/**', 'apps/*/.next/**', 'apps/*/out/**', 'services/*/target/**'],
  },
  js.configs.recommended,
  {
    files: ['**/*.mjs', '**/*.js', '**/*.jsx'],
    languageOptions: {
      ecmaVersion: 2025,
      sourceType: 'module',
      parserOptions: { ecmaFeatures: { jsx: true } },
      globals: { ...globals.node },
    },
    rules: {
      'no-unused-vars': ['error', { argsIgnorePattern: '^_' }],
      eqeqeq: ['error', 'always'],
      'no-console': 'off',
    },
  },
  {
    // The web applications run in a browser: no Node globals, so that using one is an error.
    // The setup page's scripts are hand-written (not built), so they are linted where they are served from.
    files: ['apps/{voter,admin,verifier}-web/src/**/*.{mjs,jsx}', 'scripts/demo/page/*.{js,mjs}', 'apps/setup-ui/public/*.js'],
    languageOptions: { globals: { ...globals.browser, ...Object.fromEntries(Object.keys(globals.node).filter((k) => !(k in globals.browser)).map((k) => [k, 'off'])) } },
  },
  {
    // Functions given to `page.evaluate` run in the browser, the rest of these files in Node.
    files: ['apps/{voter,admin,verifier}-web/browser/**/*.mjs', 'apps/setup-ui/browser/**/*.mjs'],
    languageOptions: { globals: { ...globals.browser, ...globals.node } },
  },
  {
    files: ['**/*.cjs'],
    languageOptions: { sourceType: 'commonjs' },
  },
];
