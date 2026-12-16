// SPDX-License-Identifier: MIT OR Apache-2.0
//
// What the browser keeps (IndexedDB): the encrypted device record (crates/wasm/src/vault.rs) and the count
// of wrong PINs. Everything else about the voter is inside the record.

import { failure } from './errors.mjs';
import { NO_ATTEMPTS } from './attempts.mjs';

const DATABASE = 'zk-pqc-voting';
const STORE = 'device';

/** An IndexedDB request as a promise. */
function done(request) {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(failure('storage_failed'));
  });
}

export async function openStore(indexedDB = globalThis.indexedDB) {
  const opening = indexedDB.open(DATABASE, 1);
  opening.onupgradeneeded = () => opening.result.createObjectStore(STORE);
  const db = await done(opening);

  async function read(key) {
    return done(db.transaction(STORE, 'readonly').objectStore(STORE).get(key));
  }
  /** Writes the entries of `values` in one transaction: all of them or none. */
  function write(values) {
    return new Promise((resolve, reject) => {
      // `strict`: the promise resolves once the data is on the disk, not only handed to the system. A
      // ballot is sent only after its record is safe.
      const transaction = db.transaction(STORE, 'readwrite', { durability: 'strict' });
      for (const [key, value] of Object.entries(values)) transaction.objectStore(STORE).put(value, key);
      transaction.oncomplete = () => resolve();
      transaction.onabort = () => reject(failure('storage_failed'));
      transaction.onerror = () => reject(failure('storage_failed'));
    });
  }

  return Object.freeze({
    /** The encrypted record, or null on a new device. */
    record: async () => (await read('record')) ?? null,
    saveRecord: (record) => write({ record }),
    attempts: async () => (await read('attempts')) ?? NO_ATTEMPTS,
    saveAttempts: (attempts) => write({ attempts }),
  });
}
