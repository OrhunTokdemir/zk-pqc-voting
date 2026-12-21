#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Samples a running `make bench` / `make bench-heavy` once a second, to see where the commitment and ballot
# decisions spend their time (phase 12, PR 5). Started next to the run, stopped with Ctrl+C or a signal.
#
#   tools/sample.sh <out-dir>
#
# Writes into <out-dir>:
#   metrics.txt  "<unix s> <port> <metric line>" for the queue, worker, voting server, relay, gateway, aggregator
#                and Arweave writer metrics
#                (loopback /metrics only; the metrics carry no voter value by design, docs/METRICS.md)
#   cpu.txt      pidstat: CPU per process of the run (services, devtool, Anvil, Node: ArLocal and the Arweave
#                writer, whose threads are named "MainThread"; Postgres runs in Docker, and under Docker Desktop
#                its CPU is the virtual machine's, "qemu-system-x86")
#   vmstat.txt   whole-machine CPU and run queue (r = runnable threads), with a time stamp
# The files are .txt, not .log: they are measurements kept with the report, and .gitignore keeps *.log out.
# Temperature is not sampled here: it is not a measurement of the system.
set -uo pipefail

out="${1:?usage: sample.sh <out-dir>}"
mkdir -p "$out"

# Only the series that explain a decision's time: queue depth and age, job and verification histograms
# (sum and count; the buckets are not needed for means over an interval), received and decided counters,
# request time per route, relay and gateway rejections; after the close, the aggregator's (9106) recount or
# aggregation and the Arweave writer's (9107) uploads.
pattern='^(count_verify_seconds_(sum|count)|aggregation_(group_|merge_)?seconds_(sum|count)|aggregation_peak_rss_bytes|arweave_upload_(items|bytes)_total|arweave_upload_seconds_(sum|count)|queue_depth|pending_age_seconds|job_duration_seconds_(sum|count)|ballot_verify_seconds_(sum|count)|commitment_verify_seconds_(sum|count)|commitments_decided_total|ballots_decided_total|commitments_received_total|ballots_received_total|submission_record_seconds_(sum|count)|decision_wait_seconds_(sum|count)|http_request_seconds_(sum|count)|relay_(forwarded|rejected)_total|ohttp_gateway_(forwarded|rejected)_total|process_resident_memory_bytes)'

pids=()
cleanup() {
  kill "${pids[@]}" 2>/dev/null
  wait 2>/dev/null
}
# A signal must end the script too, not only its helpers: a trap that returns would resume the loop.
trap cleanup EXIT
trap 'exit 0' INT TERM

# pidstat matches the command name (at most 15 characters, hence "verifier-worke" and "qemu-system-x86").
LC_ALL=C pidstat -u -h -C 'voting-server|verifier-worke|aggregator|edevlet-mock|relay-mock|ohttp-gateway|devtool|postgres|anvil|node|MainThread|qemu-system-x86' 1 \
  >"$out/cpu.txt" &
pids+=($!)
LC_ALL=C vmstat -n -t 1 >"$out/vmstat.txt" &
pids+=($!)

while true; do
  now="$(date +%s.%N)"
  for port in 9102 9103 9104 9105 9106 9107; do
    curl -s --max-time 0.5 "http://127.0.0.1:$port/metrics" 2>/dev/null \
      | grep -E "$pattern" | sed "s/^/$now $port /"
  done >>"$out/metrics.txt"
  sleep 1
done
