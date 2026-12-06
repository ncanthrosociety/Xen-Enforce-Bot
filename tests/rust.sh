#!/usr/bin/env bash
# Checks the Rust program in containers: formatting, clippy with warnings as errors, then
# tests against a real PostgreSQL. Needs only Docker.
# Usage: ./tests/rust.sh [extra cargo test arguments]
# FIX=1 ./tests/rust.sh   formats the code first instead of only checking it
set -euo pipefail
cd "$(dirname "$0")/.."

IMAGE="rust:$(sed -n 's/^channel = "\(.*\)"/\1/p' app/rust-toolchain.toml)-slim"
NETWORK=xeb-rust-test
DATABASE=xeb-rust-test-db

# Throwaway values, used only by this test database.
ADMIN_USER=test_admin
ADMIN_PASSWORD=test-only-admin-password
APP_USER=xeb_app
APP_PASSWORD=test-only-app-password

cleanup() { docker rm -f "$DATABASE" >/dev/null 2>&1 || true; docker network rm "$NETWORK" >/dev/null 2>&1 || true; }
trap cleanup EXIT
cleanup
docker network create "$NETWORK" >/dev/null

# Data lives in memory, so every run starts empty and nothing is left behind.
docker run -d --name "$DATABASE" --network "$NETWORK" \
    -e POSTGRES_USER="$ADMIN_USER" -e POSTGRES_PASSWORD="$ADMIN_PASSWORD" -e POSTGRES_DB=xeb \
    -e XEB_DB_USER="$APP_USER" -e XEB_DB_PASSWORD="$APP_PASSWORD" \
    -v "$PWD/app/db-init:/docker-entrypoint-initdb.d:ro" \
    --tmpfs /var/lib/postgresql \
    postgres:18.7-alpine >/dev/null

# The first-time setup server does not listen on TCP, so a TCP answer means it has finished.
for _ in $(seq 1 60); do
    docker exec "$DATABASE" pg_isready -q -h 127.0.0.1 -U "$ADMIN_USER" && break
    sleep 1
done
docker exec "$DATABASE" pg_isready -q -h 127.0.0.1 -U "$ADMIN_USER" || { echo "the test database did not start" >&2; exit 1; }

# Named volumes keep downloaded crates, the toolchain and build output between runs.
docker run --rm --network "$NETWORK" \
    -v "$PWD/app:/app" \
    -v xeb-cargo:/usr/local/cargo/registry \
    -v xeb-rustup:/usr/local/rustup \
    -v xeb-target:/app/target \
    -e FIX="${FIX:-}" \
    -e TEST_DB_HOST="$DATABASE" -e TEST_DB_PORT=5432 \
    -e TEST_ADMIN_USER="$ADMIN_USER" -e TEST_ADMIN_PASSWORD="$ADMIN_PASSWORD" \
    -e XEB_DB_USER="$APP_USER" -e XEB_DB_PASSWORD="$APP_PASSWORD" \
    -w /app "$IMAGE" sh -euc '
        if [ -n "${FIX:-}" ]; then cargo fmt; fi
        cargo fmt --check
        cargo clippy --all-targets --locked -- -D warnings
        cargo test --locked "$@"
        # Files made as root inside the container belong to the caller outside.
        chown -R --reference=/app/Cargo.toml /app/Cargo.lock 2>/dev/null || true
    ' sh "$@"
