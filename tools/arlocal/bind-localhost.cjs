// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Preloaded with `node --require` when ArLocal runs. ArLocal calls `app.listen(port)` without a host, which
// listens on every interface; it has no option for this. This shim makes any listen() call that gives a
// port but no host bind to 127.0.0.1 instead, so the fake Arweave node is reachable from this machine only.

'use strict';

const net = require('node:net');

const HOST = '127.0.0.1';
const original = net.Server.prototype.listen;

net.Server.prototype.listen = function listen(...args) {
  const [first] = args;
  if (typeof first === 'number' || (typeof first === 'string' && /^[0-9]+$/.test(first))) {
    if (typeof args[1] !== 'string') args.splice(1, 0, HOST);
  } else if (first !== null && typeof first === 'object' && !('path' in first) && first.host === undefined) {
    args[0] = { ...first, host: HOST };
  }
  return original.apply(this, args);
};
