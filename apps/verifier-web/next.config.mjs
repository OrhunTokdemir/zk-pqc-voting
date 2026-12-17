// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The page is a folder of static files: no server code of its own. It asks only the Arweave gateway and the
// Ethereum node of its settings, never a service of the election.

import { resolve } from 'node:path';

/** @type {import('next').NextConfig} */
export default {
  output: 'export',
  // The npm workspace's root: the page uses the voter application's screen parts and the worker client.
  turbopack: { root: resolve(import.meta.dirname, '../..') },
  // `next dev` would write its own AGENTS.md into the repository.
  agentRules: false,
  experimental: { agentUpgrade: false },
  devIndicators: false,
};
