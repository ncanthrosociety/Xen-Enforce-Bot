#!/usr/bin/env bash
# Checks the Rust program in containers: formatting, clippy with warnings as errors, tests
# against a real PostgreSQL, a real database outage, the program behind nginx with a fake
# Telegram (outages, a kill, a member joining, verifying and running out of time, a mute and a
# blocked phrase), and a search of every log for secrets and user data.
# Needs only Docker.
#
#   ./tests/rust.sh              everything above
#   ./tests/rust.sh <filter>     only the format check, clippy and tests matching <filter>
#   FIX=1 ./tests/rust.sh        formats the code first instead of only checking it
set -uo pipefail
cd "$(dirname "$0")/.."

IMAGE="rust:$(sed -n 's/^channel = "\(.*\)"/\1/p' app/rust-toolchain.toml)-slim"
COMPOSE=(docker compose -f tests/compose.rust.yaml --profile edge --profile web)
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
    web-link-8f3b6a1c9d2e4075 tok-3c8e1f7a5d9b2046
    123456:test-bot-token-9f8e7d6c5b4a private-words-3b9d1e7a
    654321:test-stack-token-2a7c4e9b1d36 bot-words-5c1e9a7f2d64 777123456
    xetest-fail-join member-name-8d2f4a6c
    posted-words-4a8c2e6f zebra-quartz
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
    cargo clippy --all-targets --locked --features test-hooks -- -D warnings
    cargo test --locked "$@"
    # Again for the errors and panics, in a build that can be made to fail on purpose.
    cargo test --locked --features test-hooks --test bot_errors "$@"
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

# --- The web stack: pages, style sheets and logo through nginx; nothing else published. ---
if "${COMPOSE[@]}" build migrate >"$WORK/logs/build.log" 2>&1 \
    && "${COMPOSE[@]}" up -d --wait nginx >>"$WORK/logs/build.log" 2>&1; then
    docker run --rm --network "$NETWORK" -i python:3-alpine python -I - <<'PY' || fail "the pages through nginx"
import sys, urllib.error, urllib.request
def get(path):
    try:
        with urllib.request.urlopen("http://nginx:80" + path, timeout=15) as r:
            return r.status, r.headers, r.read()
    except urllib.error.HTTPError as e:
        return e.code, e.headers, e.read()
bad = []
def check(ok, what):
    if not ok:
        bad.append(what)
status, headers, body = get("/verify/index.php?actid=nope")
check(status == 200 and b"not valid" in body, "the page for an unknown link")
check(get("/")[0] == 200, "the root page")
for path, kind in (("/verify/xga.breathe.css", "text/css"), ("/verify/xga.nav.css", "text/css"),
                   ("/verify/xayrga.png", "image/png")):
    status, headers, body = get(path)
    check(status == 200 and headers.get_content_type() == kind and len(body) > 100, path)
check(get("/healthz")[0] == 200, "/healthz")
check(b"No activation ID" in get("/verify/verify.php")[2], "a GET of the form handler is sent back to the page")
for path in ("/etc/passwd", "/verify/../../etc/passwd", "/verify/index.php%00.php"):
    check(get(path)[0] in (400, 404), "a file path is refused: " + path)
print("through nginx:", "ok" if not bad else "FAILED: " + "; ".join(bad))
sys.exit(1 if bad else 0)
PY
    published="$(docker ps --filter "label=com.docker.compose.project=xeb-rust-test" --format '{{.Names}} {{.Ports}}' | grep -- '->' || true)"
    unexpected="$(printf '%s\n' "$published" | grep -v '^xeb-rust-test-nginx-1 127\.0\.0\.1:[0-9]*->80/tcp' | grep . || true)"
    [ -z "$unexpected" ] || fail "a port is published that should not be: $unexpected"
    if grep -nE '^\s*(root|alias|fastcgi_pass|index)\b' infrastructure/nginx/app.conf; then
        fail "app.conf serves files or runs PHP"
    fi
    # --- Requests that carry a link ID and a token, through every kind of failure. ---
    LINK=web-link-8f3b6a1c9d2e4075 TOKEN=tok-3c8e1f7a5d9b2046
    "${COMPOSE[@]}" exec -T database psql -q -U "$XEB_TEST_ADMIN_USER" -d xeb -v ON_ERROR_STOP=1 \
        -v ek=test-only-encryption-key-0123456789abcdef -v hk=test-only-hash-key-0123456789abcdefghijkl \
        -v link="$LINK" >/dev/null <<'SQL' || fail "seeding the link"
