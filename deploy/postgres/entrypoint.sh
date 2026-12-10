#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Runs as root before the image's own entrypoint. Compose mounts the password files with the host owner and
# mode 600, so the postgres user (which runs the init scripts) cannot read them. On the FIRST start only
# (empty data directory), copy the two role passwords to a tmpfs, owned by postgres and mode 400;
# 01-init.sh deletes them after use. The superuser password is read by the image's entrypoint as root.
set -eu

if [ ! -s "${PGDATA:-/var/lib/postgresql/18/docker}/PG_VERSION" ]; then
  chown postgres:postgres /run/zkv-init
  for name in voting_db_password edevlet_db_password; do
    install -o postgres -g postgres -m 0400 "/run/secrets/$name" "/run/zkv-init/$name"
  done
fi

exec docker-entrypoint.sh "$@"
