"""Welcome messages, /xeverify, members added by others, names shown literally."""
from harness import *


# --- Task 3: unusable welcome messages ---------------------------------------

def test_bad_html_welcome_falls_back_to_plain_text():
    prepare()
    add_group({"verifyask": "Hi <friend> %NAME, go to %ACTURL"})
    push(join())
    welcome = expect_sent("Hi <friend> Alice, go to https://verify.example.org/")
    wait_for("a verify row", lambda: verify_rows() == 1)
    assert "parse_mode" not in calls("sendMessage", accepted_only=True)[-1], welcome
    assert LOG["bad_markup"] in logs()


def test_unsendable_welcome_falls_back_to_default():
    prepare({"reject_text": "UNSENDABLE"})
    add_group({"verifyask": "UNSENDABLE welcome %ACTURL"})
    push(join())
    expect_sent(DEFAULT_WELCOME)
    wait_for("a verify row", lambda: verify_rows() == 1)


def test_nothing_delivered_means_no_verify_row():
    prepare({"reject_all_sends": True}, existing_group=True)
    push(join())
    wait_for("the failure in the log", lambda: LOG["undelivered"] in logs())
    wait_polls()
    assert verify_rows() == 0
    assert running()
    assert LOG["error_marker"] not in logs(), logs()[-3000:]


# --- Task 9: /xeverify --------------------------------------------------------


def check_manual_verify(joined):
    prepare(existing_group=True)
    push(joined)
    wait_for("a verify row", lambda: verify_rows() == 1)
    push(message("/xeverify", reply_to_message=joined))
    expect_sent("Alice has been verified")
    assert verified_flags(ALICE["id"]) == (True, True), verified_flags(ALICE["id"])
    expire_all()
    time.sleep(20)  # Longer than the interval between expiry checks.
    assert bans() == [], bans()
    assert verify_rows() == 1


def test_xeverify_join_message():
    check_manual_verify(join())


def test_xeverify_member_added_by_someone_else():
    check_manual_verify(message(new_chat_members=[ALICE], **{"from": BOB}))


def test_xeverify_with_nothing_to_verify():
    prepare(existing_group=True)
    push(message("/xeverify", reply_to_message=message("hello")))
    expect_sent("no verification on record for Alice")
    push(message("/xeverify"))
    expect_sent("You must reply")


# --- Task 14: members added by a bot or anonymous admin are challenged --------


def check_added_member_is_challenged(sender, **extra):
    prepare(existing_group=True)
    push(message(new_chat_members=[ALICE], **{"from": sender}, **extra))
    expect_sent(DEFAULT_WELCOME)
    wait_for("a verify row for the new member", lambda: member_ids() == [ALICE["id"]])


def test_member_added_by_anonymous_admin_is_challenged():
    check_added_member_is_challenged(ANONYMOUS, sender_chat={"id": GROUP})


def test_member_added_by_another_bot_is_challenged():
    check_added_member_is_challenged(OTHER_BOT)


def test_added_bots_are_not_challenged():
    prepare(existing_group=True)
    push(message(new_chat_members=[{"id": 43, "is_bot": True, "first_name": "Helper"}],
                 **{"from": OTHER_BOT}))
    wait_polls(5)
    assert sent() == [], sent()
    assert verify_rows() == 0


def test_bot_introduces_itself_when_added_anonymously():
    prepare()
    me = {"id": 1, "is_bot": True, "first_name": "Test", "username": "TestBot"}
    push(message(new_chat_members=[me], sender_chat={"id": GROUP}, **{"from": ANONYMOUS}))
    expect_sent("Welcome to Xen Enforce bot")
    wait_polls()
    assert verify_rows() == 0


# --- Member names are shown literally -----------------------------------------

MARKUP_NAME = '<a href="https://spam.example">Free & easy</a>'
ESCAPED_NAME = "&lt;a href=&quot;https://spam.example&quot;&gt;Free &amp; easy&lt;/a&gt;"


def join_as(name):
    member = dict(ALICE, first_name=name)
    return message(new_chat_members=[member], **{"from": member})


def expect_html(fragment):
    expect_sent(fragment)
    params = [p for p in calls("sendMessage", accepted_only=True) if fragment in p["text"]][-1]
    assert params.get("parse_mode") == "HTML", params
    assert "<a href" not in params["text"], params["text"]
    return params["text"]


def test_name_is_literal_in_default_welcome():
    prepare(existing_group=True)
    push(join_as(MARKUP_NAME))
    expect_html(f"Welcome {ESCAPED_NAME}, to the chat!")


def test_name_is_literal_in_custom_welcome():
    prepare()
    add_group({"verifyask": "<b>Hello</b> %NAME, verify at %ACTURL"})
    push(join_as(MARKUP_NAME))
    expect_html(f"<b>Hello</b> {ESCAPED_NAME}, verify at https://verify.example.org/")


def test_plain_text_welcome_shows_the_name_unchanged():
    # Refuse the HTML attempt, so the same text goes out without formatting.
    prepare({"reject_text": "&lt;"})
    add_group({"verifyask": "<b>Hello</b> %NAME, verify at %ACTURL"})
    push(join_as(MARKUP_NAME))
    text = expect_sent(f"<b>Hello</b> {MARKUP_NAME}, verify at")
    params = [p for p in calls("sendMessage", accepted_only=True) if p["text"] == text][-1]
    assert "parse_mode" not in params, params


def test_name_cannot_smuggle_in_placeholders():
    prepare()
    add_group({"verifyask": "Hello %NAME, you have %DURATION minutes: %ACTURL"})
    push(join_as("%ACTURL %DURATION"))
    expect_sent("Hello %ACTURL %DURATION, you have 30 minutes: https://verify.example.org/")


