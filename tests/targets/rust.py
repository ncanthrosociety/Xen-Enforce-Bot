"""The new Rust program (PostgreSQL 18 + pgcrypto) as a target.

So far the data store and the web pages exist, not the bot: this target can set up and inspect
storage, drive the pages through nginx, and runs only the scenarios in RUNNABLE. Every other operation raises Pending, so
those scenarios are reported as pending and never as passed.
"""
import contextlib
import os
import shutil
import ssl
import subprocess
import urllib.request

import support
from support import GROUP, Pending, fetch, http, state, wait_for

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APP = os.path.join(HERE, "..", "app")
COMPOSE = ["docker", "compose", "-f", os.path.join(HERE, "compose.rust.yaml"),
           "-f", os.path.join(HERE, "compose.rust.control.yaml"), "--profile", "web"]

# Throwaway values for the test database only.
ADMIN = ("test_admin", "test-only-admin-password")
APP_ACCOUNT = ("xeb_app", "test-only-app-password")
ENCRYPTION_KEY = "test-only-encryption-key-0123456789abcdef"
HASH_KEY = "test-only-hash-key-0123456789abcdefghijkl"
for name, value in (("XEB_TEST_ADMIN_USER", ADMIN[0]), ("XEB_TEST_ADMIN_PASSWORD", ADMIN[1]),
                    ("XEB_TEST_APP_USER", APP_ACCOUNT[0]), ("XEB_TEST_APP_PASSWORD", APP_ACCOUNT[1])):
    os.environ.setdefault(name, value)

# Scenario files this target can run so far.
RUNNABLE = ("data", "web")

BOOLEANS = {"attackmode", "phraseban", "kicknohandle", "kicknoicons", "kickblacklisted",
            "kickunverifiedmedia", "verifyannounce", "verifymute", "mediadelay",
            "dontdeletejoinmessage"}
TEXT_COLUMNS = ("language", "verifyask", "verifymessage")
CIPHER = "'cipher-algo=aes256, s2k-mode=1'"

# provider: (page, handler, response field)
PAGES = {"hcaptcha": ("index.php", "verify.php", "h-captcha-response"),
         "recaptcha": ("index_recaptcha.php", "verify_recaptcha.php", "g-recaptcha-response")}
# What must never appear on a page. The Rust program has no PHP or MySQL to leak; these are
# the ways a database or program failure could show through.
LEAKS = ("panicked", "sqlx", "postgres", "PgDatabaseError", "relation \"", "Access denied", "/app/src")

# Not available yet: used by scenarios that are pending.
BAN_METHODS = ("banChatMember",)
LOG, INTERNAL_NAMES = {}, ()
FORCED_ERROR_COMMAND = "/xetesterror"


def compose(*args, check=True, stdin=None):
    done = subprocess.run([*COMPOSE, *args],
                          capture_output=True, text=True, input=stdin)
    if check and done.returncode != 0:
        raise RuntimeError(f"compose {' '.join(args)} failed:\n{done.stderr}")
    return done.stdout


def sql(query):
    """Runs SQL as the database administrator, with the test keys available as :'ek' and :'hk'."""
    return compose("exec", "-T", "database", "psql", "-U", ADMIN[0], "-d", "xeb", "-v", "ON_ERROR_STOP=1",
                   "-v", f"ek={ENCRYPTION_KEY}", "-v", f"hk={HASH_KEY}", "-At", "-F", " ", stdin=query)


def _quote(text):
    return "'" + text.replace("'", "''") + "'"


def _value(column, value):
    if column in TEXT_COLUMNS:
        return _quote(value)
    if column in BOOLEANS:
        return "true" if str(value) in ("1", "true") else "false"
    return str(int(value))


def _pending(what):
    def operation(*args, **kwargs):
        raise Pending(f"{what} is not available in the rust target yet")
    return operation


# --- the stack: the database and the program's own migrate command ---

def wait_for_database():
    wait_for("the database", lambda: compose(
        "exec", "-T", "database", "pg_isready", "-q", "-h", "127.0.0.1", "-U", ADMIN[0], "-d", "xeb") is not None,
        timeout=120)


def nginx_url():
    return "http://" + compose("port", "nginx", "80").strip()


def start_stack():
    folder = support.make_certificate()
    _certs["dir"] = folder
    os.environ["TEST_CERT_DIR"] = folder
    compose("down", "-v", "--remove-orphans", check=False)
    compose("build", "migrate")
    compose("up", "-d", "--wait", "database")
    # The web service waits for the migration, which also makes the schema for the data scenarios.
    compose("up", "-d", "nginx", "telegram")
    state.web_url = nginx_url()
    state.fake_url = "http://" + compose("port", "telegram", "8081").strip()
    wait_for("the fake services", lambda: http("/"))
    wait_for("the web server", lambda: fetch("/verify/xga.nav.css") is not None)


def stop_stack():
    compose("down", "-v", "--remove-orphans", check=False)
    shutil.rmtree(_certs.pop("dir", ""), ignore_errors=True)
    os.environ.pop("TEST_CERT_DIR", None)


_certs = {}


def stop_database():
    compose("stop", "database")


def start_database():
    compose("start", "database")
    wait_for_database()


# --- stored data ---

def reset_data():
    sql("DELETE FROM verify; DELETE FROM verify_attempts; DELETE FROM removals; DELETE FROM blacklist; "
        "DELETE FROM cleanup; DELETE FROM configs;")


