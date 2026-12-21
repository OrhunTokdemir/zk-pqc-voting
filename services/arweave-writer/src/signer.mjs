// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The publisher's key: the Solana (Ed25519) account that signs every data item. Readers find our items by
// this account's address (the data item "owner"), which the administration writes into the manifest; the
// writer refuses to upload for an election whose manifest names another address (upload.mjs).
//
// Where the key comes from:
//   arlocal                    → DEV_SOLANA_SEED_FILE: a 32-byte development seed (make keys-dev). Not a real
//                                account; ArLocal is local.
//   turbo-dev, arweave-mainnet → the file in SOLANA_PRIVATE_KEY_FILE (mode 0600): the owner's base58 secret key
//                                (64 bytes: seed ‖ public key, the format wallets export), entered with
//                                make setup-ui. Tests never use it. The old SOLANA_PRIVATE_KEY= line of .env is
//                                no longer read; while it is set the writer refuses to start (make wallets-migrate).
//
// The key is a trust anchor for FINDING items only (CLAUDE.md §4: Solana accounts are an external exception
// and are not trusted): every item's content is checked against ML-DSA signatures, digests and proofs.
// Nothing here prints or logs key material; errors name the config key only.

import { createPrivateKey, createPublicKey, sign as cryptoSign } from 'node:crypto';
import bs58 from 'bs58';
import { HexSolanaSigner } from '@dha-team/arbundles';
import { ConfigError } from './config.mjs';
import { legacyMessage } from '../../../scripts/lib/wallets.mjs';

/** PKCS#8 DER prefix of an Ed25519 private key (RFC 8410): followed by the 32-byte seed. */
const ED25519_PKCS8_PREFIX = Buffer.from('302e020100300506032b657004220420', 'hex');

/** The Ed25519 public key (32 bytes) of a 32-byte seed, computed by Node's crypto (OpenSSL). */
export function publicKeyOfSeed(seed) {
  if (seed.length !== 32) throw new Error('an Ed25519 seed is 32 bytes');
  const der = Buffer.concat([ED25519_PKCS8_PREFIX, seed]);
  try {
    const jwk = createPublicKey(createPrivateKey({ key: der, format: 'der', type: 'pkcs8' })).export({ format: 'jwk' });
    return Buffer.from(jwk.x, 'base64url');
  } finally {
    der.fill(0);
  }
}

/**
 * A publisher from a 32-byte seed: `{ signer, address }`. `signer` signs data items (ANS-104 signature type
 * 4, what Turbo expects for Solana); `address` is the base58 public key.
 */
export function publisherFromSeed(seed) {
  const pub = publicKeyOfSeed(seed);
  const secret = Buffer.concat([seed, pub]);
  try {
    // arbundles takes the 64-byte secret key in base58 (the "Hex" in the name is about how it signs).
    return { signer: new HexSolanaSigner(bs58.encode(secret)), address: bs58.encode(pub) };
  } finally {
    secret.fill(0);
  }
}

/**
 * A publisher from a wallet's base58 secret key (64 bytes: seed ‖ public key). The public half must be the
 * seed's own public key, so a mistyped or truncated key is caught before anything is signed.
 * @param {string} base58Key
 * @param {string} label the config key, for error messages
 */
export function publisherFromSecretKey(base58Key, label = 'SOLANA_PRIVATE_KEY') {
  let raw;
  try { raw = Buffer.from(bs58.decode(base58Key.trim())); } catch { throw new ConfigError(`${label}: not base58`); }
  try {
    if (raw.length !== 64) throw new ConfigError(`${label}: not a 64-byte Solana secret key`);
    const seed = Buffer.from(raw.subarray(0, 32));
    try {
      if (!publicKeyOfSeed(seed).equals(raw.subarray(32))) throw new ConfigError(`${label}: its public half does not match its seed`);
      return publisherFromSeed(seed);
    } finally {
      seed.fill(0);
    }
  } finally {
    raw.fill(0);
  }
}

/**
 * The configured publisher for the profile (see the table above).
 * @param {ReturnType<import('./config.mjs').writerConfig>} config
 */
