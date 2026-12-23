#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// make setup-ui: the local setup page for secrets (task.md Faz 13). Listens on 127.0.0.1 only (SETUP_UI_PORT),
// prints a one-use link to open in the browser; Enter prints a new link (the old one stops working); Ctrl+C or
// the page's "Close" button ends it. It writes .env and secrets/ of the repository it runs in (or --root).
//
// Usage: node apps/setup-ui/src/main.mjs [--root <dir>] [--port <n>]

import { createInterface } from 'node:readline';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { EnvFileError, layer, loadConfig } from '../../../scripts/lib/envfile.mjs';
import { createSetupServer, LINK_MS } from './server.mjs';

function arg(args, name) {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
}

export async function main(args, { env = process.env, out = console.log } = {}) {
  const root = resolve(arg(args, '--root') ?? resolve(dirname(fileURLToPath(import.meta.url)), '../../..'));
  // Only the plain .env layer is written; there is nothing to set up in the others.
  if (!layer(env).writable) throw new EnvFileError('setup-ui: not under CI, the end-to-end or a demo layer');
  const port = Number(arg(args, '--port') ?? loadConfig({ root, env }).values.get('SETUP_UI_PORT') ?? 8790);
  if (!Number.isInteger(port) || port < 0 || port > 65535) throw new EnvFileError('SETUP_UI_PORT: not a port');

  const ui = createSetupServer({ root, env, port });
  const { link } = await ui.listen();
  const minutes = LINK_MS / 60_000;
  out(`Setup UI (this computer only). Open this link in your browser; it works once, for ${minutes} minutes:\n\n  ${link}\n`);
  out('Enter: a new link · Ctrl+C: stop. Kurulum arayüzü: bağlantıyı tarayıcıda açın; Enter yeni bağlantı verir.');
  if (process.stdin.isTTY) {
    const rl = createInterface({ input: process.stdin });
    rl.on('line', () => out(`\n  ${ui.newLink()}\n`));
    ui.server.on('close', () => rl.close());
  }
  process.once('SIGINT', () => ui.close().then(() => process.exit(0)));
  return ui;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch((e) => {
    console.error(`setup-ui: ${e instanceof EnvFileError ? e.message : e?.code === 'EADDRINUSE' ? 'the port is in use (SETUP_UI_PORT)' : 'could not start'}`);
    process.exit(1);
  });
}
