#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Samples a running measurement twice a second (phase 14, PR 4). round.sh starts it; phase 12's tool of the same
# name is its origin.
#
#   tools/sample.sh <out-dir>
#
# Writes into <out-dir>:
#   metrics.txt  "<unix s> <port> <metric line>": the voting server's (9102) and the worker's (9103) metrics
#                (loopback /metrics only; no voter value in them by design, docs/METRICS.md)
#   waits.txt    "<unix s>|<state>|<wait type>|<wait event>|<sessions>": what the voting database's sessions wait
#                for, from pg_stat_activity. Counts per wait event only: no query text, no row, no session id
#   wal.txt      "<unix s>|<records>|<full page images>|<bytes>|<times the WAL buffers were full>|<WAL writes>|
#                <WAL fsyncs>|<checkpoints>": Postgres's own counters
#   rtt.txt      "<unix s>|<connect ms>|<first answer ms>|<round trip ms>": one round trip to Postgres, ten times a
#                second, without logging in (rtt.py)
#   heat.txt     "<unix s>|<processor °C>|<mean MHz of the cores>|<times the package was throttled, since boot>|
#                <power mode>", once a second
#   vmstat.txt   whole-machine CPU and run queue, with a time stamp
#   cpu.txt      pidstat: CPU per process (Postgres is inside Docker; under Docker Desktop it is part of
#                "qemu-system-x86")
set -uo pipefail

out="${1:?usage: sample.sh <out-dir>}"
mkdir -p "$out"
container="${PG_CONTAINER:-zk-pqc-voting-postgres-1}"

pattern='^(queue_depth|pending_age_seconds|job_duration_seconds_(sum|count)|job_phase_seconds_(sum|count)|job_retries_total|commitments_decided_total|ballots_decided_total|commitments_received_total|ballots_received_total|submission_record_seconds_(sum|count)|decision_wait_seconds_(sum|count))'

pids=()
app="zkv-sample-$$"
cleanup() {
  # Ending `docker exec` leaves its psql running inside the container: Postgres ends this script's own sessions.
  docker exec "$container" psql -U postgres -d voting -At -q \
    -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE application_name = '$app'" >/dev/null 2>&1
  kill "${pids[@]}" 2>/dev/null
  wait 2>/dev/null
}
trap cleanup EXIT
trap 'exit 0' INT TERM

LC_ALL=C vmstat -n -t 1 >"$out/vmstat.txt" &
pids+=($!)
LC_ALL=C pidstat -u -h -C 'voting-server|verifier-worke|edevlet-mock|relay-mock|ohttp-gateway|devtool|qemu-system-x86' 1 \
  > >(grep --line-buffered -v '^Linux ' >"$out/cpu.txt") &
pids+=($!)  # pidstat's first line names the machine: left out

# One psql session per file, inside the container over its local socket (no password on the way).
psql=(docker exec -i -e PGAPPNAME="$app" "$container" psql -U postgres -d voting -At -F '|' -q)
"${psql[@]}" >"$out/waits.txt" 2>"$out/waits.err" <<'SQL' &
SELECT round(extract(epoch FROM clock_timestamp()), 3), state, coalesce(wait_event_type, 'CPU'),
       coalesce(wait_event, '-'), count(*)
  FROM pg_stat_activity
 WHERE datname = 'voting' AND backend_type = 'client backend' AND pid <> pg_backend_pid()
   AND state <> 'idle'
 GROUP BY 2, 3, 4
\watch i=0.1
SQL
pids+=($!)
"${psql[@]}" >"$out/wal.txt" 2>"$out/wal.err" <<'SQL' &
SELECT round(extract(epoch FROM clock_timestamp()), 3), w.wal_records, w.wal_fpi, w.wal_bytes, w.wal_buffers_full,
       (SELECT sum(writes) FROM pg_stat_io WHERE object = 'wal'),
       (SELECT sum(fsyncs) FROM pg_stat_io WHERE object = 'wal'),
       (SELECT num_timed + num_requested FROM pg_stat_checkpointer)
  FROM pg_stat_wal w
\watch i=1
SQL
pids+=($!)

python3 "$(dirname "${BASH_SOURCE[0]}")/rtt.py" >"$out/rtt.txt" 2>/dev/null &
pids+=($!)

zone=""
for t in /sys/class/thermal/thermal_zone*/type; do
  if [[ "$(cat "$t")" == x86_pkg_temp ]]; then zone="${t%type}temp"; fi
done
while true; do
  mhz="$(awk '{ s += $1 } END { printf "%d", s / NR / 1000 }' /sys/devices/system/cpu/cpu[0-9]*/cpufreq/scaling_cur_freq)"
  printf '%s|%s|%s|%s|%s\n' "$(date +%s.%3N)" "$(( $(cat "$zone" 2>/dev/null || echo 0) / 1000 ))" "$mhz" \
    "$(cat /sys/devices/system/cpu/cpu0/thermal_throttle/package_throttle_count 2>/dev/null)" \
    "$(cat /sys/firmware/acpi/platform_profile 2>/dev/null)"
  sleep 1
done >"$out/heat.txt" &
pids+=($!)

while true; do
  now="$(date +%s.%N)"
  for port in 9102 9103; do
    curl -s --max-time 0.4 "http://127.0.0.1:$port/metrics" 2>/dev/null \
      | grep -E "$pattern" | sed "s/^/$now $port /"
  done >>"$out/metrics.txt"
  sleep 0.5
done
