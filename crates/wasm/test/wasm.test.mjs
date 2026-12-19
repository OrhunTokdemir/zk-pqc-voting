// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The wasm build (`--target nodejs`) in Node: the voter's object with its encrypted record and both
// proofs, and the public checks through the worker's message handler. Built and run by `make wasm-test`,
// which also writes the fixture (answers of the test services under public test keys). The steps that go
// through the relay need a gateway: crates/wasm/tests/device.rs natively, and the browser tests.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { test } from 'node:test';
import { handle, operations } from '../js/handler.mjs';

const root = new URL('../../../target/wasm-pkg/', import.meta.url);
const wasm = createRequire(import.meta.url)(new URL('node/zk_pqc_voting_wasm.js', root).pathname);
const fx = JSON.parse(readFileSync(new URL('fixture.json', root), 'utf8'));
const hex = (h) => Uint8Array.from(Buffer.from(h, 'hex'));
const bytes = (text) => new TextEncoder().encode(text);

const PIN = '28461937';
const OTHER_PIN = 'mavi bir bisiklet';

const device = () => new wasm.Voter(fx.anchors.admin, fx.anchors.edevlet);
/** The fixture's voter, with the checked list of elections. */
function voter() {
  const v = device();
  v.restore(fx.phrase, false);
  assert.equal(v.acceptElections(200, bytes(fx.answers.elections)), 0);
  return v;
}
const view = (v) => JSON.parse(v.election(fx.election));
async function stored(v, pin = PIN) {
  v.protect(await wasm.pinKey(pin));
  return v.save();
}

test('no function takes or returns the secret', () => {
  // The module's whole surface. A new export must be added here on purpose.
  assert.deepEqual(
    Object.keys(wasm).filter((k) => !k.startsWith('__')).sort(),
    ['OpenedRecord', 'PinKey', 'RelayRequest', 'Voter', 'VoterImage', 'openRecord', 'pinKey', 'randomDelay',
      'verify_ballot', 'verify_permit', 'verify_receipt', 'version'],
  );
  for (const opaque of [wasm.OpenedRecord, wasm.PinKey]) {
    const own = Object.getOwnPropertyNames(opaque.prototype);
    assert.deepEqual(own.filter((k) => !k.startsWith('__')).sort(), ['constructor', 'free']);
  }
});

test('the recovery phrase is the secret, and mistakes are told apart', () => {
  const v = voter();
  assert.equal(v.phrase(), fx.phrase);
  assert.equal(v.fingerprint(), fx.fingerprint);
  const words = fx.phrase.split(' ');
  assert.ok(v.phraseWordIs(4, ` ${words[4].toUpperCase()} `));
  assert.ok(!v.phraseWordIs(4, words[5]) && !v.phraseWordIs(24, words[0]));
  const restore = (text) => () => device().restore(text, false);
  assert.throws(restore(words.slice(1).join(' ')), { message: 'phrase_length' });
  assert.throws(restore([...words.slice(1), 'elma'].join(' ')), { message: 'phrase_word' });
  // A second secret over an existing one must be asked for.
  assert.throws(() => v.generate(false), { message: 'secret_exists' });
  v.generate(true);
  assert.notEqual(v.phrase(), fx.phrase);
  const positions = wasm.Voter.phrasePositions(3);
  assert.equal(new Set(positions).size, 3);
  assert.ok(positions.every((p) => p < 24));
});

test('the stored record opens with the PIN only and holds nothing readable', async () => {
  const record = await stored(voter());
  // Neither the secret nor a word of the phrase, K's fingerprint or the election can be read from it.
  const text = Buffer.from(record);
  for (const value of [hex(fx.secret), hex(fx.election), bytes(fx.fingerprint), bytes(fx.phrase.split(' ')[0])]) {
    assert.equal(text.indexOf(value), -1);
  }
  const back = device();
  await assert.rejects(wasm.openRecord(record, '28461938'), { message: 'wrong_pin' });
  assert.throws(() => back.phrase(), { message: 'locked' });
  back.adopt(await wasm.openRecord(record, PIN));
  assert.ok(back.isUnlocked);
  assert.equal(back.phrase(), fx.phrase);

  // Two saves of one state differ (fresh nonce).
  assert.notDeepEqual(await back.save(), await back.save());
});