export function loadPublisher(config) {
  if (config.profile === 'arlocal') {
    const seed = config.secretFile('DEV_SOLANA_SEED_FILE');
    try {
      if (seed.length !== 32) throw new ConfigError('DEV_SOLANA_SEED_FILE: not a 32-byte seed (run make keys-dev)');
      return publisherFromSeed(seed);
    } finally {
      seed.fill(0);
    }
  }
  // A key left in .env is refused rather than ignored, so it is noticed and moved.
  if (config.secret('SOLANA_PRIVATE_KEY')) throw new ConfigError(legacyMessage('SOLANA_PRIVATE_KEY', 'SOLANA_PRIVATE_KEY_FILE'));
  if (!config.secret('SOLANA_PRIVATE_KEY_FILE')) {
    throw new ConfigError('SOLANA_PRIVATE_KEY_FILE: not set (enter the key with make setup-ui; tests never need it)');
  }
  const raw = config.secretFile('SOLANA_PRIVATE_KEY_FILE');
  try {
    return publisherFromSecretKey(raw.toString('utf8'), 'SOLANA_PRIVATE_KEY_FILE');
  } finally {
    raw.fill(0);
  }
}

/**
 * A signer for a Solana TRANSACTION (the turbo-dev top-up, funding.mjs): plain Ed25519 over the message bytes,
 * by Node's crypto. The data-item signer above cannot do this: arbundles' HexSolanaSigner signs the message's
 * hex text, which is what ANS-104 type 4 wants and what a Solana transaction does not. The seed becomes a
 * non-extractable key object and its bytes are zeroed; `getPublicKey` and `signData` are the two methods the
 * Turbo SDK's Solana funding path calls.
 * @param {Buffer} seed 32 bytes
 */
export function transactionSignerFromSeed(seed) {
  const publicKey = publicKeyOfSeed(seed);
  const der = Buffer.concat([ED25519_PKCS8_PREFIX, seed]);
  let key;
  try {
    key = createPrivateKey({ key: der, format: 'der', type: 'pkcs8' });
  } finally {
    der.fill(0);
  }
  return {
    address: bs58.encode(publicKey),
    getPublicKey: async () => Buffer.from(publicKey),
    signData: async (data) => cryptoSign(null, Buffer.from(data), key),
  };
}

/**
 * The transaction signer of the configured turbo-dev wallet (SOLANA_PRIVATE_KEY_FILE): the same account that
 * publishes. Only turbo-dev: the top-up spends devnet SOL and no other profile has one.
 * @param {ReturnType<import('./config.mjs').writerConfig>} config
 */
export function loadTransactionSigner(config) {
  if (config.profile !== 'turbo-dev') throw new ConfigError('a top-up is for turbo-dev only (devnet SOL)');
  if (config.secret('SOLANA_PRIVATE_KEY')) throw new ConfigError(legacyMessage('SOLANA_PRIVATE_KEY', 'SOLANA_PRIVATE_KEY_FILE'));
  if (!config.secret('SOLANA_PRIVATE_KEY_FILE')) {
    throw new ConfigError('SOLANA_PRIVATE_KEY_FILE: not set (enter the key with make setup-ui; tests never need it)');
  }
  const raw = config.secretFile('SOLANA_PRIVATE_KEY_FILE');
  let decoded;
  try {
    try { decoded = Buffer.from(bs58.decode(raw.toString('utf8').trim())); } catch { throw new ConfigError('SOLANA_PRIVATE_KEY_FILE: not base58'); }
    if (decoded.length !== 64) throw new ConfigError('SOLANA_PRIVATE_KEY_FILE: not a 64-byte Solana secret key');
    const seed = Buffer.from(decoded.subarray(0, 32));
    try {
      if (!publicKeyOfSeed(seed).equals(decoded.subarray(32))) throw new ConfigError('SOLANA_PRIVATE_KEY_FILE: its public half does not match its seed');
      return transactionSignerFromSeed(seed);
    } finally {
      seed.fill(0);
    }
  } finally {
    raw.fill(0);
    decoded?.fill(0);
  }
}
