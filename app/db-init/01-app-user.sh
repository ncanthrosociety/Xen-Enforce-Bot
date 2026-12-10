#!/bin/sh
# Creates the account the program connects as. It is an ordinary account: it owns its
# database's contents but cannot change server settings, so it cannot switch logging back on.
# Runs once, when the database is first created, with the administrator's rights.
set -eu
: "${XEB_DB_USER:?XEB_DB_USER is not set}"
: "${XEB_DB_PASSWORD:?XEB_DB_PASSWORD is not set}"

# Passed as psql variables and quoted by psql, so the values never become SQL text by hand.
psql -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "$POSTGRES_DB" \
    -v app_user="$XEB_DB_USER" -v app_password="$XEB_DB_PASSWORD" -v app_db="$POSTGRES_DB" <<'SQL'
CREATE ROLE :"app_user" LOGIN PASSWORD :'app_password' NOSUPERUSER NOCREATEDB NOCREATEROLE;
GRANT ALL ON DATABASE :"app_db" TO :"app_user";
GRANT ALL ON SCHEMA public TO :"app_user";
SQL