test('an altered record does not open: header, nonce, ciphertext, tag', async () => {
  const record = await stored(voter());
  const places = [0, 1, 6, 12, 22, 30, 40, Math.floor(record.length / 2), record.length - 1];
  for (const i of places) {
    const bad = Uint8Array.from(record);
    bad[i] ^= 1;
    // Byte 0 is the version, read before anything else: 3 becomes 2, a record of an older version, refused with
    // its own message. Every message ends the same way: nothing opens, and the 24 words restore the device.
    const refused = i === 0 ? /^Error: old_record$/ : /^Error: (wrong_pin|bad_record)$/;
    await assert.rejects(wasm.openRecord(bad, PIN), refused, `byte ${i}`);
  }
  for (const bad of [new Uint8Array(), record.slice(0, -1), new Uint8Array([...record, 0])]) {
    await assert.rejects(wasm.openRecord(bad, PIN), { message: 'bad_record' });
  }
});

test('PIN rules and a PIN change', async () => {
  for (const [pin, code] of [['1234567', 'pin_too_short'], ['12345678', 'pin_too_simple'], ['a'.repeat(257), 'pin_too_long']]) {
    await assert.rejects(wasm.pinKey(pin), { message: code });
  }
  const v = voter();
  assert.throws(() => v.save(), { message: 'locked' });
  await stored(v);
  const changed = await stored(v, OTHER_PIN);
  await assert.rejects(wasm.openRecord(changed, PIN), { message: 'wrong_pin' });
  await wasm.openRecord(changed, OTHER_PIN);
  // A key alone does not unlock a device without a secret.
  await assert.rejects(async () => device().protect(await wasm.pinKey(PIN)), { message: 'locked' });
});

test('both proofs from the checked trees; a waiting ballot admits no other vote', async () => {
  const v = voter();
  assert.throws(() => v.provePermit(fx.election), { message: 'wrong_step' });
  v.acceptEligibilityTree(fx.election, 200, bytes(fx.answers.eligibility));
  v.provePermit(fx.election);
  assert.equal(view(v).commitment.step, 'proved');
  v.acceptVotingTree(fx.election, 200, bytes(fx.answers.voting_tree));
  assert.throws(() => v.proveBallot(fx.election, fx.statement.choices), { message: 'invalid_vote' });
  v.proveBallot(fx.election, 1);
  assert.deepEqual(view(v).ballot, { step: 'cast', vote: 1 });
  assert.throws(() => v.proveBallot(fx.election, 0), { message: 'wrong_step' });

  // Nothing can be sent before the gateway's keys are checked; then every request is one fixed size and
  // shows none of its content.
  assert.throws(() => v.ballotRequest(fx.election), { message: 'no_ohttp_keys' });
  v.acceptOhttpKeys(200, bytes(fx.answers.ohttp_keys));
  const sizes = new Set();
  for (const request of [v.permitRequest(fx.election), v.ballotRequest(fx.election), v.ballotStatusRequest(fx.election)]) {
    const body = Buffer.from(request.body);
    sizes.add(body.length);
    for (const value of [fx.statement.nullifier, fx.statement.commitment, fx.election]) {
      assert.equal(body.indexOf(value), -1);
      assert.equal(body.indexOf(hex(value)), -1);
    }
    assert.throws(() => request.open(new Uint8Array(100)), { message: 'ohttp_failed' });
  }
  assert.equal(sizes.size, 1);

  // The waiting ballot is in the stored record.
  const back = device();
  back.adopt(await wasm.openRecord(await stored(v), PIN));
  back.acceptElections(200, bytes(fx.answers.elections));
  assert.deepEqual(view(back).ballot, { step: 'cast', vote: 1 });
});

