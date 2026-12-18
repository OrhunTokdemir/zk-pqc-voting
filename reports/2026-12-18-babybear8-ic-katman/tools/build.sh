#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# Measurement only (phase 11b): builds the wasm32 harness (single-threaded, no simd128, as the voter app) and
# runs it under Node. The repository's Cargo.lock is copied next to the harness so it resolves the same
# versions, and removed afterwards. Usage: tools/build.sh [runs]
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
cp "$root/Cargo.lock" "$here/wasmbench/Cargo.lock"
trap 'rm -f "$here/wasmbench/Cargo.lock"' EXIT
RUSTFLAGS='--cfg getrandom_backend="custom"' CARGO_TARGET_DIR="$root/target/wasmbench" \
  cargo build --release --target wasm32-unknown-unknown --manifest-path "$here/wasmbench/Cargo.toml"
wasm="$root/target/wasmbench/wasm32-unknown-unknown/release/bb8_wasmbench.wasm"
ls -l "$wasm"
node "$here/wasmbench/run.mjs" "$wasm" "${1:-7}"
