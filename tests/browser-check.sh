#!/usr/bin/env bash
# Starts the new verification page for a look in a real browser, with the real hCaptcha keys
# from .env (never printed, never copied anywhere but into the web container's environment).
#
#   ./tests/browser-check.sh          start it, seed one waiting link, print the address to open
#   ./tests/browser-check.sh stop     remove everything it started
#
# Only DOMAIN, XEN_HCAPTCHA_SITEKEY and XEN_HCAPTCHA_SECRET are read from .env. hCaptcha only
# shows its widget on the domain the site key was made for, so the browser must reach the
# domain on this machine: see the two ways printed at the end.
set -uo pipefail
cd "$(dirname "$0")/.."
export XEB_TEST_ADMIN_USER=test_admin XEB_TEST_ADMIN_PASSWORD=test-only-admin-password
export XEB_TEST_APP_USER=xeb_app XEB_TEST_APP_PASSWORD=test-only-app-password
COMPOSE=(docker compose -p xeb-browser -f tests/compose.rust.yaml --profile web)
# The compose file names its network and project itself; keep this run apart from the tests'.
if [ "${1:-}" = stop ]; then "${COMPOSE[@]}" down -v --remove-orphans; exit; fi

value() { sed -n "s/^$1=//p" .env | head -n1 | sed -e 's/^"\(.*\)"$/\1/' -e "s/^'\(.*\)'\$/\1/"; }
DOMAIN="$(value DOMAIN)"
export TEST_HCAPTCHA_SITEKEY="$(value XEN_HCAPTCHA_SITEKEY)" TEST_HCAPTCHA_SECRET="$(value XEN_HCAPTCHA_SECRET)"
[ -n "$DOMAIN" ] && [ -n "$TEST_HCAPTCHA_SITEKEY" ] && [ -n "$TEST_HCAPTCHA_SECRET" ] \
    || { echo ".env needs DOMAIN, XEN_HCAPTCHA_SITEKEY and XEN_HCAPTCHA_SECRET" >&2; exit 1; }
export TEST_HCAPTCHA_VERIFY_URL=https://api.hcaptcha.com/siteverify
export TEST_RECAPTCHA_SITEKEY= TEST_RECAPTCHA_SECRET=     # the page offers hCaptcha only

"${COMPOSE[@]}" down -v --remove-orphans >/dev/null 2>&1
"${COMPOSE[@]}" build migrate >/dev/null || exit 1
"${COMPOSE[@]}" up -d --wait database >/dev/null || exit 1
"${COMPOSE[@]}" up -d nginx >/dev/null || exit 1
LINK="browser-check-$(head -c 8 /dev/urandom | od -An -tx1 | tr -d ' \n')"
for _ in $(seq 1 60); do
    "${COMPOSE[@]}" exec -T database psql -q -U "$XEB_TEST_ADMIN_USER" -d xeb -v ON_ERROR_STOP=1 \
        -v ek=test-only-encryption-key-0123456789abcdef -v hk=test-only-hash-key-0123456789abcdefghijkl \
        -v link="$LINK" >/dev/null 2>&1 <<'SQL' && break
INSERT INTO verify (user_hash, user_enc, group_id, challenge_hash, created_at, expires_at)
VALUES (hmac('1', :'hk', 'sha256'), pgp_sym_encrypt('1', :'ek', 'cipher-algo=aes256, s2k-mode=1'), -1009999,
        hmac(:'link', :'hk', 'sha256'), extract(epoch from now())::bigint, 2000000000);
SQL
    sleep 1
done
PORT="$("${COMPOSE[@]}" port nginx 80 | sed 's/.*://')"
echo "The new page is up on 127.0.0.1:$PORT with the real hCaptcha keys. Open:"
echo "    http://$DOMAIN:$PORT/verify/index.php?actid=$LINK"
echo
echo "Your browser must send $DOMAIN to this machine. Either add this line to /etc/hosts:"
echo "    127.0.0.1 $DOMAIN"
echo "or start a throwaway Chrome that does it for itself:"
echo "    google-chrome --user-data-dir=\$(mktemp -d) --host-resolver-rules='MAP $DOMAIN 127.0.0.1' 'http://$DOMAIN:$PORT/verify/index.php?actid=$LINK'"
echo
echo "Solve the CAPTCHA, press Verify; expect 'Successfully verified'. Stop with: ./tests/browser-check.sh stop"
