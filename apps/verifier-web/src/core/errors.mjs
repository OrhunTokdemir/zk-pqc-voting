// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Errors are fixed codes; the screens turn them into sentences (messages/, "errors"). No error carries a
// value: neither an address nor an N_e.

export const failure = (code) => new Error(code);