def check_announcement(options, expected):
    prepare({"member_name": MARKUP_NAME})
    add_group(options)
    push(join())
    wait_for("a verify row", lambda: verify_rows() == 1)
    mark_all_verified()
    expect_html(expected)


def test_name_is_literal_in_default_announcement():
    check_announcement({}, f"{ESCAPED_NAME} has successfully completed verification.")


def test_name_is_literal_in_custom_announcement():
    check_announcement({"verifymessage": "<i>Welcome</i> %NAME!"}, f"<i>Welcome</i> {ESCAPED_NAME}!")


# --- Expiry and success (verification time, removal, announcements) -------------------------

KICKED_ANNOUNCEMENT = "Alice was removed from the chat because they failed to verify."
# What the new program says when the member can rejoin.
KICKED_TEMPORARY = "Alice was removed from the chat -- if they're not a bot, they can rejoin in two minutes."
VERIFIED_ANNOUNCEMENT = "Alice has successfully completed verification."


def join_and_wait(options=None):
    """Alice joins a group with these settings; returns (join update, welcome message id)."""
    prepare()
    add_group(options or {})
    joined = join()
    push(joined)
    expect_sent(DEFAULT_WELCOME)
    wait_for("a verify row", lambda: verify_rows() == 1)
    return joined, message_id_of(DEFAULT_WELCOME)


def let_the_time_run_out():
    expire_all()


def verify_on_the_page():
    assert VERIFIED in submit("hcaptcha", "good-token", actid=challenge_ids()[-1])


@differs("Q2", legacy="Running out of time bans permanently, and says they failed to verify",
         rust="Running out of time bans for 2 minutes and says they can rejoin (until an admin sets "
              "an attempt limit)")
def test_expiry_removes_the_member():
    joined, welcome = join_and_wait()
    let_the_time_run_out()
    wait_for("the ban", lambda: bans(), timeout=60)
    user, length = bans()[-1]
    assert user == ALICE["id"], bans()
    if TARGET_NAME == "legacy":
        assert length is None, bans()
    else:
        assert length is not None and 100 <= length <= 140, bans()
    assert removal_causes() == ["VERIFYEXPIRE"], removal_causes()
    wait_for("both messages deleted", lambda: {joined["message_id"], welcome} <= set(deletions()))
    expect_sent(KICKED_ANNOUNCEMENT if TARGET_NAME == "legacy" else KICKED_TEMPORARY)
    assert verify_rows() == 0


def test_expiry_is_silent_when_announcements_are_off():
    joined, welcome = join_and_wait({"verifyannounce": "0"})
    let_the_time_run_out()
    wait_for("the ban", lambda: bans(), timeout=60)
    wait_for("both messages deleted", lambda: {joined["message_id"], welcome} <= set(deletions()))
    wait_polls()
    assert not [t for t in sent() if "removed from the chat" in t], sent()


def test_success_deletes_both_messages_and_announces():
    joined, welcome = join_and_wait()
    verify_on_the_page()
    expect_sent(VERIFIED_ANNOUNCEMENT)
    wait_for("both messages deleted", lambda: {joined["message_id"], welcome} <= set(deletions()))
    assert verified_flags(ALICE["id"]) == (True, False)
    assert bans() == [], bans()


def test_success_announcement_is_deleted_after_its_lifetime():
    join_and_wait()
    verify_on_the_page()
    expect_sent(VERIFIED_ANNOUNCEMENT)
    announcement = message_id_of(VERIFIED_ANNOUNCEMENT)
    wait_for("the announcement to be queued", lambda: announcement in cleanup_entries())
    assert announcement not in deletions(), "deleted before its lifetime was up"
    age_cleanup()
    wait_for("the announcement to be deleted", lambda: announcement in deletions())
    wait_for("the entry to be removed", lambda: announcement not in cleanup_entries())


def test_success_keeps_the_join_message_when_asked():
    joined, welcome = join_and_wait({"dontdeletejoinmessage": "1"})
    verify_on_the_page()
    expect_sent(VERIFIED_ANNOUNCEMENT)
    wait_for("the welcome deleted", lambda: welcome in deletions())
    assert joined["message_id"] not in deletions(), deletions()


def test_success_with_a_custom_message():
    join_and_wait({"verifymessage": "<i>Welcome aboard</i> %NAME!"})
    verify_on_the_page()
    expect_html("<i>Welcome aboard</i> Alice!")


def test_success_is_silent_when_announcements_are_off():
    joined, welcome = join_and_wait({"verifyannounce": "0"})
    verify_on_the_page()
    wait_for("both messages deleted", lambda: {joined["message_id"], welcome} <= set(deletions()))
    wait_polls()
    assert not [t for t in sent() if VERIFIED_ANNOUNCEMENT in t], sent()


@differs("N3", legacy="Submitting the page again resets the recorded verification time",
         rust="The verified time stays as first recorded")
def test_success_resubmitting_keeps_the_verified_time():
    join_and_wait()
    verify_on_the_page()
    expect_sent(VERIFIED_ANNOUNCEMENT)
    mark_all_verified(seconds_ago=7200)
    assert verified_age() >= 7200
    submit("hcaptcha", "good-token", actid=challenge_ids()[-1])
    if TARGET_NAME == "legacy":
        assert verified_age() < 600, verified_age()
    else:
        assert verified_age() >= 7200, verified_age()


def test_xeverify_without_a_reply():
    prepare(existing_group=True)
    assert ask("/xeverify") == "You must reply to a message to use this function."
