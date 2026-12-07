#!/usr/bin/env bash
# Checks the Rust program in containers: formatting, clippy with warnings as errors, tests
# against a real PostgreSQL, a real database outage, and a search of every log for secrets.
# Needs only Docker.
#
#   ./tests/rust.sh              everything above
#   ./tests/rust.sh <filter>     only the format check, clippy and tests matching <filter>
#   FIX=1 ./tests/rust.sh        formats the code first instead of only checking it
set -uo pipefail
cd "$(dirname "$0")/.."

IMAGE="rust:$(sed -n 's/^channel = "\(.*\)"/\1/p' app/rust-toolchain.toml)-slim"
COMPOSE=(docker compose -f tests/compose.rust.yaml --profile edge)
NETWORK=xeb-rust-test
status=0
fail() { echo "FAIL: $*" >&2; status=1; }

# Throwaway values, used only by this test database.
export XEB_TEST_ADMIN_USER=test_admin XEB_TEST_ADMIN_PASSWORD=test-only-admin-password
export XEB_TEST_APP_USER=xeb_app XEB_TEST_APP_PASSWORD=test-only-app-password

# Everything the tests use as a secret or as user data. None of it may appear in any log.
SECRETS=(
    test-only-encryption-key-0123456789abcdef
    test-only-hash-key-0123456789abcdefghijkl
    a-completely-different-key-0123456789ab
    forced-wrong-key-5e4d3c2b1a09f8e7d6c5b4a3
    "$XEB_TEST_APP_PASSWORD" "$XEB_TEST_ADMIN_PASSWORD" wrong-password-7c1d9e
    21520579 777777001 4242424242
    3f9a7c1e5b2d4086a1c7e9d3f5b82460 forced-link-9d8c7b6a5f4e3d2c1b0a
    reason-text-that-must-stay-private-6a2f
)

WORK="$(mktemp -d)"
chmod 777 "$WORK"
mkdir -p "$WORK/logs" "$WORK/signals"
chmod 777 "$WORK/logs" "$WORK/signals"
cleanup() { "${COMPOSE[@]}" down -v --remove-orphans >/dev/null 2>&1; rm -rf "$WORK"; }
trap cleanup EXIT
"${COMPOSE[@]}" down -v --remove-orphans >/dev/null 2>&1

"${COMPOSE[@]}" up -d --wait database >/dev/null || { echo "the test database did not start" >&2; exit 1; }
DATABASE_ID="$("${COMPOSE[@]}" ps -q database)"
if [ -n "$(docker port "$DATABASE_ID")" ]; then
    fail "the test database publishes a port: $(docker port "$DATABASE_ID")"
fi

# Runs a script in the Rust container, joined to the database's private network.
# Named volumes keep downloaded crates, the toolchain and build output between runs.
in_rust() {
    local script="$1"; shift
    docker run --rm --network "$NETWORK" \
        -v "$PWD/app:/app" \
        -v xeb-cargo:/usr/local/cargo/registry \
        -v xeb-rustup:/usr/local/rustup \
        -v xeb-target:/app/target \
        -v "$WORK/logs:/logs" -v "$WORK/signals:/signals" \
        -e FIX="${FIX:-}" -e XEB_LOG_DIR=/logs -e SIGNAL_DIR=/signals \
        -e TEST_DB_HOST=database -e TEST_DB_PORT=5432 \
        -e TEST_ADMIN_USER="$XEB_TEST_ADMIN_USER" -e TEST_ADMIN_PASSWORD="$XEB_TEST_ADMIN_PASSWORD" \
        -e XEB_DB_USER="$XEB_TEST_APP_USER" -e XEB_DB_PASSWORD="$XEB_TEST_APP_PASSWORD" \
        -w /app "$IMAGE" sh -euc "$script" sh "$@"
}

in_rust '
    if [ -n "${FIX:-}" ]; then cargo fmt; fi
    cargo fmt --check
    cargo clippy --all-targets --locked -- -D warnings
    cargo test --locked "$@"
    # Files made as root inside the container belong to the caller outside.
    chown -R --reference=/app/Cargo.toml /app/Cargo.lock 2>/dev/null || true
