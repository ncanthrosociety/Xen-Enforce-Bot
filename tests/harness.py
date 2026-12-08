"""Shared helpers for the scenarios: the fake services, common steps and the chosen target."""
import functools
import json
import os
import re
import sys
import time
import urllib.parse

import targets
from support import GROUP, Pending, fetch, http, state, wait_for

TARGET_NAME = os.environ.get("TARGET", "legacy")
target = targets.load(TARGET_NAME)

# What a target provides. Scenarios use these names and know nothing of how they work.
for _name in ("start_stack", "stop_stack", "running", "logs", "start_bot", "stop_bot", "kill_bot",
              "stop_database", "start_database", "reset_data", "add_group", "phrase", "setting", "change_setting", "removal_causes", "cleanup_entries", "age_cleanup", "translated",
              "verify_rows", "member_ids", "challenge_ids", "verified_flags", "expire_all",
              "mark_all_verified", "seed_verification", "is_verified", "verified_age", "settings_cannot_be_created",
              "saves_refused", "member_link", "restart_web", "web_settings",
              "trusted_tls_request_succeeds", "wait_polls",
              "BAN_METHODS", "LOG", "INTERNAL_NAMES", "FORCED_ERROR_COMMAND", "PAGES", "LEAKS"):
    globals()[_name] = getattr(target, _name)

ALICE = {"id": 21520579, "is_bot": False, "first_name": "Alice"}
SAVED = "The join message has been successfully changed."
DEFAULT_WELCOME = "Welcome Alice, to the chat!"
_message_id = 0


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


def expect_new(seen, fragment, timeout=30):
    """Like expect_sent, ignoring the first `seen` messages."""
    return wait_for(lambda: f"a new message containing {fragment!r}; sent: {sent()}",
                    lambda: [t for t in sent()[seen:] if fragment in t], timeout)[-1]


def bans():
    """Bans Telegram accepted: (user id, seconds, or None when permanent).

    Telegram treats an end time under 30 seconds or over 366 days away as forever.
    """
    found = []
    for method in BAN_METHODS:
        for call in http("/")["calls"]:
            if call["method"] == method and call["ok"]:
                until = int(call["params"].get("until_date", 0))
                seconds = until - int(call["at"])
                forever = until == 0 or seconds < 30 or seconds > 366 * 86400
                found.append((int(call["params"]["user_id"]), None if forever else seconds))
    return found


def restrictions():
    """Parameters of the accepted restrictChatMember calls.

    The new program sends what is allowed as a `permissions` object, the current bot as separate
    parameters; either way each permission can be read by its own name.
    """
    return [{**params, **json.loads(params.get("permissions", "{}"))}
            for params in calls("restrictChatMember", accepted_only=True)]


DIFFERENCES = []


def differs(ident, legacy, rust):
    """Marks a scenario as behaving differently in the new program, and says how.

    The body checks TARGET_NAME and asserts the matching behaviour. `run_tests.py
    --differences` lists every difference.
    """
    def mark(test):
        DIFFERENCES.append((ident, test.__name__, legacy, rust))
        return test
    return mark


def new_only(test):
    """For a scenario about a new feature: pending on the current bot, never passed."""
    @functools.wraps(test)
    def run():
        if TARGET_NAME == "legacy":
            raise Pending("a new feature the current bot does not have")
        test()
    return run


def ask(command):
    """Sends a command and returns the reply to it."""
    seen = len(sent())
    push(message(command))
    wait_for(f"a reply to {command!r}", lambda: len(sent()) > seen)
    return sent()[seen]


def post(text=None, sender=ALICE, **extra):
    """A group message from `sender`; returns the update so its id can be checked."""
    posted = message(text, **{"from": sender}, **extra)
    push(posted)
    return posted


def joined_with(options):
    """Alice joins a group with these settings and has a pending verification."""
    prepare()
    add_group(options)
    push(join())
    expect_sent(DEFAULT_WELCOME)
    wait_for("a verify row", lambda: verify_rows() == 1)


def expect_deleted(posted):
    wait_for(f"message {posted['message_id']} to be deleted", lambda: posted["message_id"] in deletions())


def expect_kept(posted):
    """Absence is judged only after the bot has gone on to handle a later message."""
    later = post("a later message from someone else", BOB)
    wait_polls()
    assert later["message_id"] not in deletions() and posted["message_id"] not in deletions(), deletions()


def prepare(options=None, existing_group=False):
    """Clean database and fake API, then a freshly started bot."""
    stop_bot()
    reset_data()
    if existing_group:
        add_group()
    http("/_reset", options or {})
    start_bot()


# Members and senders shared by several areas.
BOB = {"id": 777, "is_bot": False, "first_name": "Bob"}
ANONYMOUS = {"id": 1087968824, "is_bot": True, "first_name": "Group", "username": "GroupAnonymousBot"}
OTHER_BOT = {"id": 42, "is_bot": True, "first_name": "Other", "username": "OtherBot"}


def assert_nothing_internal(html):
    for leak in LEAKS:
        assert leak not in html, (leak, html[-1500:])


# --- Verification pages, shared by the web and message scenarios ---

CHALLENGE = "MjE1MjA1NzktMTAwOTk5OQ=="
VERIFIED = "Successfully verified"
INVALID = "activation key is not valid"


def page(name, **query):
    return fetch(f"/verify/{name}?{urllib.parse.urlencode(query)}")


def submit(provider, token, actid=CHALLENGE):
    _, handler, field = PAGES[provider]
    form = {"actid": actid}
    if token is not None:
        form[field] = token
        form["g-recaptcha-response"] = token  # hCaptcha's widget sends this name too.
    return fetch("/verify/" + handler, form)


def captcha_requests():
    return http("/")["captcha"]


def join_and_get_challenge():
    seen = len(sent())
    push(join())
    welcome = expect_new(seen, "?actid=")
    actid = re.search(r"\?actid=([^\s\"<]+)", welcome).group(1)
    wait_for("the verify row", lambda: challenge_ids() == [actid])
    return actid


def message_id_of(fragment):
    """Id Telegram gave the bot's newest accepted message containing the text."""
    found = [c["message_id"] for c in http("/")["calls"]
             if c["method"] == "sendMessage" and c["ok"] and fragment in c["params"]["text"]]
    assert found, f"no accepted message containing {fragment!r}"
    return found[-1]


def deletions():
    """Ids of the messages the bot deleted."""
    return [int(p["message_id"]) for p in calls("deleteMessage", accepted_only=True)]
