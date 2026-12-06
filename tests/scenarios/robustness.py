"""Joins as the first update, errors, database outages and restarts."""
from harness import *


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
    seen = len(sent())
    push(join())
    welcome = expect_new(seen, "Complete the CAPTCHA here: https://verify.example.org/")
    assert welcome.startswith("Complete"), welcome


# --- Task 2: errors do not crash the bot -------------------------------------

def expect_short_error(log_fragment):
    reply = expect_sent("ran into an error")
    assert "\n" not in reply and "traceback" not in reply \
        and not any(name in reply for name in INTERNAL_NAMES), reply
    tag = reply.rstrip().rsplit(" ", 1)[-1]
    wait_polls()
    assert running(), logs()[-3000:]
    log = logs()
    assert log_fragment in log and tag in log, log[-3000:]


def test_error_in_command():
    prepare(existing_group=True)
    push(message(FORCED_ERROR_COMMAND))
    expect_short_error(LOG["command_error"])


def test_error_in_filter():
    prepare({"bad_profile_photos": True})
    add_group({"kicknoicons": "1"})
    push(join())
    # The underlying exception must be in the log.
    expect_short_error(LOG["filter_error"])
    # One failing filter must not let the member skip the challenge.
    expect_sent(DEFAULT_WELCOME)
    wait_for("a verify row", lambda: verify_rows() == 1)


def test_bot_keeps_working_after_an_error():
    prepare(existing_group=True)
    push(message(FORCED_ERROR_COMMAND))
    expect_sent("ran into an error")
    push(message("/xesetmessage Still here %ACTURL"))
    expect_sent(SAVED)
    assert running()


# --- Task 4: database failures ------------------------------------------------

def test_settings_that_cannot_be_created_skip_the_update():
    prepare()
    with settings_cannot_be_created():
        push(join())
        wait_for("the database error in the log", lambda: LOG["settings_failure"] in logs())
        wait_polls()
        assert running()
        assert sent() == [], sent()
    push(join())
    expect_sent(DEFAULT_WELCOME)


def test_bot_survives_a_database_outage():
    prepare(existing_group=True)
    stop_database()
    try:
        push(join())
        wait_for("the database error in the log", lambda: LOG["db_failure"] in logs())
        wait_polls()
        assert running()
    finally:
        start_database()
    push(join())
    expect_sent(DEFAULT_WELCOME, timeout=60)


# --- Task 5: updates survive a restart ----------------------------------------

def test_updates_sent_while_stopped_are_processed():
    stop_bot()
    reset_data()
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
    assert setting("verifydelay") == "30"


def test_update_that_kills_the_bot_is_not_redelivered():
    prepare({"slow_text": "STALL"})
    add_group({"verifyask": "STALL here %ACTURL"})
    push(join())
    wait_for("the bot to be mid-update", lambda: calls("sendMessage"))
    kill_bot()
    assert http("/")["pending"] == 0, "the update was not acknowledged before handling"
    start_bot()
    wait_polls()
    assert len(calls("sendMessage")) == 1, calls("sendMessage")