' "$@" 2>&1 | tee -a "$WORK/logs/program.log"
[ "${PIPESTATUS[0]}" -eq 0 ] || fail "format check, clippy or tests"

if [ "$#" -gt 0 ]; then
    echo "(filter given: skipping the outage test and the log search)"
    exit "$status"
fi

# --- A real outage: stop the database while a test holds a connection pool, then start it. ---
wait_for_file() {
    for _ in $(seq 1 240); do [ -e "$1" ] && return 0; sleep 0.5; done
    echo "timed out waiting for $1" >&2; return 1
}
in_rust 'cargo test --locked --test failures -- --ignored --exact outage_is_reported_and_the_program_recovers --nocapture' \
    >"$WORK/logs/outage.log" 2>&1 &
OUTAGE=$!
if wait_for_file "$WORK/signals/ready"; then
    "${COMPOSE[@]}" stop database >/dev/null
    touch "$WORK/signals/stopped"
    wait_for_file "$WORK/signals/errors-seen" || fail "the program never reported the outage"
    "${COMPOSE[@]}" start database >/dev/null
    "${COMPOSE[@]}" up -d --wait database >/dev/null
    touch "$WORK/signals/started"
else
    fail "the outage test never became ready"
fi
wait "$OUTAGE" || { fail "the outage test"; tail -n 25 "$WORK/logs/outage.log" >&2; }

# --- The visitor's address through real nginx. ---
# The test runs the program in the test container (alias `program`); nginx starts once it is up.
docker run --rm --network "$NETWORK" --network-alias program \
    -v "$PWD/app:/app" -v xeb-cargo:/usr/local/cargo/registry -v xeb-rustup:/usr/local/rustup \
    -v xeb-target:/app/target -v "$WORK/signals:/signals" \
    -e SIGNAL_DIR=/signals -e TEST_DB_HOST=database -e TEST_DB_PORT=5432 \
    -e TEST_ADMIN_USER="$XEB_TEST_ADMIN_USER" -e TEST_ADMIN_PASSWORD="$XEB_TEST_ADMIN_PASSWORD" \
    -e XEB_DB_USER="$XEB_TEST_APP_USER" -e XEB_DB_PASSWORD="$XEB_TEST_APP_PASSWORD" \
    -e XEB_NGINX_TRUSTING=nginx-trusting:80 -e XEB_NGINX_UNTRUSTING=nginx-untrusting:80 \
    -w /app "$IMAGE" cargo test --locked --test web_address -- --ignored --nocapture \
    >"$WORK/logs/address.log" 2>&1 &
ADDRESS=$!
if wait_for_file "$WORK/signals/address-ready"; then
    "${COMPOSE[@]}" up -d nginx-trusting nginx-untrusting >/dev/null 2>&1
    touch "$WORK/signals/address-nginx-up"
fi
wait "$ADDRESS" || { fail "the address test"; tail -n 25 "$WORK/logs/address.log" >&2; }
"${COMPOSE[@]}" logs --no-log-prefix nginx-trusting nginx-untrusting >"$WORK/logs/nginx.log" 2>&1

# --- Search every log for secrets and user data. ---
"${COMPOSE[@]}" logs --no-log-prefix database >"$WORK/logs/database.log" 2>&1
lines=$(wc -l <"$WORK/logs/database.log")
errors=$(grep -c 'ERROR' "$WORK/logs/database.log")
echo "log search: $lines database log lines, $errors of them errors; $(wc -l <"$WORK/logs/program.log") program log lines"
[ "$errors" -gt 0 ] || fail "no errors reached the database log, so the search proves nothing"
for secret in "${SECRETS[@]}"; do
    if grep -rqF -- "$secret" "$WORK/logs"; then
        fail "a secret or user value appears in a log: $secret (in $(grep -rlF -- "$secret" "$WORK/logs" | xargs -n1 basename | tr '\n' ' '))"
    fi
done
[ "$status" -eq 0 ] && echo "no key, password, user ID, link ID or ban reason appears in any log"
exit "$status"