INSERT INTO verify (user_hash, user_enc, group_id, challenge_hash, created_at, expires_at)
VALUES (hmac('777777001', :'hk', 'sha256'),
        pgp_sym_encrypt('777777001', :'ek', 'cipher-algo=aes256, s2k-mode=1'), -1009999,
        hmac(:'link', :'hk', 'sha256'), extract(epoch from now())::bigint, 2000000000);
SQL
    probe() {
        docker run --rm --network "$NETWORK" -v "$PWD/tests/web_probe.py:/probe.py:ro" python:3-alpine \
            python -I /probe.py "$@"
    }
    expect() {   # expect <wanted status> <what> <probe arguments>
        local wanted="$1" what="$2"; shift 2
        local got; got="$(probe "$@")"
        [ "$(head -n1 <<<"$got")" = "$wanted" ] || fail "$what: wanted $wanted, got $(tr '\n' ' ' <<<"$got")"
        ! grep -q '^LEAK:' <<<"$got" || fail "$what shows internals: $(grep '^LEAK:' <<<"$got" | tr '\n' ' ')"
    }
    form="actid=$LINK&h-captcha-response=$TOKEN"
    expect 200 "the page for the link" GET "/verify/index.php?actid=$LINK"
    expect 200 "a refused token" POST /verify/verify.php "$form"
    expect 200 "a good token" POST /verify/verify.php "actid=$LINK&h-captcha-response=good-token"
    # Oversized and malformed requests are refused, whatever they carry.
    expect 413 "an oversized body" POST "/verify/verify.php?actid=$LINK" @3000000
    expect 414 "an oversized address" GET "/verify/index.php?actid=$LINK&x=$(head -c 20000 /dev/zero | tr '\0' a)"
    expect 200 "a malformed escape" GET "/verify/index.php?actid=%zz%ff%fe$LINK"
    expect 200 "an escaped NUL" GET "/verify/index.php?actid=$LINK%00"
    expect 200 "after those" GET /healthz
    # The program stopped: nginx answers, and what it logs must not hold the link or token.
    "${COMPOSE[@]}" stop web >/dev/null 2>&1
    expect 502 "the page with the program stopped" GET "/verify/index.php?actid=$LINK"
    expect 502 "a submission with the program stopped" POST /verify/verify.php "$form"
    "${COMPOSE[@]}" start web >/dev/null 2>&1
    for _ in $(seq 1 30); do [ "$(probe GET /healthz | head -n1)" = 200 ] && break; sleep 1; done
    expect 200 "the program started again" GET /healthz
    # The database stopped: the program stays up, says so, and recovers.
    "${COMPOSE[@]}" stop database >/dev/null 2>&1
    expect 503 "/healthz with the database stopped" GET /healthz
    expect 503 "the page with the database stopped" GET "/verify/index.php?actid=$LINK"
    expect 503 "a submission with the database stopped" POST /verify/verify.php "actid=$LINK&h-captcha-response=good-token"
    "${COMPOSE[@]}" start database >/dev/null 2>&1; "${COMPOSE[@]}" up -d --wait database >/dev/null 2>&1
    recovered=
    for _ in $(seq 1 60); do [ "$(probe GET /healthz | head -n1)" = 200 ] && recovered=1 && break; sleep 1; done
    [ -n "$recovered" ] || fail "/healthz did not recover after the database came back"
    expect 200 "the page after recovery" GET "/verify/index.php?actid=$LINK"
    # --- The bot in the running program: Telegram down, errors, an outage and a kill. ---
    bot() {
        docker run --rm --network "$NETWORK" -v "$PWD/tests/bot_probe.py:/probe.py:ro" python:3-alpine \
            python -I /probe.py "$@"
    }
    WEB_ID="$("${COMPOSE[@]}" ps -q web)"
    TELEGRAM_ID="$("${COMPOSE[@]}" ps -q telegram)"
    web_running() { [ "$(docker inspect -f '{{.State.Running}}' "$WEB_ID")" = true ]; }
    web_log() { docker logs "$WEB_ID" 2>&1; }
    pages_load() {   # pages_load <when>
        for _ in $(seq 1 30); do [ "$(probe GET /healthz | head -n1)" = 200 ] && break; sleep 1; done
        expect 200 "the page $1" GET "/verify/index.php?actid=$LINK"
    }
    # Containers are stopped and started directly: Compose would start their dependencies too.
    # Telegram unreachable when the program starts. nginx is restarted as addresses may move.
    docker stop "$TELEGRAM_ID" >/dev/null
    docker restart "$WEB_ID" >/dev/null
    "${COMPOSE[@]}" restart nginx >/dev/null 2>&1
    pages_load "with Telegram unreachable"
    web_running || fail "the program ended because Telegram was unreachable"
    docker start "$TELEGRAM_ID" >/dev/null
    bot reset >/dev/null || fail "the fake Telegram did not come back"
    bot polled 0 || fail "the bot did not connect once Telegram was back"
    "${COMPOSE[@]}" restart nginx >/dev/null 2>&1

    # A forced error and a forced panic: one short reply each, the same tag in the log.
    WORDS=bot-words-5c1e9a7f2d64
    bot say "/xetesterror $WORDS"
    bot say "/xetestpanic $WORDS"
    if tags="$(bot replies 2)"; then
        for tag in $tags; do
            web_log | grep -qF "[error $tag]" || fail "the tag $tag is in the chat but not in the log"
        done
    else
        fail "the forced error and panic were not both answered"
    fi
    web_running || fail "the program ended after an error and a panic"

    # The database stopped: a join is held, and handled once it is back. This member makes the
    # join filter of the test build fail, so handling the join shows as a third reply.
    docker stop "$("${COMPOSE[@]}" ps -q database)" >/dev/null
    bot join xetest-fail-join
    for _ in $(seq 1 30); do web_log | grep -q 'a join is waiting' && break; sleep 1; done
    web_log | grep -q 'a join is waiting' || fail "the bot did not say a join was waiting"
    bot pending 1 || fail "the join was confirmed while the database was down"
    "${COMPOSE[@]}" up -d --wait database >/dev/null 2>&1
    bot replies 3 >/dev/null || fail "the held join was not handled after the database came back"
    bot welcome 1 >/dev/null || fail "the held join did not end in a welcome"
    web_running || fail "the program ended during the database outage"

    # Killed in the middle of an update: Telegram does not send it again. The fake holds the
    # error reply for 15 seconds, so the program is killed while handling.
    docker stop "$WEB_ID" >/dev/null
    bot reset '{"slow_text": "ran into an error"}'
    docker start "$WEB_ID" >/dev/null
    bot say "/xetesterror $WORDS"
    bot replies 1 >/dev/null || fail "the bot never got to the update"
    docker kill "$WEB_ID" >/dev/null
    bot pending 0 || fail "the update was not confirmed before it was handled"
    before="$(bot polls)"
    docker start "$WEB_ID" >/dev/null
    bot polled "$before" || fail "the bot did not start again"
    bot replies 1 >/dev/null || fail "the update that was killed ran again"
    web_log | grep -qF '[error ' || fail "the program's log holds no tagged error, so searching it proves little"
    # --- A member's whole life in the running program: join, verify on the page, run out of time.
    NAME=member-name-8d2f4a6c
    docker stop "$WEB_ID" >/dev/null
    bot reset "{\"member_name\": \"$NAME\"}"
    docker start "$WEB_ID" >/dev/null
    bot polled 0 || fail "the bot did not start for the member's life"
    "${COMPOSE[@]}" restart nginx >/dev/null 2>&1
    pages_load "before the member joins"
    # The link IDs come from the welcomes, and join the values no log may hold.
    take_link() {   # take_link <how many welcomes so far>: sets MEMBER_LINK and WELCOME
        MEMBER_LINK= WELCOME=
        read -r MEMBER_LINK WELCOME <<<"$(bot welcome "$1")"
        if [ "${#MEMBER_LINK}" -eq 32 ]; then
            SECRETS+=("$MEMBER_LINK")
        else
            fail "no welcome with a link for join $1"
        fi
    }
    bot join "$NAME" 501
    take_link 1
    expect 200 "the page for the member's link" GET "/verify/index.php?actid=$MEMBER_LINK"
    expect 200 "the member verifying" POST /verify/verify.php "actid=$MEMBER_LINK&h-captcha-response=good-token"
    bot called sendMessage "text=$NAME has successfully completed verification." \
        || fail "the verification was not announced"
    bot called deleteMessage "message_id=$WELCOME" || fail "the welcome was not deleted"
    bot called deleteMessage message_id=501 || fail "the join message was not deleted"
    bot join "$NAME" 502
    take_link 2
    "${COMPOSE[@]}" exec -T database psql -q -U "$XEB_TEST_ADMIN_USER" -d xeb -v ON_ERROR_STOP=1 \
        -c "UPDATE verify SET expires_at = 1 WHERE NOT verified AND group_id = -1009999" >/dev/null \
        || fail "ending the member's time"
    bot called banChatMember user_id=777123456 until_date= || fail "the member was not removed for a while"
    bot called sendMessage "text=$NAME was removed from the chat" "text=rejoin in two minutes" \
        || fail "the removal was not announced"
    bot called deleteMessage "message_id=$WELCOME" || fail "the second welcome was not deleted"
    web_running || fail "the program ended during the member's life"
    # --- The filters in the running program: a mute until verified, then a blocked phrase. ---
    for filter in verifymute phraseban; do
        bot say "/xenablefilter $filter"
        bot called sendMessage "text=enabled the feature '$filter'" || fail "$filter was not switched on"
    done
    bot join "$NAME" 503
    take_link 3
    bot called restrictChatMember user_id=777123456 'permissions="can_send_messages":false' \
        || fail "the joiner was not muted"
    bot say "posted-words-4a8c2e6f" 504
    bot called deleteMessage message_id=504 || fail "the unverified member's message was not deleted"
    expect 200 "the muted member verifying" POST /verify/verify.php "actid=$MEMBER_LINK&h-captcha-response=good-token"
    bot called restrictChatMember user_id=777123456 'permissions="can_send_messages":true' \
        || fail "the mute was not lifted"
    bot called deleteMessage message_id=503 || fail "the muted member's join message was not deleted"
    # The invented phrase the test stack is given, in other letter case.
    bot say "posted-words-4a8c2e6f ZEBRA-quartz Invented Phrase" 505
    bot called banChatMember user_id=777123456 until_date || fail "the phrase did not ban for good"
    bot called sendMessage "text=banned the member with ID 777123456 for posting a blocked phrase" \
        || fail "the phrase ban was not announced"
    bot called deleteMessage message_id=505 || fail "the message with the phrase was not deleted"
    web_running || fail "the program ended while filtering"
    docker run --rm --entrypoint ls xeb-parity /etc/ssl/certs/ca-certificates.crt >/dev/null \
        || fail "the program's image has no trusted certificates"
