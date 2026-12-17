// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The voter's steps in order: what is fetched, proved, stored and sent, and what happens when a service
// does not answer. All checks and all cryptography are in the wasm core (`voter`); this file only carries
// bytes between it, the network and the storage, so a mistake here can stop a voter but not make the
// device believe a forged answer.
//
// - Every change is stored (encrypted) *before* the request it belongs to is sent. A page closed at any
//   moment goes on where it stopped, with the same request: the services answer a repeated commitment or
//   ballot like the first one.
// - A random wait comes before each request that names the voter's values and before each tree download, so
//   that one device's requests cannot be joined by their timing.

import { afterWrongPin, NO_ATTEMPTS, waitLeft } from './attempts.mjs';
import { codeOf, failure } from './errors.mjs';

/** Tries of one relay request: the relay may be busy, over its limit, or briefly unreachable. */
const MAX_TRIES = 6;
/** Wait before try n + 1 if the relay names none: 2, 4, 8, 16, 32 s. */
const BACKOFF_MS = 2_000;
/** Longest wait the relay may ask for. */
const MAX_RETRY_AFTER_S = 120;
/** How long a step waits for a decision before it leaves the rest to the next visit. */
const DECISION_MS = 5 * 60_000;
/** Pause between two status queries, on top of the random wait. */
const POLL_MS = 2_000;

/** Runs `check` and turns the error `code` into `undefined`; other errors go on. */
function unless(code, check) {
  try {
    return check();
  } catch (e) {
    if (codeOf(e) === code) return undefined;
    throw e;
  }
}

/**
 * @param core        the wasm module: `openRecord`, `pinKey`, `randomDelay`, `Voter`
 * @param voter       its `Voter` (crates/wasm/src/voter.rs)
 * @param net         createNet(...)
 * @param store       openStore()
 * @param maxDelayMs  longest random wait
 * @param verifier    origin of the verifier's site, or null
 * @param onProgress  called with `{ election, step }` as a longer operation moves on
 */
