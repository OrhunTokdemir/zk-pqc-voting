#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# First-start initialisation (runs once, as the postgres user, when the data volume is created):
# two databases with two owners. The voting role cannot connect to the e-Devlet database and vice versa.
# Passwords are read by psql itself (\set … `cat …`), so they never appear on a command line, and statement
# logging is switched off for this session so a failing statement cannot write a password to the log.
set -euo pipefail

dir=/run/zkv-init

psql -v ON_ERROR_STOP=1 --no-psqlrc --quiet --username "$POSTGRES_USER" --dbname postgres \
  --set voting_db="$VOTING_DB_NAME" --set edevlet_db="$EDEVLET_DB_NAME" <<'SQL'
SET log_statement = 'none';
SET log_min_error_statement = 'panic';
\set voting_pw `cat /run/zkv-init/voting_db_password`
\set edevlet_pw `cat /run/zkv-init/edevlet_db_password`

CREATE ROLE voting LOGIN PASSWORD :'voting_pw';
CREATE ROLE edevlet LOGIN PASSWORD :'edevlet_pw';
\unset voting_pw
\unset edevlet_pw

CREATE DATABASE :"voting_db" OWNER voting;
CREATE DATABASE :"edevlet_db" OWNER edevlet;
REVOKE ALL ON DATABASE :"voting_db" FROM PUBLIC;
REVOKE ALL ON DATABASE :"edevlet_db" FROM PUBLIC;

\connect :voting_db
REVOKE ALL ON SCHEMA public FROM PUBLIC;
ALTER SCHEMA public OWNER TO voting;

\connect :edevlet_db
REVOKE ALL ON SCHEMA public FROM PUBLIC;
ALTER SCHEMA public OWNER TO edevlet;
SQL

# The copies on the tmpfs are no longer needed.
rm -f -- "$dir/voting_db_password" "$dir/edevlet_db_password"
