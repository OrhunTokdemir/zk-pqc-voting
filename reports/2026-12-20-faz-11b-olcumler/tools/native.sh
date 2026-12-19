#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# Measurement only (phase 11b, PR 5): the voter proofs of both profiles, natively, in three builds (generic x86-64,
# AVX2 = x86-64-v3 as in CI, AVX-512 = x86-64-v4), with one thread and with every thread. Each proof kind runs in
# its own process so that the printed peak memory (VmHWM) is that proof's own. Writes one JSONL file per build
# next to this folder. Usage: tools/native.sh [runs] [build ...]   (builds: generic v3 v4; default all three)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
runs="${1:-21}"
shift || true
builds=("$@")
(( ${#builds[@]} )) || builds=(generic v3 v4)
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
for build in "${builds[@]}"; do
  # Each build in its own target folder, so that one RUSTFLAGS value never rebuilds another's.
  case "$build" in
    generic) dir="$root/target/release"; flags="" ;;
    v3) dir="$root/target/x86-64-v3"; flags="-C target-cpu=x86-64-v3" ;;
    v4) dir="$root/target/x86-64-v4"; flags="-C target-cpu=x86-64-v4" ;;
    *) echo "unknown build $build" >&2; exit 2 ;;
  esac
  (cd "$root" && CARGO_TARGET_DIR="$dir" RUSTFLAGS="$flags" cargo build --locked --release \
    -p zk-pqc-voting-circuits --no-default-features --example bb8_metrics)
  bin="$dir/release/examples/bb8_metrics"
  out="$here/../native-$build.jsonl"
  : > "$out"
  for threads in 1 8; do
    for kind in babybear4-ballot babybear4-permit babybear8-ballot babybear8-permit; do
      echo "native: $build, $threads thread(s), $kind" >&2
      RAYON_NUM_THREADS="$threads" "$bin" "$runs" "$kind" \
        | sed "s/^{/{\"build\":\"$build\",\"threads\":$threads,/" >> "$out"
    done
  done
done
