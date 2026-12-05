"""Integration scenarios for the bot. Run through tests/run.sh."""
import json
import os
import subprocess
import sys
import time
import traceback
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
COMPOSE = ["docker", "compose", "-f", os.path.join(HERE, "compose.yaml")]
GROUP = -1009999
ALICE = {"id": 21520579, "is_bot": False, "first_name": "Alice"}
SAVED = "The join message has been successfully changed."
DEFAULT_WELCOME = "Welcome Alice, to the chat!"

fake_url = None
_message_id = 0


def compose(*args, check=True, stdin=None):
    done = subprocess.run(COMPOSE + list(args), capture_output=True, text=True, input=stdin)
    if check and done.returncode != 0:
        raise RuntimeError(f"compose {' '.join(args)} failed:\n{done.stderr}")
    return done.stdout


def sql(query):
    return compose("exec", "-T", "database", "mysql", "-uroot", "-ptest-only",
                   "--default-character-set=utf8mb4", "-N", "-r", "xenfbot", stdin=query)


def http(path, body=None):
    data = None if body is None else json.dumps(body).encode()
    with urllib.request.urlopen(fake_url + path, data=data, timeout=10) as response:
        return json.load(response)


def wait_for(what, condition, timeout=60):
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            value = condition()
        except (OSError, RuntimeError):
            value = None
        if value:
            return value
        time.sleep(0.5)
    what = what() if callable(what) else what
    raise AssertionError(f"timed out waiting for {what}\n--- bot log ---\n{logs()[-3000:]}")


def logs():
    return compose("logs", "--no-log-prefix", "bot", check=False)


def running():
    return bool(compose("ps", "-q", "--status", "running", "bot").strip())


def message(text=None, **extra):
    global _message_id
    _message_id += 1
    result = {"message_id": _message_id, "date": int(time.time()), "from": ALICE,
              "chat": {"id": GROUP, "type": "supergroup"}}
    if text is not None:
        result["text"] = text
    result.update(extra)
    return result


def join(**extra):
    return message(new_chat_members=[ALICE], **extra)


def push(update):
    http("/_push", update)


def calls(method, accepted_only=False):
    return [c["params"] for c in http("/")["calls"]
            if c["method"] == method and (c["ok"] or not accepted_only)]


def sent():
    """Texts of the messages Telegram accepted."""
    return [p["text"] for p in calls("sendMessage", accepted_only=True)]


def expect_sent(fragment, timeout=30):
    return wait_for(lambda: f"a message containing {fragment!r}; sent: {sent()}",
                    lambda: [t for t in sent() if fragment in t], timeout)[-1]


def wait_polls(count=3):
    """Waits until the bot has polled `count` more times, so queued work is done."""
    start = http("/")["polls"]
    wait_for("the bot to keep polling", lambda: http("/")["polls"] >= start + count)


def start_bot():
    before = http("/")["polls"]
    compose("up", "-d", "--no-deps", "--force-recreate", "bot")
    wait_for("the bot to start polling", lambda: http("/")["polls"] >= before + 2)


def prepare(options=None, existing_group=False):
    """Clean database and fake API, then a freshly started bot."""
    compose("rm", "-sf", "bot")
    sql("DELETE FROM configs; DELETE FROM verify; DELETE FROM cleanup; DELETE FROM removals;")
    if existing_group:
        add_group()
    http("/_reset", options or {})
    start_bot()


def add_group(extra_columns=None):
    values = {"groupid": str(GROUP), "language": "'en'", "verifyask": "''", "verifymessage": "''"}
    values.update(extra_columns or {})
    sql(f"INSERT INTO configs ({','.join(values)}) VALUES ({','.join(values.values())});")


def wait_for_database():
    # The server used during initialisation does not listen on TCP, so a TCP
    # query succeeding means the init scripts have finished.
    wait_for("the database", lambda: compose(
        "exec", "-T", "database", "mysql", "-h127.0.0.1", "-uxenfbot", "-ptest-only",
        "xenfbot", "-e", "SELECT 1 FROM configs LIMIT 1") is not None, timeout=400)


def verify_rows():
    return int(sql(f"SELECT COUNT(*) FROM verify WHERE `group`={GROUP};").strip())


# --- Task 1: harness ---------------------------------------------------------

def test_join_first_from_new_group():
    prepare()
    push(join())
    expect_sent(DEFAULT_WELCOME)
    wait_for("a verify row", lambda: verify_rows() == 1)


def test_setmessage_first_from_new_group():
    prepare()
    push(message("/xesetmessage@TestBot Complete the CAPTCHA here: %ACTURL"))
    expect_sent(SAVED)
    push(join())
    welcome = expect_sent("Complete the CAPTCHA here: https://verify.example.org/")
    assert welcome.startswith("Complete"), welcome


# --- Task 2: errors do not crash the bot -------------------------------------

def expect_short_error(log_fragment):
    reply = expect_sent("ran into an error")
    assert "\n" not in reply and "traceback" not in reply and "XenfbotDN" not in reply, reply
    tag = reply.rstrip().rsplit(" ", 1)[-1]
    wait_polls()
    assert running(), logs()[-3000:]
    log = logs()
    assert log_fragment in log and tag in log, log[-3000:]


def test_error_in_command():
    prepare(existing_group=True)
    push(message("/xetesterror"))
    expect_short_error("forced test error")