def add_group(settings=None):
    values = {"group_id": str(GROUP)}
    for column, value in (settings or {}).items():
        values[column] = _value(column, value)
    sql(f"INSERT INTO configs ({','.join(values)}) VALUES ({','.join(values.values())});")


def setting(column):
    cast = "::int" if column in BOOLEANS else ""
    return sql(f"SELECT {column}{cast} FROM configs WHERE group_id={GROUP};")[:-1]


def change_setting(column, value):
    sql(f"UPDATE configs SET {column}={_value(column, value)} WHERE group_id={GROUP};")


def removal_causes():
    return sql(f"SELECT cause FROM removals WHERE group_id={GROUP} ORDER BY id;").split()


def cleanup_entries():
    return [int(x) for x in sql(f"SELECT message_id FROM cleanup WHERE group_id={GROUP} ORDER BY message_id;").split()]


def age_cleanup():
    sql("UPDATE cleanup SET created_at=created_at-1000000;")


def verify_rows():
    return int(sql(f"SELECT COUNT(*) FROM verify WHERE group_id={GROUP};").strip())


def member_ids():
    return [int(x) for x in sql(
        f"SELECT pgp_sym_decrypt(user_enc, :'ek')::bigint FROM verify WHERE group_id={GROUP} ORDER BY id;").split()]


def verified_flags(member):
    flags = sql(f"SELECT verified::int, trusted::int FROM verify WHERE group_id={GROUP} "
                f"AND user_hash=hmac({_quote(str(member))}, :'hk', 'sha256');").split()
    return tuple(flag == "1" for flag in flags)


def expire_all():
    sql("UPDATE verify SET expires_at=1;")


def mark_all_verified(seconds_ago=0, trusted=False):
    sql(f"UPDATE verify SET verified=true, trusted={'true' if trusted else 'false'}, "
        f"verified_at=extract(epoch from now())::bigint-{int(seconds_ago)};")


def verified_age():
    return int(sql("SELECT extract(epoch from now())::bigint - verified_at FROM verify;").strip())


def seed_verification(challenge):
    sql("DELETE FROM verify;")
    sql("INSERT INTO verify (user_hash, user_enc, group_id, challenge_hash, created_at, expires_at) "
        f"VALUES (hmac('1', :'hk', 'sha256'), pgp_sym_encrypt('1', :'ek', {CIPHER}), {GROUP}, "
        f"hmac({_quote(challenge)}, :'hk', 'sha256'), extract(epoch from now())::bigint, 2000000000);")


def is_verified(challenge):
    return sql(f"SELECT verified::int FROM verify WHERE challenge_hash=hmac({_quote(challenge)}, :'hk', 'sha256');").strip() == "1"


@contextlib.contextmanager
def settings_cannot_be_created():
    sql("ALTER TABLE configs ADD COLUMN test_required integer NOT NULL;")
    try:
        yield
    finally:
        sql("ALTER TABLE configs DROP COLUMN test_required;")


@contextlib.contextmanager
def saves_refused():
    sql("CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'test refusal'; END $$; "
        "CREATE TRIGGER refuse BEFORE UPDATE ON configs FOR EACH ROW EXECUTE FUNCTION refuse();")
    try:
        yield
    finally:
        sql("DROP TRIGGER refuse ON configs; DROP FUNCTION refuse();")


# --- the web pages ---

def member_link(provider):
    """The form of verification link members already hold, relative to the site root."""
    index = PAGES[provider][0]
    return "" if provider == "hcaptcha" else "verify/" + index


def restart_web():
    compose("up", "-d", "--no-deps", "--force-recreate", "web", "nginx")
    state.web_url = nginx_url()
    wait_for("the web server", lambda: fetch("/verify/xga.nav.css") is not None)


@contextlib.contextmanager
def web_settings(db_password=None, recaptcha=None, captcha_over_untrusted_tls=False):
    """Runs the web services with different settings for the duration.

    The program connects when it starts and fails to start with a wrong password, so a database
    failure is made by stopping the database, which the running program must survive.
    """
    variables = {}
    if captcha_over_untrusted_tls:
        variables["TEST_CAPTCHA_BASE"] = "https://telegram:8443/captcha"
    if recaptcha is False:
        variables.update(TEST_RECAPTCHA_SITEKEY="", TEST_RECAPTCHA_SECRET="")
    os.environ.update(variables)
    try:
        if variables:
            restart_web()
        if db_password is not None:
            stop_database()
        yield
    finally:
        for name in variables:
            del os.environ[name]
        if db_password is not None:
            start_database()
        if variables:
            restart_web()


def trusted_tls_request_succeeds():
    """Control for the certificate scenario: a client that trusts the test certificate gets an answer."""
    port = compose("port", "telegram", "8443").strip().rsplit(":", 1)[1]
    context = ssl.create_default_context(cafile=os.path.join(_certs["dir"], "cert.pem"))
    request = urllib.request.Request(f"https://127.0.0.1:{port}/captcha/control", data=b"response=good-token")
    with urllib.request.urlopen(request, context=context, timeout=10) as response:
        return b'"success": true' in response.read()


# --- the bot does not exist yet ---

def stop_bot():
    """There is no bot to stop."""


running = _pending("the bot")
logs = _pending("the bot's log")
start_bot = _pending("the bot")
kill_bot = _pending("the bot")
phrase = _pending("the blocked-phrase list")
translated = _pending("the translations")
challenge_ids = _pending("reading link IDs (they are stored only as hashes)")
state.logs = lambda: "(the rust target has no bot log yet)"
