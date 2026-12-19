#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# Measurement only (phase 11b, PR 5): builds the wasm32 harness twice (without simd128, as the voter application
# is built, and with simd128) and runs it in Node and in Chromium and Firefox. The repository's Cargo.lock is
# copied next to the harness so that it resolves the same versions, and removed afterwards. Writes wasm-node.jsonl
# and wasm-browser.jsonl next to this folder. Usage: tools/wasm.sh [runs]
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
runs="${1:-11}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
cp "$root/Cargo.lock" "$here/wasmbench/Cargo.lock"
trap 'rm -f "$here/wasmbench/Cargo.lock"' EXIT
build() { # build <target dir> <extra rustflags>
  RUSTFLAGS="--cfg getrandom_backend=\"custom\" $2" CARGO_TARGET_DIR="$1" \
    cargo build --release --target wasm32-unknown-unknown --manifest-path "$here/wasmbench/Cargo.toml"
}
build "$root/target/wasmbench" ""
build "$root/target/wasmbench-simd" "-C target-feature=+simd128"
plain="$root/target/wasmbench/wasm32-unknown-unknown/release/faz11b_wasmbench.wasm"
simd="$root/target/wasmbench-simd/wasm32-unknown-unknown/release/faz11b_wasmbench.wasm"
node "$here/wasmbench/node.mjs" "$plain" "$runs" wasm32 > "$here/../wasm-node.jsonl"
node "$here/wasmbench/node.mjs" "$simd" "$runs" wasm32+simd128 >> "$here/../wasm-node.jsonl"
node "$here/wasmbench/browser.mjs" "$plain" "$simd" "$runs" > "$here/../wasm-browser.jsonl"