def test_error_in_filter():
    prepare({"bad_profile_photos": True})
    add_group({"kicknoicons": "1"})
    push(join())
    # The .NET exception underneath the Lua error must be in the log.
    expect_short_error("Could not cast or convert")
    # One failing filter must not let the member skip the challenge.
    expect_sent(DEFAULT_WELCOME)
    wait_for("a verify row", lambda: verify_rows() == 1)


def test_bot_keeps_working_after_an_error():
    prepare(existing_group=True)
    push(message("/xetesterror"))
    expect_sent("ran into an error")
    push(message("/xesetmessage Still here %ACTURL"))
    expect_sent(SAVED)
    assert running()


# --- Task 3: unusable welcome messages ---------------------------------------

def test_bad_html_welcome_falls_back_to_plain_text():
    prepare()
    add_group({"verifyask": "'Hi <friend> %NAME, go to %ACTURL'"})
    push(join())
    welcome = expect_sent("Hi <friend> Alice, go to https://verify.example.org/")
    wait_for("a verify row", lambda: verify_rows() == 1)
    assert "parse_mode" not in calls("sendMessage", accepted_only=True)[-1], welcome
    assert "can't parse entities" in logs()


def test_unsendable_welcome_falls_back_to_default():
    prepare({"reject_text": "UNSENDABLE"})
    add_group({"verifyask": "'UNSENDABLE welcome %ACTURL'"})
    push(join())
    expect_sent(DEFAULT_WELCOME)
    wait_for("a verify row", lambda: verify_rows() == 1)


def test_nothing_delivered_means_no_verify_row():
    prepare({"reject_all_sends": True}, existing_group=True)
    push(join())
    wait_for("the failure in the log", lambda: "No challenge could be delivered" in logs())
    wait_polls()
    assert verify_rows() == 0
    assert running()
    assert "[error " not in logs(), logs()[-3000:]


# --- Task 4: database failures ------------------------------------------------

def test_settings_that_cannot_be_created_skip_the_update():
    prepare()
    # A required column the bot does not know about makes its insert fail.
    sql("ALTER TABLE configs ADD COLUMN test_required INT NOT NULL;")
    try:
        push(join())
        wait_for("the database error in the log", lambda: "test_required" in logs())
        wait_polls()
        assert running()
        assert sent() == [], sent()
    finally:
        sql("ALTER TABLE configs DROP COLUMN test_required;")
    push(join())
    expect_sent(DEFAULT_WELCOME)


def test_bot_survives_a_database_outage():
    prepare(existing_group=True)
    compose("stop", "database")
    try:
        push(join())
        wait_for("the database error in the log", lambda: "Database query failed" in logs())
        wait_polls()
        assert running()
    finally:
        compose("start", "database")
        wait_for_database()
    push(join())
    expect_sent(DEFAULT_WELCOME, timeout=60)


# --- Task 5: updates survive a restart ----------------------------------------

def test_updates_sent_while_stopped_are_processed():
    compose("rm", "-sf", "bot")
    sql("DELETE FROM configs; DELETE FROM verify;")
    add_group()
    http("/_reset", {})
    now = int(time.time())
    push(join(date=now - 3600))
    push(message("/xesetverifytime 11", date=now - 600))
    push(message("/xesetmediatime 7", date=now - 30))
    # An old message edited just now counts as recent.
    push(message("/xesetlang de", date=now - 3600, edit_date=now - 5))
    start_bot()
    expect_sent(DEFAULT_WELCOME)
    expect_sent("media delay to 7")
    expect_sent("Deutsch")
    wait_polls()
    assert not [t for t in sent() if "11" in t and "verification time" in t], sent()
    assert sql(f"SELECT verifydelay FROM configs WHERE groupid={GROUP};").strip() == "30"


def test_update_that_kills_the_bot_is_not_redelivered():
    prepare({"slow_text": "STALL"})
    add_group({"verifyask": "'STALL here %ACTURL'"})
    push(join())
    wait_for("the bot to be mid-update", lambda: calls("sendMessage"))
    compose("kill", "bot")
    assert http("/")["pending"] == 0, "the update was not acknowledged before handling"
    start_bot()
    wait_polls()
    assert len(calls("sendMessage")) == 1, calls("sendMessage")


# --- runner -------------------------------------------------------------------

def start_stack():
    global fake_url
    compose("down", "-v", "--remove-orphans", check=False)
    compose("build", "bot")
    compose("up", "-d", "database", "telegram")
    fake_url = "http://" + compose("port", "telegram", "8081").strip()
    wait_for("the fake Telegram API", lambda: http("/"))
    wait_for_database()
    # Production's configs table has no default on its text columns. A freshly
    # initialised one keeps a hidden default, so rebuild it from its definition.
    ddl = sql("SHOW CREATE TABLE configs;").split("\t", 1)[1]
    sql(f"DROP TABLE configs; {ddl};")


def main():
    wanted = sys.argv[1] if len(sys.argv) > 1 else ""
    tests = [(n, f) for n, f in globals().items() if n.startswith("test_") and wanted in n]
    if not tests:
        print(f"no scenario matches {wanted!r}")
        return 2
    failed = []
    try:
        start_stack()
        for name, test in tests:
            try:
                test()
                print(f"PASS {name}", flush=True)
            except Exception:
                failed.append(name)
                print(f"FAIL {name}\n{traceback.format_exc()}", flush=True)
    finally:
        if not os.environ.get("KEEP"):
            compose("down", "-v", "--remove-orphans", check=False)
    print(f"{len(tests) - len(failed)} passed, {len(failed)} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
