#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Summarizes what tools/sample.sh recorded during a bench run (phase 12, PR 5).

    python3 tools/analyze.py <sample-dir>

Two windows are read from the voting server's own counters: the commitment window (from the first to the
last change of `commitments_received_total`) and the ballot window (`ballots_received_total`). For each:

- arrivals per second;
- the worker's queue: largest `queue_depth` and `pending_age_seconds` of the job kind (sampled by the worker
  every 5 s);
- means over the window from histogram sums and counts: the worker's job (`job_duration_seconds`), the proof
  check alone (`*_verify_seconds`), the voting server's answer to the submission and to the status queries,
  and (when the server exports them) the submission's recording and its wait for the decision;
- CPU per process (pidstat, percent of one core) and the machine's run queue, CPU use and swap (vmstat).

Prints Markdown. Only aggregates: the metrics carry no voter value (docs/METRICS.md).
"""

import re
import sys
from collections import defaultdict
from datetime import datetime
from pathlib import Path

LINE = re.compile(r'^(\S+) (\d+) ([a-z_]+)(\{[^}]*\})? (\S+)$')


def read_metrics(path):
    """{(port, name, labels): [(t, value)]}, in time order."""
    series = defaultdict(list)
    for line in path.read_text().splitlines():
        m = LINE.match(line)
        if not m:
            continue
        t, port, name, labels, value = m.groups()
        series[(port, name, labels or '')].append((float(t), float(value)))
    return series


def window(points):
    """(first, last) time the counter changed, or None."""
    changes = [t for (t, v), (_, prev) in zip(points[1:], points) if v != prev]
    return (changes[0] - 1.0, changes[-1]) if changes else None


def at(points, t):
    """The counter's last value at or before t (0 before the first sample)."""
    value = 0.0
    for ts, v in points:
        if ts > t:
            break
        value = v
    return value


def delta(points, lo, hi):
    return at(points, hi) - at(points, lo)


def mean_over(series, port, name, labels, lo, hi):
    """Mean of a histogram over [lo, hi] from its _sum and _count; None if nothing was observed."""
    s = series.get((port, f'{name}_sum', labels), [])
    c = series.get((port, f'{name}_count', labels), [])
    n = delta(c, lo, hi)
    return (delta(s, lo, hi) / n, int(n)) if n > 0 else (None, 0)


def max_over(points, lo, hi):
    vals = [v for t, v in points if lo <= t <= hi]
    return max(vals) if vals else None


def read_vmstat(path):
    """[(t, row dict)] from `vmstat -n -t 1`."""
    rows, header = [], None
    for line in path.read_text().splitlines():
        parts = line.split()
        if parts and parts[0] == 'r':
            header = parts[:-1]  # the last header word is the time zone
            continue
        if not header or len(parts) < len(header) + 2 or not parts[0].isdigit():
            continue
        t = datetime.strptime(f'{parts[-2]} {parts[-1]}', '%Y-%m-%d %H:%M:%S').timestamp()
        rows.append((t, dict(zip(header, map(int, parts[:len(header)])))))
    return rows


def read_cpu(path, day):
    """[(t, command, %CPU)] from `pidstat -u -h`; its times have no date, `day` gives it."""
    rows = []
    for line in path.read_text().splitlines():
        parts = line.split()
        if len(parts) < 9 or parts[0].startswith('#') or not re.match(r'^\d\d:\d\d:\d\d$', parts[0]):
            continue
        t = datetime.strptime(f'{day} {parts[0]}', '%Y-%m-%d %H:%M:%S').timestamp()
        rows.append((t, parts[-1], float(parts[-3])))
    return rows


def fmt_ms(value):
    return '–' if value is None else f'{value * 1000:,.1f}'.replace(',', ' ')


