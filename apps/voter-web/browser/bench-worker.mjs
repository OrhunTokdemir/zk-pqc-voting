// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Times the voter's heavy steps inside a Web Worker, where the application runs them: both proofs and the
// PIN's Argon2id. Message in: { module, fixture, runs } (URLs); out: { step: [ms, ...] } or { error }.

const bytes = (text) => new TextEncoder().encode(text);

self.onmessage = async ({ data }) => {
  try {
    const wasm = await import(data.module);
    const started = performance.now();
    await wasm.default();
    const times = { load: [performance.now() - started] };
    const fx = await (await fetch(data.fixture)).json();
    const timed = async (name, run) => {
      const start = performance.now();
      await run();
      (times[name] ??= []).push(performance.now() - start);
    };
    for (let i = 0; i < data.runs; i++) {
      // A new device each time: one device proves each step once.
      const voter = new wasm.Voter(fx.anchors.admin, fx.anchors.edevlet);
      voter.restore(fx.phrase, false);
      voter.acceptElections(200, bytes(fx.answers.elections));
      voter.acceptEligibilityTree(fx.election, 200, bytes(fx.answers.eligibility));
      voter.acceptVotingTree(fx.election, 200, bytes(fx.answers.voting_tree));
      await timed('permit_prove', () => voter.provePermit(fx.election));
      await timed('ballot_prove', () => voter.proveBallot(fx.election, 1));
      await timed('argon2id', () => wasm.pinKey('28461937'));
      voter.free();
    }
    self.postMessage({ times });
  } catch (e) {
    self.postMessage({ error: String(e) });
  }
};
