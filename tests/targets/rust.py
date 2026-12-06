"""The new Rust program (PostgreSQL 18 + pgcrypto) as a target.

So far the data store exists, not the bot or the pages: this target can set up and inspect
storage, and runs only the scenarios in RUNNABLE. Every other operation raises Pending, so
those scenarios are reported as pending and never as passed.
"""
import contextlib
import os
import subprocess

from support import GROUP, Pending, state, wait_for

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APP = os.path.join(HERE, "..", "app")
COMPOSE_FILE = os.path.join(HERE, "compose.rust.yaml")

# Throwaway values for the test database only.
ADMIN = ("test_admin", "test-only-admin-password")
APP_ACCOUNT = ("xeb_app", "test-only-app-password")
ENCRYPTION_KEY = "test-only-encryption-key-0123456789abcdef"
HASH_KEY = "test-only-hash-key-0123456789abcdefghijkl"
for name, value in (("XEB_TEST_ADMIN_USER", ADMIN[0]), ("XEB_TEST_ADMIN_PASSWORD", ADMIN[1]),
                    ("XEB_TEST_APP_USER", APP_ACCOUNT[0]), ("XEB_TEST_APP_PASSWORD", APP_ACCOUNT[1])):
    os.environ.setdefault(name, value)

# Scenario files this target can run so far.
RUNNABLE = ("data",)

BOOLEANS = {"attackmode", "phraseban", "kicknohandle", "kicknoicons", "kickblacklisted",
            "kickunverifiedmedia", "verifyannounce", "verifymute", "mediadelay",
            "dontdeletejoinmessage"}
TEXT_COLUMNS = ("language", "verifyask", "verifymessage")
CIPHER = "'cipher-algo=aes256, s2k-mode=1'"

# Not available yet: used by scenarios that are pending.
BAN_METHODS = ("banChatMember",)
LOG, INTERNAL_NAMES, PAGES, LEAKS = {}, (), {}, ()
FORCED_ERROR_COMMAND = "/xetesterror"


def compose(*args, check=True, stdin=None):
    done = subprocess.run(["docker", "compose", "-f", COMPOSE_FILE, *args],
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


def start_stack():
    compose("down", "-v", "--remove-orphans", check=False)
    subprocess.run(["docker", "build", "-q", "-t", "xeb-parity", APP], check=True, capture_output=True)
    compose("up", "-d", "--wait", "database")
    done = subprocess.run(
        ["docker", "run", "--rm", "--network", "xeb-rust-test", "-e", "POSTGRES_HOST=database",
         "-e", "POSTGRES_DB=xeb", "-e", f"XEB_DB_USER={APP_ACCOUNT[0]}", "-e", f"XEB_DB_PASSWORD={APP_ACCOUNT[1]}",
         "-e", f"XEB_ENCRYPTION_KEY={ENCRYPTION_KEY}", "-e", f"XEB_HASH_KEY={HASH_KEY}", "xeb-parity", "migrate"],
        capture_output=True, text=True)
    if done.returncode != 0:
        raise RuntimeError("xeb migrate failed:\n" + done.stdout + done.stderr)


def stop_stack():
    compose("down", "-v", "--remove-orphans", check=False)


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


# --- the bot and the pages do not exist yet ---

running = _pending("the bot")
logs = _pending("the bot's log")
start_bot = _pending("the bot")
stop_bot = _pending("the bot")
kill_bot = _pending("the bot")
phrase = _pending("the blocked-phrase list")
translated = _pending("the translations")
challenge_ids = _pending("reading link IDs (they are stored only as hashes)")
member_link = _pending("the verification page")
restart_web = _pending("the verification page")
web_settings = _pending("the verification page")
trusted_tls_request_succeeds = _pending("the verification page")
state.logs = lambda: "(the rust target has no bot log yet)"
