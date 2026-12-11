#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# Measurement only (B6); not product code, not a workspace member. Layout: see the report.
# B6 wasm builds: every profile, simd128 on and off. target-cpu is never set for wasm32.
set -euo pipefail
mkdir -p "${B:?set B to a copy of the report folder}/bin"
B="${B:?set B to a copy of the report folder}"
cd "$B/tools/wasmbench"
for simd in simd nosimd; do
  flags='--cfg getrandom_backend="custom"'
  [ "$simd" = simd ] && flags="$flags -C target-feature=+simd128"
  for spec in "mevcut:" "standart-128:ext5" "yuksek:ext8,high"; do
    prof=${spec%%:*}; feats=${spec#*:}
    echo "== wasm $simd $prof ($feats) $(date +%T)"
    RUSTFLAGS="$flags" CARGO_TARGET_DIR="$B/target/wasm-$simd" cargo build -q --release --target wasm32-unknown-unknown ${feats:+--features $feats}
    cp "$B/target/wasm-$simd/wasm32-unknown-unknown/release/b6_wasmbench.wasm" "$B/bin/wasm-$simd-$prof.wasm"
  done
done
echo "== done $(date +%T)"
