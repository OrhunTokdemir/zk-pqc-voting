#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""How long one round trip to Postgres takes from this machine, without logging in.

    python3 tools/rtt.py [--every SECONDS] [--count N]

Each probe opens a connection and asks for encryption twice, first TLS and then GSSAPI; the server answers each
question with one byte ("N", no). The first answer includes the start of a backend process; the second is one bare
round trip: the network path (under Docker Desktop: its proxy and the virtual machine) and the scheduling of the
processes on it. No user name, password or query is sent.

Prints "<unix s>|<connect ms>|<first answer ms>|<round trip ms>" per probe; with --count, a summary at the end.
"""

import argparse
import socket
import statistics
import struct
import time

SSL_REQUEST = struct.pack('!II', 8, 80877103)
GSS_REQUEST = struct.pack('!II', 8, 80877104)


def probe(port):
    t0 = time.perf_counter()
    with socket.create_connection(('127.0.0.1', port), timeout=5) as s:
        s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        t1 = time.perf_counter()
        s.sendall(SSL_REQUEST)
        s.recv(1)
        t2 = time.perf_counter()
        s.sendall(GSS_REQUEST)
        s.recv(1)
        t3 = time.perf_counter()
    return [1000 * x for x in (t1 - t0, t2 - t1, t3 - t2)]


def main():
    p = argparse.ArgumentParser()
    p.add_argument('--every', type=float, default=0.1)
    p.add_argument('--count', type=int, default=0)
    p.add_argument('--port', type=int, default=5432)
    a = p.parse_args()
    trips = []
    while not a.count or len(trips) < a.count:
        try:
            row = probe(a.port)
        except OSError:
            time.sleep(a.every)
            continue
        trips.append(row[2])
        print(f'{time.time():.3f}|' + '|'.join(f'{x:.3f}' for x in row), flush=True)
        time.sleep(a.every)
    q = statistics.quantiles(trips, n=10)
    print(f'# round trip, ms: median {statistics.median(trips):.3f}, p90 {q[8]:.3f}, worst {max(trips):.3f}')


if __name__ == '__main__':
    main()