export function createFlow({
  core,
  voter,
  net,
  store,
  maxDelayMs,
  verifier = null,
  onProgress = () => {},
  now = () => Date.now(),
  sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
}) {
  // One save at a time, each with the state of its own turn: an older record never replaces a newer one.
  let saving = Promise.resolve();
  function save() {
    const next = saving.then(async () => store.saveRecord(await voter.save()));
    saving = next.catch(() => {});
    return next;
  }
  // One longer operation per election: a second click must not prove or send a second time.
  const busy = new Set();
  async function alone(id, run) {
    if (busy.has(id)) throw failure('operation_running');
    busy.add(id);
    try {
      return await run();
    } finally {
      busy.delete(id);
    }
  }
  const view = (id) => JSON.parse(voter.election(id));
  const pause = () => sleep(core.randomDelay(maxDelayMs));

  async function fetchOhttpKeys() {
    const { status, body } = await net.ohttpKeys();
    voter.acceptOhttpKeys(status, body);
  }

  /**
   * Sends the request `make()` builds through the relay and returns it with its decrypted answer inside.
   * Each try is a new encryption. A 400 means the gateway could not decrypt the request: its key changed,
   * so the signed keys are fetched and checked again, once.
   */
  async function anonymous(make) {
    await pause();
    let refreshed = false;
    for (let tries = 1; ; tries++) {
      let wait = BACKOFF_MS * 2 ** (tries - 1);
      let problem = 'relay_unavailable';
      try {
        if (!voter.hasOhttpKeys) await fetchOhttpKeys();
        const request = make();
        const { status, body, retryAfter } = await net.relay(request.body);
        if (status === 200) {
          const inner = request.open(body);
          // The service itself is busy or over a limit: the same request again, later.
          if (inner !== 429 && inner !== 503) return request;
          throw failure(inner === 429 ? 'server_rate_limited' : 'server_unavailable');
        }
        if (status === 400) {
          if (refreshed) throw failure('relay_refused');
          refreshed = true;
          await fetchOhttpKeys();
          continue;
        }
        if (status !== 429 && status < 500) throw failure('relay_refused');
        if (status === 429) problem = 'server_rate_limited';
        if (retryAfter !== null) wait = Math.min(retryAfter, MAX_RETRY_AFTER_S) * 1000;
      } catch (e) {
        // Only what may pass by itself is tried again; a failed check never is.
        if (!['network_failed', 'server_unavailable', 'server_rate_limited'].includes(codeOf(e))) throw e;
        problem = codeOf(e);
      }
      if (tries >= MAX_TRIES) throw failure(problem);
      await sleep(wait + core.randomDelay(1_000));
    }
  }

  /** Asks with `status()` until the answer `decided(request)` is a decision, for at most DECISION_MS. */
  async function poll(status, decided) {
    const end = now() + DECISION_MS;
    while (now() < end) {
      await sleep(POLL_MS);
      const request = await anonymous(status);
      // "Not found" right after sending: the server is still writing it down.
      if (unless('server_not_found', () => decided(request)) === true) return true;
    }
    return false;
  }

  /** Sends C_e or a ballot and waits for the decision. `resumed`: it may have been sent before. */
  async function submit({ send, status, decided, resumed }) {
    if (resumed) {
      const asked = await anonymous(status);
      const known = unless('server_not_found', () => decided(asked));
      if (known === true) return;
      if (known === false) {
        await poll(status, decided);
        return;
      }
    }
    const sent = await anonymous(send);
    // "Conflict": a ballot with this N_e counted already; its status answer brings the receipt.
    if (unless('server_conflict', () => decided(sent)) === true) return;
    await poll(status, decided);
  }

  /** Decrypts the stored record with `pin`, counting wrong PINs and refusing while a wait is on. */
  async function openWith(pin) {
    const record = await store.record();
    if (record === null) throw failure('no_record');
    const attempts = await store.attempts();
    if (waitLeft(attempts, now()) > 0) throw failure('pin_wait');
    // The try is counted before it is made: closing the page during Argon2id does not undo it.
    await store.saveAttempts(afterWrongPin(attempts, now()));
    try {
      const opened = await core.openRecord(record, pin);
      await store.saveAttempts(NO_ATTEMPTS);
      return opened;
    } catch (e) {
      if (codeOf(e) !== 'wrong_pin') await store.saveAttempts(attempts);
      throw e;
    }
  }

  async function sendBallot(id, resumed) {
    if (view(id).ballot.step !== 'cast') throw failure('wrong_step');
    onProgress({ election: id, step: 'ballot' });
    await submit({
      send: () => voter.ballotRequest(id),
      status: () => voter.ballotStatusRequest(id),
      decided: (request) => voter.ballotAnswer(id, request),
      resumed,
    });
    await save();
    return view(id);
  }

  async function prepare(id) {
    let { step } = view(id).commitment;
    const resumed = step === 'permitted';
    if (step === 'none' || step === 'rejected') {
      onProgress({ election: id, step: 'eligibility_tree' });
      await pause();
      const { status, body } = await net.eligibilityTree(id);
      voter.acceptEligibilityTree(id, status, body);
      onProgress({ election: id, step: 'permit_proof' });
      voter.provePermit(id);
      await save();
      step = 'proved';
    }
    if (step === 'proved') {
      onProgress({ election: id, step: 'permit' });
      const request = await anonymous(() => voter.permitRequest(id));
      voter.permitAnswer(id, request);
      await save();
      step = 'permitted';
    }
    if (step === 'permitted') {
      onProgress({ election: id, step: 'commitment' });
      await submit({
        send: () => voter.commitmentRequest(id),
        status: () => voter.commitmentStatusRequest(id),
        decided: (request) => voter.commitmentAnswer(id, request),
        resumed,
      });
      await save();
    }
    return view(id);
  }

  /** Whether a ballot with this N_e counted already; if so, the device keeps its receipt. */
  async function findBallot(id) {
    const { step } = view(id).ballot;
    if (step !== 'none' && step !== 'rejected') throw failure('wrong_step');
    onProgress({ election: id, step: 'earlier_ballot' });
    const asked = await anonymous(() => voter.ballotStatusRequest(id));
    unless('server_not_found', () => voter.ballotAnswer(id, asked));
    if (view(id).ballot.step === 'other') await save();
    return view(id);
  }

  /**
   * The survey: the voting tree again (the device keeps none between sessions), the answer's proof, and the
   * answer through the relay. Nothing is stored: the server keeps the first valid answer.
   */
  async function survey(id, answer) {
    const { phase, ballot } = view(id);
    if (phase !== 'final' || (ballot.step !== 'counted' && ballot.step !== 'other')) throw failure('wrong_step');
    await pause();
    const { status, body } = await net.votingTree(id);
    voter.acceptVotingTree(id, status, body);
    voter.proveSurvey(id, answer);
    const request = await anonymous(() => voter.surveyRequest(id));
    return JSON.parse(voter.surveyAnswer(request));
  }

  async function vote(id, choice) {
    const found = await findBallot(id);
    if (found.ballot.step === 'other') return found;
    onProgress({ election: id, step: 'voting_tree' });
    await pause();
    const { status, body } = await net.votingTree(id);
    voter.acceptVotingTree(id, status, body);
    onProgress({ election: id, step: 'ballot_proof' });
    voter.proveBallot(id, choice);
    await save();
    return sendBallot(id, false);
  }

  return Object.freeze({
    // --- Secret and PIN ---------------------------------------------------------------------------------

    /** Where the device stands, for the first screen. */
    async status() {
      const unlocked = voter.isUnlocked;
      return {
        hasRecord: (await store.record()) !== null,
        unlocked,
        registered: unlocked && voter.isRegistered,
        fingerprint: unlocked ? voter.fingerprint() : null,
        waitMs: waitLeft(await store.attempts(), now()),
      };
    },

    /** Draws a secret (nothing is stored before the PIN is set) and returns its 24 words. */
    async create() {
      if ((await store.record()) !== null) throw failure('secret_exists');
      voter.generate(true);
      return voter.phrase();
    },

    /** Takes the secret from typed words. `replace`: the voter agreed to lose the stored one. */
    async restore(words, replace = false) {
      if ((await store.record()) !== null && !replace) throw failure('secret_exists');
      voter.restore(words, true);
    },

    /** `count` random places (0-based) of the phrase to ask the voter for. */
    positions: (count) => Array.from(core.Voter.phrasePositions(count)),

    /** Whether the voter's `answers` ([{ position, word }]) match the phrase on this device. */
    checkWords: (answers) =>
      answers.length > 0 && answers.every(({ position, word }) => voter.phraseWordIs(position, word)),

    /** Encrypts the secret under `pin` and stores it. */
    async setPin(pin) {
      voter.protect(await core.pinKey(pin));
      await save();
      await store.saveAttempts(NO_ATTEMPTS);
    },

    async unlock(pin) {
      voter.adopt(await openWith(pin));
    },

    async changePin(oldPin, newPin) {
      await openWith(oldPin);
      voter.protect(await core.pinKey(newPin));
      await save();
    },

    /** The 24 words again, for a voter who types the PIN once more. */
    async words(pin) {
      await openWith(pin);
      return voter.phrase();
    },

    // --- Registration --------------------------------------------------------------------------------------

    /** K to e-Devlet. Returns K's fingerprint, computed on this device. */
    async register(identity, password) {
      const { status, body } = await net.register(voter.registrationRequest(identity, password));
      voter.registrationAnswer(status, body);
      await save();
      return voter.fingerprint();
    },

    /** Which K e-Devlet has for this identity: `none`, `mine` or `another`. */
    async registrationStatus(identity, password) {
      const request = voter.constructor.registrationStatusRequest(identity, password);
      const { status, body } = await net.registrationStatus(request);
      return JSON.parse(voter.registrationStatusAnswer(status, body));
    },

    // --- Elections --------------------------------------------------------------------------------------------

    /** The elections whose manifest passed the checks, and how many did not. */
    async elections() {
      const { status, body } = await net.elections();
      const refused = voter.acceptElections(status, body);
      return { elections: JSON.parse(voter.elections()), refused };
    },

    election: (id) => view(id),

    /**
     * The candidates' pictures that match the signed manifest: [{ vote, mediaType, data }]. Asked for when
     * the election is opened, before the voter has chosen anyone.
     */
    async images(id) {
      const { status, body } = await net.images(id);
      return voter.acceptImages(id, status, body).map((image) => {
        const { vote, mediaType, data } = image;
        image.free();
        return { vote, mediaType, data };
      });
    },

    /** Preparation: eligibility tree, proof 1, e-Devlet's permit, C_e to the voting server. */
    prepare: (id) => alone(id, () => prepare(id)),

    /**
     * Casts `choice`. Before anything is proved the server is asked whether a ballot with this N_e counted
     * already (from another device, or by someone who has the secret); then the voter sees that one.
     */
    vote: (id, choice) => alone(id, () => vote(id, choice)),

    /** Sends the stored ballot again (it may have been sent) and waits for its receipt. */
    resumeBallot: (id) => alone(id, () => sendBallot(id, true)),

    /** Asks for an earlier ballot without casting one: a restored device after voting closed. */
    findBallot: (id) => alone(id, () => findBallot(id)),

    /**
     * After the final result: `answer` ('confirm' or 'dispute') for the ballot counted with this device's
     * N_e. Returns `{ answer, first }`: the answer that stands, and whether it is this one.
     */
    survey: (id, answer) => alone(id, () => survey(id, answer)),

    receiptFile: (id) => voter.receiptFile(id),

    /**
     * The verifier's link for this device's receipt: `<verifier>/verify#e=<election>&n=<N_e>`. What comes
     * after the `#` stays in the browser. Without a configured verifier, only that part.
     */
    verifyLink(id) {
      const { receipt } = view(id).ballot;
      if (!receipt) throw failure('wrong_step');
      const fragment = `#e=${encodeURIComponent(id)}&n=${encodeURIComponent(receipt.nullifier)}`;
      return { url: verifier && `${verifier}/verify${fragment}`, fragment };
    },

    // --- Result ------------------------------------------------------------------------------------------------

    /** The signed result, checked. */
    async result(id) {
      const { status, body } = await net.result(id);
      return JSON.parse(voter.acceptResult(id, status, body));
    },

    /** Where the election is published. */
    async publication(id) {
      const { status, body } = await net.publication(id);
      return JSON.parse(voter.constructor.acceptPublication(status, body));
    },
  });
}