def main():
    if len(sys.argv) != 2:
        sys.exit('usage: analyze.py <sample-dir>')
    d = Path(sys.argv[1])
    series = read_metrics(d / 'metrics.txt')
    vm = read_vmstat(d / 'vmstat.txt')
    day = datetime.fromtimestamp(vm[0][0]).strftime('%Y-%m-%d') if vm else None
    cpu = read_cpu(d / 'cpu.txt', day) if day else []

    for kind, counter, route, status, job, verify in [
        ('Taahhütler', 'commitments_received_total', '/v1/commitments', '/v1/commitments/status',
         'verify_commitment', 'commitment_verify_seconds'),
        ('Oylar', 'ballots_received_total', '/v1/ballots', '/v1/ballots/status',
         'verify_ballot', 'ballot_verify_seconds'),
    ]:
        w = window(series.get(('9102', counter, ''), []))
        if not w:
            print(f'## {kind}: no data\n')
            continue
        lo, hi = w
        received = delta(series[('9102', counter, '')], lo, hi)
        # The verification histogram carries the profile label; take whichever has data.
        vmean, vn = None, 0
        for (port, name, labels) in series:
            if port == '9103' and name == f'{verify}_count':
                vmean, vn = mean_over(series, '9103', verify, labels, lo, hi)
                if vn:
                    break
        jmean, jn = mean_over(series, '9103', 'job_duration_seconds', f'{{job="{job}"}}', lo, hi)
        smean, sn = mean_over(series, '9102', 'http_request_seconds',
                              f'{{service="voting-server",route="{route}"}}', lo, hi)
        qmean, qn = mean_over(series, '9102', 'http_request_seconds',
                              f'{{service="voting-server",route="{status}"}}', lo, hi)
        depth = max_over(series.get(('9103', 'queue_depth', f'{{job="{job}"}}'), []), lo, hi)
        age = max_over(series.get(('9103', 'pending_age_seconds', f'{{job="{job}"}}'), []), lo, hi)

        print(f'## {kind}: {hi - lo:.0f} s, {received:.0f} received ({received / (hi - lo):.1f}/s)\n')
        print('| Ölçüm | Değer |')
        print('|---|---:|')
        print(f'| İşçi kuyruğu: en çok iş / en eski işin yaşı | {depth:.0f} / {age:.0f} s |'
              if depth is not None else '| İşçi kuyruğu | – |')
        print(f'| İşçinin işi, ortalama (n) | {fmt_ms(jmean)} ms ({jn}) |')
        print(f'| Yalnızca ispat denetimi, ortalama (n) | {fmt_ms(vmean)} ms ({vn}) |')
        print(f'| Sunucunun gönderim cevabı, ortalama (n) | {fmt_ms(smean)} ms ({sn}) |')
        print(f'| Sunucunun durum cevabı, ortalama (n) | {fmt_ms(qmean)} ms ({qn}) |')
        # Added in phase 12 PR 5 (voting server): the submission split into recording and waiting.
        label = 'commitment' if job == 'verify_commitment' else 'ballot'
        rmean, rn = mean_over(series, '9102', 'submission_record_seconds', f'{{kind="{label}"}}', lo, hi)
        if rn:
            print(f'| Gönderimin kaydı (işleyicinin başından commit\'e), ortalama (n) | {fmt_ms(rmean)} ms ({rn}) |')
            for result, text in [('decided', 'karar geldi'), ('timeout', 'süre doldu')]:
                wmean, wn = mean_over(series, '9102', 'decision_wait_seconds',
                                      f'{{kind="{label}",result="{result}"}}', lo, hi)
                print(f'| Karar beklemesi, {text}: ortalama (n) | {fmt_ms(wmean)} ms ({wn}) |')

        rows = [r for t, r in vm if lo <= t <= hi]
        if rows:
            n = len(rows)
            avg = lambda k: sum(r[k] for r in rows) / n  # noqa: E731
            print(f'| Makine: çalışmaya hazır iş parçacığı (r), ortalama / en çok | {avg("r"):.1f} / '
                  f'{max(r["r"] for r in rows)} |')
            print(f'| Makine: CPU kullanıcı + sistem / boşta / G/Ç bekleme, % | {avg("us") + avg("sy"):.0f} / '
                  f'{avg("id"):.0f} / {avg("wa"):.0f} |')
            print(f'| Makine: takas girişi / çıkışı (si / so), KB/s ortalama | {avg("si"):.0f} / {avg("so"):.0f} |')
        per = defaultdict(list)
        for t, command, pct in cpu:
            if lo <= t <= hi:
                per[command].append(pct)
        span = max(1, round(hi - lo))
        for command, vals in sorted(per.items(), key=lambda kv: -sum(kv[1])):
            # pidstat prints a process only in seconds it ran: the mean is over the whole window.
            print(f'| CPU `{command}` (bir çekirdeğin %), pencere ortalaması / en çok | '
                  f'{sum(vals) / span:.0f} / {max(vals):.0f} |')
        print()


if __name__ == '__main__':
    main()
