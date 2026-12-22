// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Amounts of money. The API sends them as decimal strings in the chain's smallest unit, because they do not
// fit JavaScript's numbers; here they become decimal strings in the unit people use, without rounding first.

/** Decimal places and name of each unit. */
const UNITS = {
  ethereum: [18, 'ETH'],
  // Sepolia's test money: never to be read as ETH.
  sepolia: [18, 'SepoliaETH'],
  solana: [9, 'SOL'],
  arweave: [12, 'AR'],
  credit: [12, 'Turbo credits'],
  gas: [9, 'gwei'],
};

/**
 * `text` in the unit people use, as `{ value, name }`; `value` is a plain decimal string. At most six digits
 * after the point are shown, not counting leading zeros of an amount below one. The rest is cut off, not
 * rounded, and marked with `…`: a balance never looks larger than it is.
 */
export function amount(text, unit) {
  const [places, name] = UNITS[unit];
  if (!/^\d+$/.test(text)) return { value: text, name };
  const digits = text.padStart(places + 1, '0');
  const whole = digits.slice(0, -places);
  const part = digits.slice(-places).replace(/0+$/, '');
  const zeros = whole === '0' ? part.match(/^0*/)[0].length : 0;
  const shown = part.slice(0, zeros + 6).replace(/0+$/, '');
  const more = part.length > shown.length ? '…' : '';
  return { value: `${shown ? `${whole}.${shown}` : whole}${more}`, name };
}
