"""The current bot (C#, Lua, PHP, MySQL) as a target. All SQL and stack details live here."""
import contextlib
import os
import re
import shutil
import ssl
import subprocess
import tempfile
import time
import urllib.request

from support import GROUP, fetch, http, state, wait_for
import support

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
COMPOSE = ["docker", "compose", "-f", os.path.join(HERE, "compose.yaml")]

# Wording the scenarios look for in the bot's log, and what must never reach a reply.
LOG = {
    "bad_markup": "can't parse entities",
    "undelivered": "No challenge could be delivered",
    "error_marker": "[error ",
    "db_failure": "Database query failed",
    "settings_failure": "test_required",
    "command_error": "forced test error",
    "filter_error": "Could not cast or convert",
}
INTERNAL_NAMES = ("XenfbotDN",)
FORCED_ERROR_COMMAND = "/xetesterror"
# Telegram method names this target calls (the new program uses the current names).
BAN_METHODS = ("kickChatMember",)

# provider: (page, handler, response field)
PAGES = {"hcaptcha": ("index.php", "verify.php", "h-captcha-response"),
         "recaptcha": ("index_recaptcha.php", "verify_recaptcha.php", "g-recaptcha-response")}
LEAKS = ("Warning", "Notice", "Deprecated", "Fatal", "/var/www", "Access denied", "mysqli")
TEXT_COLUMNS = ("language", "verifyask", "verifymessage")


def compose(*args, check=True, stdin=None):
    done = subprocess.run(COMPOSE + list(args), capture_output=True, text=True, input=stdin)
    if check and done.returncode != 0:
        raise RuntimeError(f"compose {' '.join(args)} failed:\n{done.stderr}")
    return done.stdout


def sql(query):
    return compose("exec", "-T", "database", "mysql", "-uroot", "-ptest-only",
                   "--default-character-set=utf8mb4", "-N", "-r", "xenfbot", stdin=query)


def _quote(text):
    return "'" + text.replace("\\", "\\\\").replace("'", "\\'") + "'"


# --- the bot ---

def logs():
    return compose("logs", "--no-log-prefix", "bot", check=False)


state.logs = logs


def running():
    return bool(compose("ps", "-q", "--status", "running", "bot").strip())


def start_bot():
    before = http("/")["polls"]
    compose("up", "-d", "--no-deps", "--force-recreate", "bot")
    wait_for("the bot to start polling", lambda: http("/")["polls"] >= before + 2)


def stop_bot():
    compose("rm", "-sf", "bot")


def kill_bot():
    compose("kill", "bot")


# --- the database ---

def wait_for_database():
    # The server used during initialisation does not listen on TCP, so a TCP
    # query succeeding means the init scripts have finished.
    wait_for("the database", lambda: compose(
        "exec", "-T", "database", "mysql", "-h127.0.0.1", "-uxenfbot", "-ptest-only",
        "xenfbot", "-e", "SELECT 1 FROM configs LIMIT 1") is not None, timeout=400)


def stop_database():
    compose("stop", "database")


def start_database():
    compose("start", "database")
    wait_for_database()


def reset_data():
    sql("DELETE FROM configs; DELETE FROM verify; DELETE FROM cleanup; DELETE FROM removals;")


def add_group(settings=None):
    """Creates the test group's settings. Values are plain text or numbers as strings."""
    values = {"groupid": str(GROUP), "language": "'en'", "verifyask": "''", "verifymessage": "''"}
    for column, value in (settings or {}).items():
        values[column] = _quote(value) if column in TEXT_COLUMNS else str(value)
    sql(f"INSERT INTO configs ({','.join(values)}) VALUES ({','.join(values.values())});")


def setting(column):
    return sql(f"SELECT {column} FROM configs WHERE groupid={GROUP};")[:-1]


def change_setting(column, value):
    """Changes a stored setting behind the bot's back, as an administrator editing the database would."""
    sql(f"UPDATE configs SET {column}={_quote(value) if column in TEXT_COLUMNS else value} WHERE groupid={GROUP};")


def removal_causes():
    """The cause recorded for each removal in the test group, oldest first."""
    return sql(f"SELECT cause FROM removals WHERE `group`={GROUP} ORDER BY uid;").split()


def cleanup_entries():
    """Message ids waiting to be deleted later, in the test group."""
    return [int(x) for x in sql(f"SELECT mid FROM cleanup WHERE `group`={GROUP} ORDER BY mid;").split()]


def age_cleanup():
    """Makes every waiting clean-up entry overdue."""
    sql("UPDATE cleanup SET `when`=`when`-1000000;")


def translated(language, key):
    """The target's own text for a message key in a language, as a reply would show it."""
    folder = os.path.join(HERE, "..", "xen-enforce-bot", "src", "languages", "ql")
    name = next(f for f in sorted(os.listdir(folder)) if f.startswith(language + "-"))
    with open(os.path.join(folder, name), encoding="utf-8-sig") as texts:
        for line in texts:
            if line.startswith(key + "|"):
                return line.rstrip("\r\n").split("|", 1)[1]
    return None


def verify_rows():
    return int(sql(f"SELECT COUNT(*) FROM verify WHERE `group`={GROUP};").strip())


def phrase():
    """One blocked phrase from the bot's own list, for the phrase scenario. Never print it.

    Skips any that contain characters Lua treats as pattern syntax, since the current bot matches by pattern.
    """
    path = os.path.join(HERE, "..", "xen-enforce-bot", "src", "xen", "filters", "phraseban.lua")
    with open(path, encoding="utf-8-sig") as source:
        listed = re.findall(r"\[\[(.*?)\]\]", source.read(), re.S)
    return next(text for text in listed if not re.search(r"[\^$()%.\[\]*+\-?]", text))


