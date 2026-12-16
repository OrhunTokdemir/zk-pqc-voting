// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The panel is a folder of static files. `admin-cli panel` serves it on the administration's own computer;
// nothing of it runs on a server.

import { resolve } from 'node:path';

/** @type {import('next').NextConfig} */
export default {
  output: 'export',
  // The npm workspace's root: the panel uses the voter application's shared screen parts.
  turbopack: { root: resolve(import.meta.dirname, '../..') },
  // `next dev` would write its own AGENTS.md into the repository.
  agentRules: false,
  experimental: { agentUpgrade: false },
  devIndicators: false,
};
