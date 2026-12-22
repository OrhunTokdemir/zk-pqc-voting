#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Compares measured runs (phase 14, PR 4): one column per run folder that round.sh wrote.

    python3 tools/compare.py [--job ballot|commitment] <run folder>...

Prints Markdown: the decisions' percentiles as the fake voters saw them (summary.json), the worker's mean time
per step (summary.json, from its own metrics), the wait for the decision and the rate in the busy window
(metrics.txt), what Postgres's sessions waited for (waits.txt), its WAL work (wal.txt) and the machine's CPU
(vmstat.txt). The busy window of a job kind runs from the first to the last change of the voting server's
counter of received submissions. Only aggregates; no voter value is in any of the files.
"""

import json
import re
import sys
from collections import Counter, defaultdict
from datetime import datetime
from pathlib import Path

LINE = re.compile(r'^(\S+) (\d+) ([a-z_]+)(\{[^}]*\})? (\S+)$')
STEPS = ['take', 'read', 'verify', 'sign', 'decide', 'commit']


def fmt(x, digits=1):
    return '–' if x is None else f'{x:.{digits}f}'.replace('.', ',')


def read_series(path):
    """{(port, name, labels): [(t, value)]} in time order."""
    series = defaultdict(list)
    for line in path.read_text().splitlines():
        m = LINE.match(line)
        if m:
            t, port, name, labels, value = m.groups()
            series[(port, name, labels or '')].append((float(t), float(value)))
    return series


def at(points, t):
    value = 0.0
    for ts, v in points:
        if ts > t:
            break
        value = v
    return value


def window(points):
    """From just before the counter's first change to its last change."""
    changes = [(p, t) for (t, v), (p, prev) in zip(points[1:], points) if v != prev]
    return (changes[0][0], changes[-1][1]) if changes else None


def mean(series, port, name, labels, lo, hi):
    n = at(series[(port, f'{name}_count', labels)], hi) - at(series[(port, f'{name}_count', labels)], lo)
    s = at(series[(port, f'{name}_sum', labels)], hi) - at(series[(port, f'{name}_sum', labels)], lo)
    return 1000 * s / n if n > 0 else None