else
    fail "the web stack did not start"; tail -n 20 "$WORK/logs/build.log" >&2
fi
for service in web nginx telegram; do
    "${COMPOSE[@]}" logs --no-log-prefix "$service" >"$WORK/logs/$service.log" 2>&1
done

# --- The production image can not be made to fail on purpose. ---
if docker build -q -t xeb-production app >/dev/null 2>"$WORK/logs/production-build.log"; then
    # grep ends with 1 when it finds nothing, which is what is wanted.
    docker run --rm --entrypoint grep xeb-production -qa 'xetesterror' /usr/local/bin/xeb
    case $? in
        1) ;;
        0) fail "the production image holds the test hooks" ;;
        *) fail "could not look inside the production image" ;;
    esac
else
    fail "the production image did not build"
fi

# --- Search every log for secrets and user data. ---
"${COMPOSE[@]}" logs --no-log-prefix database >"$WORK/logs/database.log" 2>&1
lines=$(wc -l <"$WORK/logs/database.log")
errors=$(grep -c 'ERROR' "$WORK/logs/database.log")
echo "log search: $lines database log lines, $errors of them errors; $(wc -l <"$WORK/logs/program.log") program log lines"
[ "$errors" -gt 0 ] || fail "no errors reached the database log, so the search proves nothing"
for secret in "${SECRETS[@]}"; do
    if grep -rqF -- "$secret" "$WORK/logs"; then
        fail "a secret or user value appears in a log: $secret (in $(grep -rlF -- "$secret" "$WORK/logs" | xargs -n1 basename | tr '\n' ' '))"
        # Show where, with the value itself hidden.
        grep -rhF -- "$secret" "$WORK/logs" | head -n 3 | sed "s|$secret|<value>|g" | cut -c1-300 >&2
    fi
done
[ "$status" -eq 0 ] && echo "no key, password, token, message text, user ID, link ID or ban reason appears in any log"
exit "$status"