def member_ids():
    return [int(x) for x in sql(f"SELECT `user` FROM verify WHERE `group`={GROUP};").split()]


def challenge_ids():
    return sql(f"SELECT challenge FROM verify WHERE `group`={GROUP};").split()


def verified_flags(member):
    """(verified, trusted) of a member's record."""
    flags = sql(f"SELECT verified, trusted FROM verify WHERE `group`={GROUP} AND `user`={member};").split()
    return tuple(flag == "1" for flag in flags)


def expire_all():
    sql("UPDATE verify SET texpire=1;")


def mark_all_verified(seconds_ago=0, trusted=False):
    """Marks every record verified, `seconds_ago` ago, optionally also trusted."""
    sql(f"UPDATE verify SET verified=1, trusted={int(trusted)}, tverified=UNIX_TIMESTAMP()-{int(seconds_ago)};")


def verified_age():
    """Seconds since the member was verified, as recorded."""
    return int(sql("SELECT UNIX_TIMESTAMP() - tverified FROM verify;").strip())


def seed_verification(challenge):
    """Leaves one unverified record with this link ID, far from expiring."""
    sql("DELETE FROM verify;")
    sql(f"INSERT INTO verify (`user`,`group`,challenge,texpire) VALUES (1,{GROUP},{_quote(challenge)},2000000000);")


def is_verified(challenge):
    return sql(f"SELECT verified FROM verify WHERE challenge={_quote(challenge)};").strip() == "1"


@contextlib.contextmanager
def settings_cannot_be_created():
    """A required column the bot does not know about makes its insert fail."""
    sql("ALTER TABLE configs ADD COLUMN test_required INT NOT NULL;")
    try:
        yield
    finally:
        sql("ALTER TABLE configs DROP COLUMN test_required;")


@contextlib.contextmanager
def saves_refused():
    sql("CREATE TRIGGER refuse BEFORE UPDATE ON configs FOR EACH ROW "
        "SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='test refusal';")
    try:
        yield
    finally:
        sql("DROP TRIGGER refuse;")


# --- the web pages ---

def member_link(provider):
    """The form of verification link members already hold, relative to the site root."""
    index = PAGES[provider][0]
    return "" if provider == "hcaptcha" else "verify/" + index


def nginx_url():
    return "http://" + compose("port", "nginx", "80").strip()


def restart_web():
    compose("up", "-d", "--no-deps", "--force-recreate", "php", "nginx")
    state.web_url = nginx_url()
    wait_for("the web server", lambda: fetch("/verify/xga.nav.css") is not None)


@contextlib.contextmanager
def web_settings(db_password=None, recaptcha=None, captcha_over_untrusted_tls=False):
    """Runs the web containers with different settings for the duration."""
    variables = {}
    if captcha_over_untrusted_tls:
        variables["TEST_CAPTCHA_BASE"] = "https://telegram:8443/captcha"
    if db_password is not None:
        variables["TEST_WEB_DB_PASSWORD"] = db_password
    if recaptcha is False:
        variables.update(TEST_RECAPTCHA_SITEKEY="", TEST_RECAPTCHA_SECRET="")
    os.environ.update(variables)
    try:
        restart_web()
        yield
    finally:
        for name in variables:
            del os.environ[name]
        restart_web()


def trusted_tls_request_succeeds():
    """Control for the certificate scenario: a client that trusts the test certificate gets an answer.

    So a page refusing the same service means its certificate check worked, not that the service is broken.
    """
    port = compose("port", "telegram", "8443").strip().rsplit(":", 1)[1]
    context = ssl.create_default_context(cafile=os.path.join(_certs["dir"], "cert.pem"))
    request = urllib.request.Request(f"https://127.0.0.1:{port}/captcha/control", data=b"response=good-token")
    with urllib.request.urlopen(request, context=context, timeout=10) as response:
        return b'"success": true' in response.read()


_certs = {}


def _make_certificate():
    """A self-signed certificate for the fake service, valid for a day, in a new temporary folder."""
    folder = tempfile.mkdtemp(prefix="xeb-test-cert-")
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                    "-subj", "/CN=telegram", "-addext", "subjectAltName=DNS:telegram,IP:127.0.0.1",
                    "-keyout", os.path.join(folder, "key.pem"), "-out", os.path.join(folder, "cert.pem")],
                   check=True, capture_output=True)
    # The fake runs as another user inside its container; this key protects nothing.
    os.chmod(folder, 0o755)
    for name in ("key.pem", "cert.pem"):
        os.chmod(os.path.join(folder, name), 0o644)
    _certs["dir"] = folder
    os.environ["TEST_CERT_DIR"] = folder


# --- the whole stack ---

def start_stack():
    _make_certificate()
    compose("down", "-v", "--remove-orphans", check=False)
    compose("build", "bot", "php")
    compose("up", "-d", "database", "telegram", "php", "nginx")
    state.web_url = nginx_url()
    state.fake_url = "http://" + compose("port", "telegram", "8081").strip()
    wait_for("the fake Telegram API", lambda: http("/"))
    wait_for_database()
    # Production's configs table has no default on its text columns. A freshly
    # initialised one keeps a hidden default, so rebuild it from its definition.
    ddl = sql("SHOW CREATE TABLE configs;").split("\t", 1)[1]
    sql(f"DROP TABLE configs; {ddl};")


def stop_stack():
    compose("down", "-v", "--remove-orphans", check=False)
    shutil.rmtree(_certs.pop("dir", ""), ignore_errors=True)
    os.environ.pop("TEST_CERT_DIR", None)