test('only the picture whose digest the manifest signs comes out', () => {
  const v = voter();
  const candidates = view(v).candidates;
  assert.deepEqual(candidates.map((c) => c.image), [true, false]);
  const shown = v.acceptImages(fx.election, 200, bytes(fx.answers.images));
  assert.equal(shown.length, 1);
  const { images: [sent] } = JSON.parse(fx.answers.images);
  assert.deepEqual([shown[0].vote, shown[0].mediaType], [0, 'image/jpeg']);
  assert.deepEqual(Buffer.from(shown[0].data), Buffer.from(sent.data, 'base64'));
  shown[0].free();

  // One changed byte, or the same picture for the candidate without one.
  const data = Buffer.from(sent.data, 'base64');
  data[data.length >> 1] ^= 1;
  for (const image of [{ ...sent, data: data.toString('base64') }, { ...sent, number: 2 }]) {
    assert.deepEqual(v.acceptImages(fx.election, 200, bytes(JSON.stringify({ v: 1, images: [image] }))), []);
  }
  assert.throws(() => v.acceptImages(fx.election, 200, bytes('[]')), { message: 'malformed_answer' });
});

test('a device with other built-in keys believes none of the answers', () => {
  const other = new wasm.Voter(fx.rogue_key, fx.anchors.edevlet);
  assert.equal(other.acceptElections(200, bytes(fx.answers.elections)), 1);
  assert.equal(other.elections(), '[]');
  assert.throws(() => other.acceptOhttpKeys(200, bytes(fx.answers.ohttp_keys)), { message: 'untrusted_ohttp_keys' });
  // e-Devlet's key in the manifest is not the built-in one.
  assert.equal(new wasm.Voter(fx.anchors.admin, fx.rogue_key).acceptElections(200, bytes(fx.answers.elections)), 1);
  assert.throws(() => new wasm.Voter(fx.anchors.admin, fx.anchors.admin), { message: 'bad_anchor' });
});

test('a random wait is within its bounds', () => {
  for (let i = 0; i < 200; i++) assert.ok(wasm.randomDelay(50) <= 50);
  assert.equal(wasm.randomDelay(0), 0);
});

// --- Public checks, through the message handler -----------------------------------------------------------

let nextId = 0;
function call(op, args) {
  const reply = handle(wasm, { id: nextId++, op, args });
  if (!reply.ok) throw new Error(reply.error);
  return reply.result;
}
const s = fx.statement;
const permit = {
  proof: hex(s.permit_proof),
  eligibilityRoot: hex(s.eligibility_root),
  electionId: hex(fx.election),
  commitment: hex(s.commitment),
  depth: s.depth,
};
const ballot = {
  proof: hex(s.ballot_proof),
  votingRoot: hex(s.voting_root),
  electionId: hex(fx.election),
  nullifier: hex(s.nullifier),
  vote: s.vote,
  depth: s.depth,
  choices: s.choices,
};
/** A copy of `b` with one bit of byte `i` flipped. */
function flipped(b, i) {
  const out = Uint8Array.from(b);
  out[i] ^= 1;
  return out;
}

test('a native permit proof verifies; a wrong statement does not', () => {
  assert.equal(call('verifyPermit', permit), true);
  for (const wrong of [
    { commitment: permit.eligibilityRoot },
    { eligibilityRoot: ballot.votingRoot },
    { depth: s.depth + 1 },
    { proof: flipped(permit.proof, permit.proof.length >> 1) },
  ]) {
    assert.throws(() => call('verifyPermit', { ...permit, ...wrong }));
  }
});

test('a native ballot proof verifies; a wrong statement or an altered proof does not', () => {
  assert.equal(call('verifyBallot', ballot), true);
  for (const wrong of [
    { vote: 0 },
    { vote: 1 },
    { vote: s.choices },
    { votingRoot: permit.eligibilityRoot },
    { electionId: flipped(ballot.electionId, 0) },
    { nullifier: flipped(ballot.nullifier, 3) },
    { proof: flipped(ballot.proof, ballot.proof.length >> 1) },
  ]) {
    assert.throws(() => call('verifyBallot', { ...ballot, ...wrong }));
  }
  assert.throws(() => call('verifyBallot', { ...ballot, proof: new Uint8Array(600 * 1024) }), /too large/);
});

test('the handler never throws and has no operation with a secret', () => {
  assert.deepEqual(operations, ['version', 'verifyPermit', 'verifyBallot', 'verifyReceipt']);
  assert.match(call('version'), /^\d+\.\d+\.\d+/);
  for (const op of ['nope', 'constructor', undefined]) {
    assert.deepEqual(handle(wasm, { id: 1, op }), { id: 1, ok: false, error: `unknown operation: ${op}` });
  }
  assert.equal(handle(wasm, { id: 2, op: 'verifyBallot', args: {} }).ok, false);
});
