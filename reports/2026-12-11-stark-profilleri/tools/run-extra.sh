#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# Measurement only (B6); not product code, not a workspace member. Layout: see the report.
# B6 extra: generic x86-64 build of the mevcut profile, then wasm with 10 proofs each.
set -uo pipefail
mkdir -p "${B:?set B to a copy of the report folder}/bin"
B="${B:?set B to a copy of the report folder}"
cd "$B/src"
echo "== build generic $(date +%T)"
RUSTFLAGS="-C target-cpu=x86-64" CARGO_TARGET_DIR="$B/target/generic" cargo build -q --release --example b6_ballot --example b6_aggregate || exit 1
for ex in b6_ballot b6_aggregate; do cp "$B/target/generic/release/examples/$ex" "$B/bin/generic-mevcut-$ex"; done
echo "== measure $(date +%T)"
cd "$B/tools" && python3 -I run_all.py --only extra
echo "== done $(date +%T)"