def run(folder, job):
    """One run's rows: [(label, text)]."""
    d = Path(folder)
    summary = json.loads((d / 'summary.json').read_text())
    info = json.loads((d / 'run.json').read_text())
    services = info['services']
    pg = services['postgres']
    rows = [
        ('Seçmen / profil', f"{summary['voters']} / {summary['proof_profile']}"),
        ('İşçinin aynı anda yaptığı iş', str(services['verifier_concurrency'])),
        ('shared_buffers / wal_buffers / max_wal_size',
         ' / '.join(pg.get(k, '–') for k in ('shared_buffers', 'wal_buffers', 'max_wal_size'))),
    ]
    st = summary['stages'].get(f'{job}_decision')
    for p in ('p50', 'p90', 'p95', 'p99', 'max', 'mean'):
        label = {'max': 'en kötü', 'mean': 'ortalama'}.get(p, p)
        rows.append((f'Karar, {label} (ms)', fmt(st[p]) if st else '–'))
    w = summary['stages'].get('request_wait')
    rows.append(("devtool'un istek sırası, ortalama (ms)", fmt(w['mean']) if w else '–'))

    steps = {s['step']: s for s in summary['worker_steps'] if s['job'] == f'verify_{job}'}
    jobs = steps['take']['jobs'] if 'take' in steps else 0
    names = {'take': 'alma', 'read': 'okuma', 'verify': 'ispat denetimi', 'sign': 'imza', 'decide': 'karar yazma',
             'commit': 'commit'}
    total = sum(s['seconds'] for s in steps.values())
    for s in STEPS:
        rows.append((f'İşçi, {names[s]} (ms/iş)', fmt(1000 * steps[s]['seconds'] / jobs, 2) if s in steps else '–'))
    rows.append(('İşçi, işin toplamı (ms)', fmt(1000 * total / jobs, 2) if jobs else '–'))

    series = read_series(d / 'metrics.txt')
    counter = {'ballot': 'ballots', 'commitment': 'commitments'}[job]
    span = window(series[('9102', f'{counter}_received_total', '')])
    if not span:
        return rows
    lo, hi = span
    received = at(series[('9102', f'{counter}_received_total', '')], hi)
    rows.append(('Geliş hızı (1/s)', fmt(received / (hi - lo))))
    # The last decisions come a little after the last submission.
    record = mean(series, '9102', 'submission_record_seconds', f'{{kind="{job}"}}', lo, hi + 2)
    wait = mean(series, '9102', 'decision_wait_seconds', f'{{kind="{job}",result="decided"}}', lo, hi + 2)
    rows.append(('Sunucu, gönderimin kaydı (ms)', fmt(record)))
    rows.append(('Sunucu, karar beklemesi (ms)', fmt(wait)))
    if wait is not None and jobs:
        # The wait ends with the job: what is left of it is the time in the queue (and the notification's way).
        rows.append(('Kuyrukta bekleme, türetilen (ms)', fmt(max(0.0, wait - 1000 * total / jobs))))
    depth = [v for t, v in series[('9103', 'queue_depth', f'{{job="verify_{job}"}}')] if lo <= t <= hi]
    rows.append(('Kuyruk, en çok iş (5 s’de bir örnek)', fmt(max(depth), 0) if depth else '–'))
    retries = sum(p[-1][1] for (port, name, _), p in series.items() if name == 'job_retries_total' and p)
    rows.append(('Yeniden denenen iş', fmt(retries, 0)))

    # What the busy sessions of the voting database waited for: mean sessions per wait event.
    samples, waits = set(), Counter()
    for line in (d / 'waits.txt').read_text().splitlines():
        parts = line.split('|')
        if len(parts) != 5 or not lo <= float(parts[0]) <= hi:
            continue
        samples.add(parts[0])
        state = 'işlemde boşta' if parts[1].startswith('idle in transaction') else f'{parts[2]}:{parts[3]}'
        waits[state] += int(parts[4])
    if samples:
        # A sample without any busy session leaves no line: the query runs ten times a second.
        n = max(len(samples), round((hi - lo) * 10 * 0.9))
        top = ', '.join(f'{k} {fmt(v / n, 2)}' for k, v in waits.most_common(7))
        rows.append(('Oturumların beklediği (ortalama oturum)', top))

    if (d / 'rtt.txt').exists():
        trips = sorted(float(x.split('|')[3]) for x in (d / 'rtt.txt').read_text().splitlines()
                       if x.count('|') == 3 and lo <= float(x.split('|')[0]) <= hi)
        if trips:
            rows.append(('Postgres’e bir gidiş geliş, ortanca / p90 (ms)',
                         f'{fmt(trips[len(trips) // 2], 2)} / {fmt(trips[int(len(trips) * 0.9)], 2)}'))

    if (d / 'heat.txt').exists():
        heat = [x.split('|') for x in (d / 'heat.txt').read_text().splitlines() if x.count('|') == 4]
        heat = [x for x in heat if lo <= float(x[0]) <= hi]
        if heat:
            rows.append(('İşlemci: en yüksek °C / ortalama MHz / güç modu',
                         f'{max(int(x[1]) for x in heat)} / {round(sum(int(x[2]) for x in heat) / len(heat))} / {heat[-1][4]}'))

    wal = [list(map(float, x.split('|'))) for x in (d / 'wal.txt').read_text().splitlines() if x.count('|') == 7]
    inside = [r for r in wal if lo - 1 <= r[0] <= hi + 1]
    if len(inside) > 1:
        a, b = inside[0], inside[-1]
        s = b[0] - a[0]
        rows.append(('WAL: MB/s, fsync/s', f'{fmt((b[3] - a[3]) / 1e6 / s, 2)}, {fmt((b[6] - a[6]) / s, 0)}'))
        rows.append(('WAL: tam sayfa, tampon dolması, checkpoint',
                     f'{b[2] - a[2]:.0f}, {b[4] - a[4]:.0f}, {b[7] - a[7]:.0f}'))
    busy = []
    header = None
    for line in (d / 'vmstat.txt').read_text().splitlines():
        parts = line.split()
        if parts and parts[0] == 'r':
            header = parts[:-1]
        elif header and len(parts) >= len(header) + 2 and parts[0].isdigit():
            t = datetime.strptime(f'{parts[-2]} {parts[-1]}', '%Y-%m-%d %H:%M:%S').timestamp()
            if lo <= t <= hi:
                busy.append(100 - int(parts[header.index('id')]))
    rows.append(('Makinenin işlemcisi (%)', fmt(sum(busy) / len(busy), 0) if busy else '–'))
    return rows


def main():
    args = sys.argv[1:]
    job = 'ballot'
    if args[:1] == ['--job']:
        job, args = args[1], args[2:]
    if job not in ('ballot', 'commitment') or not args:
        sys.exit(__doc__)
    columns = [(Path(a).name, dict(run(a, job))) for a in args]
    labels = []
    for _, c in columns:
        labels += [k for k in c if k not in labels]
    print(f"| {'Oylar' if job == 'ballot' else 'Taahhütler'} | " + ' | '.join(n for n, _ in columns) + ' |')
    print('|---|' + '---:|' * len(columns))
    for k in labels:
        print(f'| {k} | ' + ' | '.join(c.get(k, '–') for _, c in columns) + ' |')


if __name__ == '__main__':
    main()
