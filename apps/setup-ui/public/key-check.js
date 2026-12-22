// SPDX-License-Identifier: MIT OR Apache-2.0
//
// What was pasted into a wallet field? A private key, or one of the things people confuse with it: the recovery
// phrase, the account's address, the other chain's key, a key with a character missing. The page uses this while
// the person types, so the answer names the mistake before anything is sent; the server uses the same function on
// what it receives. Pure: no network, no storage. An answer never contains the text.

/** Base58's alphabet has no 0, O, I and l. */
const BASE58 = /^[1-9A-HJ-NP-Za-km-z]+$/;
const HEX = /^[0-9a-fA-F]+$/;

/** The reasons in English, for the server's answers; the page has its own texts for the codes. */
export const REASONS = Object.freeze({
  empty: 'nothing was entered',
  phrase: 'this is a recovery phrase, not a private key; it is never entered here',
  address: 'this is an address, not a private key',
  other_chain: 'this is the key of another chain\'s wallet',
  characters: 'a character does not belong to a private key',
  length: 'the key is too short or too long; copy it again in full',
});

/**
 * Reads a pasted wallet key.
 * @param {'sepolia'|'solana'} wallet the field it was pasted into
 * @param {string} text
 * @returns {{ok:true, key:string}|{ok:false, code:keyof typeof REASONS}} `key`: in the form the wallet files hold
 *   (Sepolia: `0x` and 64 hex characters; MetaMask leaves the `0x` out)
 */
export function readKey(wallet, text) {
  const t = text.trim();
  const no = (code) => ({ ok: false, code });
  if (t === '') return no('empty');
  // A recovery phrase has 12 to 24 words; a key has no space at all. Half a phrase is still a phrase.
  if (t.split(/\s+/).length >= 4) return no('phrase');

  const hex = t.replace(/^0x/i, '');
  const isHex = HEX.test(hex);
  // 64 bytes in base58: what Phantom exports.
  const isSolanaKey = BASE58.test(t) && t.length >= 86 && t.length <= 88;
  if (wallet === 'sepolia') {
    if (isHex && hex.length === 64) return { ok: true, key: `0x${hex}` };
    if (isHex && hex.length === 40) return no('address');
    if (isSolanaKey) return no('other_chain');
    return no(isHex ? 'length' : 'characters');
  }
  if (isSolanaKey) return { ok: true, key: t };
  if (isHex && hex.length === 64) return no('other_chain');
  if (!BASE58.test(t)) return no('characters');
  return no(t.length >= 32 && t.length <= 44 ? 'address' : 'length');
}
