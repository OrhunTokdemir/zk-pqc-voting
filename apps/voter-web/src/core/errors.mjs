// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Errors of the JavaScript layer. Like the wasm core's, the message is a fixed code the screens translate;
// nothing that went into a request is ever put into one.

/** An error whose message is `code` (e.g. `network_failed`). */
export function failure(code) {
  return new Error(code);
}

/** The code of any thrown value; what is not one of ours becomes `internal`. */
export function codeOf(error) {
  const message = error instanceof Error ? error.message : '';
  return /^[a-z][a-z0-9_]{1,40}$/.test(message) ? message : 'internal';
}
