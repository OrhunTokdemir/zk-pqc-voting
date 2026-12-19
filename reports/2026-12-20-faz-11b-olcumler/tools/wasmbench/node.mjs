// SPDX-License-Identifier: MIT OR Apache-2.0
// Measurement only (phase 11b, PR 5): the harness in Node. node node.mjs <module.wasm> <runs> <build name>
import { readFileSync } from 'node:fs';
import { measure } from './bench.mjs';

const [path, runsArg, build] = process.argv.slice(2);
const module = await WebAssembly.compile(readFileSync(path));
for (const r of await measure(module, Number(runsArg ?? 11))) {
  console.log(JSON.stringify({ runtime: `node ${process.version}`, build, ...r }));
}
