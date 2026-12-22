#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# One measured run (phase 14, PR 4): sets the worker's concurrency and Postgres's options, runs a voting-only
# election with fake voters, samples it, and keeps the results.
#
#   tools/round.sh <name> <VERIFIER_CONCURRENCY> <voters> <babybear4|babybear8> [postgres option=value ...]
#
# The two settings come from committed files (.env.example's default, deploy/docker-compose.yml's command), so the
# run uses them the way every other run does: this script changes the two lines for the run and puts the files
# back afterwards. They must have no uncommitted change when it starts. Postgres's container is made again when
# its options differ from the last run's; the data volume stays.
#
# Runs on mains power only: on battery the processor slows down and the runs cannot be compared. For the same
# reason it first waits for the processor to cool down, and a run during which the power mode changed fails.
set -euo pipefail

name="${1:?usage: round.sh <name> <concurrency> <voters> <profile> [option=value ...]}"
concurrency="${2:?}" voters="${3:?}" profile="${4:?}"
shift 4
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
root="$(cd "$here/../.." && pwd)"
cd "$root"
die() { echo "round: $*" >&2; exit 1; }

on_mains() {
  local type
  for type in /sys/class/power_supply/*/type; do
    if [[ "$(cat "$type")" == Mains ]] && [[ "$(cat "${type%type}online")" == 1 ]]; then return 0; fi
  done
  return 1
}
on_mains || die "the machine runs on battery"
out="$here/$name"
[[ ! -e "$out" ]] || die "$out exists"
files=(.env.example deploy/docker-compose.yml)
git diff --quiet HEAD -- "${files[@]}" || die "uncommitted changes in ${files[*]}"
if pgrep -x 'cargo|rustc' >/dev/null; then die "a build is running"; fi

power_mode() { cat /sys/firmware/acpi/platform_profile 2>/dev/null || echo unknown; }
celsius() {
  local type
  for type in /sys/class/thermal/thermal_zone*/type; do
    if [[ "$(cat "$type")" == x86_pkg_temp ]]; then echo $(( $(cat "${type%type}temp") / 1000 )); return; fi
  done
  echo 0
}
# Two minutes at least, then until 55 °C, ten minutes at most: heat.txt shows where the run started from.
cool_down() {
  local waited=0
  while (( waited < 120 || ( $(celsius) > 55 && waited < 600 ) )); do sleep 5; waited=$(( waited + 5 )); done
  echo "round: $name starts at $(celsius) °C after ${waited} s, power mode $(power_mode)"
}

sampler=""
finish() {
  if [[ -n "$sampler" ]]; then kill "$sampler" 2>/dev/null || true; wait "$sampler" 2>/dev/null || true; fi
  git checkout -q HEAD -- "${files[@]}"
}
trap finish EXIT
trap 'exit 130' INT TERM

# The options come after the file's own ones; Postgres takes the last value of a name.
base="$(sed -n 's/^    command: \[\("postgres".*\)\]$/\1/p' deploy/docker-compose.yml)"
[[ -n "$base" ]] || die "no Postgres command line in deploy/docker-compose.yml"
command="$base"
for option in "$@"; do
  [[ "$option" =~ ^[a-z_]+=[A-Za-z0-9.]+$ ]] || die "not a Postgres option: $option"
  command+=", \"-c\", \"$option\""
done
sed -i "s/^VERIFIER_CONCURRENCY=.*/VERIFIER_CONCURRENCY=$concurrency/" .env.example
sed -i "s/^    command: \[\"postgres\".*\]\$/    command: [$command]/" deploy/docker-compose.yml
grep -qx "VERIFIER_CONCURRENCY=$concurrency" .env.example || die "the concurrency was not set"
grep -qxF "    command: [$command]" deploy/docker-compose.yml || die "the Postgres options were not set"

export ZKV_CONFIG=e2e
scripts/dev db-up
cool_down
mode="$(power_mode)"
mkdir -p "$out" data/e2e
# The run's own output names this machine's folders: it stays out of the report.
log="data/e2e/round-$name.txt"
"$here/tools/sample.sh" "$out" &
sampler=$!
status=0
RUSTFLAGS="-C target-cpu=x86-64-v4" CARGO_BUILD_JOBS=4 E2E_PROFILE="$profile" \
  scripts/e2e --bench "$voters" --voting-only >"$log" 2>&1 || status=$?
for f in summary.json timings.csv run.json; do
  if [[ -f "data/e2e/run/$f" ]]; then cp "data/e2e/run/$f" "$out/$f"; fi
done
on_mains || die "$name: the adapter was taken out during the run"
[[ "$(cut -d'|' -f5 "$out/heat.txt" | sort -u)" == "$mode" ]] || die "$name: the power mode changed during the run"
(( status == 0 )) || { tail -20 "$log" >&2; die "$name ended with status $status"; }
rm -f "$out"/*.err  # psql's messages, of use only when a run fails
echo "round: $name done"
