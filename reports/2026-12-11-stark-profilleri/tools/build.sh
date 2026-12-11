#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# Measurement only (B6); not product code, not a workspace member. Layout: see the report.
# B6 builds. Native = this machine (AVX-512); avx2 = x86-64-v3, mevcut profile only.
# BabyBear^5 / ^8: ballot only (the pinned recursion rev has no FRI verifier circuit for them; see report).
set -euo pipefail
mkdir -p "${B:?set B to a copy of the report folder}/bin"
B="${B:?set B to a copy of the report folder}"
cd "$B/src"
build() { # cpu rustflags profile cargo-args examples...
  local cpu=$1 flags=$2 prof=$3 args=$4; shift 4
  echo "== $cpu $prof ($args) $(date +%T)"
  RUSTFLAGS="$flags" CARGO_TARGET_DIR="$B/target/$cpu" cargo build -q --release $args $(printf -- '--example %s ' "$@")
  for ex in "$@"; do cp "$B/target/$cpu/release/examples/$ex" "$B/bin/$cpu-$prof-$ex"; done
}
N="-C target-cpu=native"; A="-C target-cpu=x86-64-v3"
build native "$N" mevcut "" b6_ballot b6_aggregate
build native "$N" standart-128 "--no-default-features --features ext5" b6_ballot
build native "$N" yuksek "--no-default-features --features ext8,high" b6_ballot
build avx2 "$A" mevcut "" b6_ballot b6_aggregate
echo "== done $(date +%T)"
