// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The request rules of the voter application (docs/decisions.md, "Faz 9"): where each request goes, with
// what headers, and that a request naming the voter's values has no way past the relay.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { MAX_DELAY_MS, parseConfig } from '../src/core/config.mjs';
import { createNet } from '../src/core/net.mjs';

const services = {
  edevlet: 'http://127.0.0.1:8081',
  edevletAnon: 'http://127.0.0.1:8084',
  voting: 'http://127.0.0.1:8080',
  relay: 'http://127.0.0.1:8082',
};
const raw = { v: 1, environment: 'production', adminKey: 'QQ==', edevletKey: 'Qg==', services };

/** A `fetch` that records its calls and answers `response`. */
function recorder(response = () => new Response('{}')) {
  const calls = [];
  const fetchImpl = async (url, options) => {
    calls.push({ url, ...options });
    return response();
  };
  return { calls, net: createNet(services, fetchImpl) };
}

test('each request goes to its own service, without credentials, referrer, cache or redirects', async () => {
  const { calls, net } = recorder();
  const body = new Uint8Array([1, 2, 3]);
  await net.register(body);
  await net.registrationStatus(body);
  await net.elections();
  await net.eligibilityTree('ab01');
  await net.votingTree('ab01');
  await net.images('ab01');
  await net.result('ab01');
  await net.publication('ab01');
  await net.ohttpKeys();
  await net.relay(body);
  assert.deepEqual(calls.map((c) => `${c.method} ${c.url}`), [
    'POST http://127.0.0.1:8081/v1/registration',
    'POST http://127.0.0.1:8081/v1/registration/status',
    'GET http://127.0.0.1:8080/v1/elections',
    'GET http://127.0.0.1:8084/v1/elections/ab01/eligibility',
    'GET http://127.0.0.1:8080/v1/elections/ab01/voting-tree',
    'GET http://127.0.0.1:8080/v1/elections/ab01/images',
    'GET http://127.0.0.1:8080/v1/elections/ab01/result',
    'GET http://127.0.0.1:8080/v1/elections/ab01/publication',
    'GET http://127.0.0.1:8082/v1/ohttp-keys',
    'POST http://127.0.0.1:8082/v1/ohttp',
  ]);
  for (const c of calls) {
    assert.equal(c.credentials, 'omit');
    assert.equal(c.referrerPolicy, 'no-referrer');
    assert.equal(c.redirect, 'error');
    assert.equal(c.cache, 'no-store');
    // The only header is the body's type, and only where there is a body.
    assert.deepEqual(Object.keys(c.headers ?? {}), c.method === 'POST' ? ['content-type'] : []);
  }
  assert.equal(calls.at(-1).headers['content-type'], 'message/ohttp-req');
});

test('there is no function that sends a permit request, a commitment or a ballot to a service', () => {
  const { net } = recorder();
  assert.deepEqual(Object.keys(net).sort(), [
    'elections', 'eligibilityTree', 'images', 'ohttpKeys', 'publication', 'register', 'registrationStatus',
    'relay', 'result', 'votingTree',
  ]);
  assert.ok(Object.isFrozen(net));
});

test('an election id cannot change the path', async () => {
  const { calls, net } = recorder();
  await net.votingTree('../../v1/admin?x=');
  assert.equal(new URL(calls[0].url).pathname, '/v1/elections/..%2F..%2Fv1%2Fadmin%3Fx%3D/voting-tree');
});

test('status, body and retry-after come back; any network error is one code', async () => {
  const busy = () => new Response('busy', { status: 503, headers: { 'retry-after': '7' } });
  const answer = await recorder(busy).net.elections();
  assert.equal(answer.status, 503);
  assert.equal(answer.retryAfter, 7);
  assert.equal(new TextDecoder().decode(answer.body), 'busy');
  assert.equal((await recorder().net.elections()).retryAfter, null);
  const offline = createNet(services, async () => {
    throw new TypeError('connection to 127.0.0.1 refused');
  });
  await assert.rejects(offline.elections(), { message: 'network_failed' });
});

test('the built-in settings are checked', () => {
  assert.deepEqual(parseConfig(raw), {
    adminKey: 'QQ==', edevletKey: 'Qg==', services, maxDelayMs: MAX_DELAY_MS, verifier: null,
  });
  const bad = (change) =>
    assert.throws(() => parseConfig({ ...raw, ...change }), { message: 'bad_config' }, JSON.stringify(change));
  bad({ v: 2 });
  bad({ adminKey: '' });
  bad({ edevletKey: undefined });
  bad({ extra: 1 });
  bad({ verifier: 'https://verifier.example/verify' });
  bad({ verifier: 'http://verifier.example' });
  for (const relay of [undefined, 'relay.example', 'http://relay.example', 'https://relay.example/path',
    'https://user@relay.example', 'ftp://127.0.0.1']) {
    bad({ services: { ...services, relay } });
  }
  assert.throws(() => parseConfig(null), { message: 'bad_config' });
  const tls = parseConfig({ ...raw, services: { ...services, relay: 'https://relay.example' } });
  assert.equal(tls.services.relay, 'https://relay.example');
  assert.equal(parseConfig({ ...raw, verifier: 'https://verifier.example' }).verifier, 'https://verifier.example');
});

test('only a development build shortens the random wait', () => {
  assert.throws(() => parseConfig({ ...raw, maxDelayMs: 0 }), { message: 'bad_config' });
  const dev = { ...raw, environment: 'dev' };
  assert.equal(parseConfig({ ...dev, maxDelayMs: 0 }).maxDelayMs, 0);
  assert.equal(parseConfig(dev).maxDelayMs, MAX_DELAY_MS);
  for (const maxDelayMs of [-1, 1.5, MAX_DELAY_MS + 1, '0', null]) {
    assert.throws(() => parseConfig({ ...dev, maxDelayMs }), { message: 'bad_config' });
  }
});
