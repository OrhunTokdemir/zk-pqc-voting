// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The application is a folder of static files: no server code of its own, so nothing on our side sees what
// the voter does in it.

import { resolve } from 'node:path';

/** @type {import('next').NextConfig} */
export default {
  output: 'export',
  // The npm workspace's root: the page imports the worker's client from crates/wasm/js.
  turbopack: { root: resolve(import.meta.dirname, '../..') },
  // `next dev` would write its own AGENTS.md into the repository.
  agentRules: false,
  experimental: { agentUpgrade: false },
  devIndicators: false,
};
