#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# The rounds of phase 14, PR 4. Each changes one thing at a time; the runs of a round go through its values and
# then back, so that a slow drift of the machine (heat, other programs) does not favour one of them. A run that has
# its summary is skipped: after an interruption the same command goes on where it stopped.
#
#   tools/rounds.sh a [voters]             the worker's concurrency: 4, 8, 16, 32 (BabyBear⁸, 256 voters)
#   tools/rounds.sh b <concurrency> [voters]
#                                          Postgres, one setting at a time, against the settings in the repository
#   tools/rounds.sh c <concurrency>...     1,024 voters, both profiles, each concurrency once
set -euo pipefail
tools="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# one <name> <concurrency> <voters> <profile> [option=value ...]
one() {
  local folder="$tools/../$1"
  if [[ -f "$folder/summary.json" ]]; then echo "rounds: $1 exists"; return; fi
  rm -rf "$folder"  # an interrupted run's folder: it has no summary
  "$tools/round.sh" "$@"
}

# shared_buffers alone would change wal_buffers too (its default is a share of it), so that stays named.
b_options() {
  case "$1" in
    base) ;;
    shared) echo "shared_buffers=2GB wal_buffers=4MB" ;;
    walbuf) echo "wal_buffers=16MB" ;;
    maxwal) echo "max_wal_size=4GB" ;;
  esac
}

case "${1:-}" in
  a)
    v="${2:-256}"
    for n in 4 8 16 32; do one "a$v-n$n-1" "$n" "$v" babybear8; done
    for n in 32 16 8 4; do one "a$v-n$n-2" "$n" "$v" babybear8; done ;;
  b)
    n="${2:?the concurrency chosen in round a}" v="${3:-256}"
    # shellcheck disable=SC2046 # the options are separate words
    for s in base shared walbuf maxwal; do one "b$v-n$n-$s-1" "$n" "$v" babybear8 $(b_options "$s"); done
    # shellcheck disable=SC2046
    for s in maxwal walbuf shared base; do one "b$v-n$n-$s-2" "$n" "$v" babybear8 $(b_options "$s"); done ;;
  c)
    shift
    (( $# )) || { echo "rounds: c needs the concurrencies" >&2; exit 2; }
    for n in "$@"; do
      one "c1024-bb8-n$n" "$n" 1024 babybear8
      one "c1024-bb4-n$n" "$n" 1024 babybear4
    done ;;
  *) echo "usage: rounds.sh a [voters] | b <concurrency> [voters] | c <concurrency>..." >&2; exit 2 ;;
esac
