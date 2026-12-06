"""Admin commands: parsing, /xesetmessage rules, anonymous admins."""
from harness import *


# --- Task 6: commands followed by a new line ----------------------------------

def test_newline_after_command():
    prepare(existing_group=True)
    for command in ("/xesetmessage", "/xesetmessage@TestBot"):
        seen = len(sent())
        push(message(command + "\nLine one of %NAME\nline two %ACTURL"))
        expect_new(seen, SAVED)
        assert setting("verifyask") == "Line one of %NAME\nline two %ACTURL", setting("verifyask")
    push(message("/xesetverifytime\n12"))
    expect_sent("verification time to 12 minutes")


# --- Task 7: unusable welcome messages are rejected ---------------------------

OLD = "Old welcome %ACTURL"


def expect_rejected(text, reason):
    prepare()
    add_group({"verifyask": OLD})
    push(message("/xesetmessage " + text))
    expect_sent(reason)
    wait_polls()
    assert setting("verifyask") == OLD, setting("verifyask")
    assert not [t for t in sent() if SAVED in t], sent()


def test_reject_message_without_link():
    expect_rejected("Please verify at ACTURL friends", "%ACTURL must appear")


def test_reject_message_too_short():
    expect_rejected("Hi %ACTURL", "too short")


def test_reject_message_with_bad_html():
    expect_rejected("Hi <friend>, verify at %ACTURL", "can't parse entities")


def test_accepted_message_is_previewed():
    prepare(existing_group=True)
    push(message("/xesetmessage <b>Hello</b> %NAME, %DURATION minutes: %ACTURL"))
    expect_sent(SAVED)
    preview = calls("sendMessage", accepted_only=True)[0]
    assert preview["parse_mode"] == "HTML", preview
    assert preview["text"].startswith("<b>Hello</b> "), preview
    assert "%" not in preview["text"].split("https://")[0], preview


def test_failed_save_is_not_confirmed():
    prepare()
    add_group({"verifyask": OLD})
    with saves_refused():
        push(message("/xesetmessage A new welcome %ACTURL"))
        expect_sent("couldn't save")
        wait_polls()
        assert not [t for t in sent() if SAVED in t], sent()


# --- Task 10: anonymous admins ------------------------------------------------


def test_anonymous_admin_can_set_the_message():
    prepare(existing_group=True)
    push(message("/xesetmessage Anonymous welcome %ACTURL",
                 sender_chat={"id": GROUP}, **{"from": ANONYMOUS}))
    expect_sent(SAVED)
    assert setting("verifyask") == "Anonymous welcome %ACTURL"


def test_other_bots_and_channels_cannot_run_commands():
    prepare()
    add_group({"verifyask": OLD})
    other = {"id": 42, "is_bot": True, "first_name": "Other"}
    channel = {"id": 136817688, "is_bot": True, "first_name": "Channel", "username": "Channel_Bot"}
    push(message("/xesetmessage From a bot %ACTURL", **{"from": other}))
    push(message("/xesetmessage From a channel %ACTURL", sender_chat={"id": -100555}, **{"from": channel}))
    wait_polls(5)
    assert sent() == [], sent()
    assert setting("verifyask") == OLD


# --- Filter and attack mode commands -------------------------------------------

FILTERS = ["attackmode", "phraseban", "kicknohandle", "kicknoicons", "kickblacklisted",
           "kickunverifiedmedia", "verifyannounce", "verifymute", "mediadelay", "dontdeletejoinmessage"]


def test_every_filter_can_be_switched_on_and_off():
    prepare(existing_group=True)
    for name in FILTERS:
        assert ask(f"/xenablefilter {name}") == f"Successfully enabled the feature '{name}'."
        assert setting(name) == "1", (name, setting(name))
        assert ask(f"/xdisablefilter {name}") == f"Successfully disabled the feature '{name}'."
        assert setting(name) == "0", (name, setting(name))


def test_filter_names_in_any_letter_case():
    prepare(existing_group=True)
    assert ask("/xenablefilter PhraseBAN") == "Successfully enabled the feature 'phraseban'."
    assert setting("phraseban") == "1"
    assert ask("/xdisablefilter PHRASEBAN") == "Successfully disabled the feature 'phraseban'."
    assert setting("phraseban") == "0"


def test_filter_commands_need_a_name():
    prepare(existing_group=True)
    for command in ("/xenablefilter", "/xdisablefilter"):
        assert ask(command).startswith("Invalid arguments."), command


def test_unknown_filter_names_are_refused():
    prepare(existing_group=True)
    for command in ("/xenablefilter nonsense", "/xdisablefilter nonsense"):
        assert ask(command) == "The feature 'nonsense' doesn't exist.", command


def test_attack_mode_commands():
    prepare(existing_group=True)
    assert ask("/xeattackenable").startswith("Attack mode ENABLED.")
    assert setting("attackmode") == "1"
    assert ask("/xeattackdisable").startswith("Attack mode DISABLED.")
    assert setting("attackmode") == "0"


@differs("Q4", legacy="smartdetect can be switched on, and does nothing",
         rust="smartdetect is refused like any unknown name")
def test_smartdetect_filter():
    prepare(existing_group=True)
    reply = ask("/xenablefilter smartdetect")
    if TARGET_NAME == "legacy":
        assert reply == "Successfully enabled the feature 'smartdetect'.", reply
        assert setting("smartdetect") == "1"
    else:
        assert reply == "The feature 'smartdetect' doesn't exist.", reply


@differs("N2", legacy="Says the feature was enabled even when saving failed",
         rust="Does not confirm a change that was not saved")
def test_filter_change_that_cannot_be_saved():
    prepare(existing_group=True)
    with saves_refused():
        seen = len(sent())
        push(message("/xenablefilter phraseban"))
        wait_polls()
        if TARGET_NAME == "legacy":
            assert sent()[seen:] == ["Successfully enabled the feature 'phraseban'."], sent()
        else:
            assert not [t for t in sent()[seen:] if "Successfully enabled" in t], sent()
    assert setting("phraseban") == "0"


# --- Value commands, language, permissions ------------------------------------------

def test_verify_time_command():
    prepare(existing_group=True)
    assert ask("/xesetverifytime").startswith("Invalid arguments.")
    assert ask("/xesetverifytime soon") == "I couldn't understand the value soon, it should be a number."
    assert setting("verifydelay") == "30"
    assert ask("/xesetverifytime 45") == "Successfully changed the verification time to 45 minutes."
    assert setting("verifydelay") == "45"


def test_media_time_command():
    prepare(existing_group=True)
    assert ask("/xesetmediatime").startswith("Invalid arguments.")
    assert ask("/xesetmediatime later") == "I couldn't understand the value later, it should be a number."
    assert ask("/xesetmediatime 7") == "Successfully changed the media delay to 7 hours."
    assert setting("mediadelaytime") == "7"


@differs("Q7", legacy="A negative verification time is accepted",
         rust="Negative and fractional numbers get the 'couldn't understand' reply")
def test_number_commands_with_negative_values():
    prepare(existing_group=True)
    reply = ask("/xesetverifytime -5")
    if TARGET_NAME == "legacy":
        assert reply == "Successfully changed the verification time to -5 minutes.", reply
    else:
        assert reply == "I couldn't understand the value -5, it should be a number.", reply
        assert setting("verifydelay") == "30"


def test_language_command():
    prepare(existing_group=True)
    assert ask("/xesetlang").startswith("Invalid arguments.")
    assert ask("/xesetlang xx") == "Sorry, I don't support the language 'xx' yet."
    assert setting("language") == "en"
    assert ask("/xesetlang DE") == "Die Spracheinstellung wurde erfolgreich auf Deutsch gestellt."
    assert setting("language") == "de"


def test_replies_use_the_groups_language():
    prepare({"member_status": "member"}, existing_group=True)
    change_setting("language", "de")
    reply = ask("/xenablefilter phraseban")
    # The "ü" in this string is damaged in de-de.ql itself, so only the start is compared.
    assert reply.startswith("Entschuldige, du hast nicht die Erlaubnis diese Aktion auszuf"), reply


def test_invalidate_rereads_settings():
    prepare()
    add_group({"verifyask": "You have %DURATION minutes: %ACTURL"})
    seen = len(sent())
    push(join())
    expect_new(seen, "You have 30 minutes")
    change_setting("verifydelay", "5")
    ask("/xeinvalidate")
    seen = len(sent())
    push(join())
    expect_new(seen, "You have 5 minutes")


def test_setmessage_without_text():
    prepare(existing_group=True)
    assert ask("/xesetmessage").startswith("Invalid arguments.")
    assert setting("verifyask") == ""


def test_non_admins_are_refused():
    prepare({"member_status": "member"}, existing_group=True)
    for command in ("/xenablefilter phraseban", "/xesetverifytime 5", "/xesetlang de"):
        assert ask(command) == "Sorry, you don't have permission to perform that action.", command
    assert setting("phraseban") == "0" and setting("verifydelay") == "30" and setting("language") == "en"


def test_unknown_commands_are_ignored():
    prepare(existing_group=True)
    push(message("/xenotacommand 5"))
    push(message("just chatting"))
    wait_polls()
    assert sent() == [], sent()


def test_commands_addressed_to_this_bot():
    prepare(existing_group=True)
    assert ask("/xesetverifytime@TestBot 12") == "Successfully changed the verification time to 12 minutes."


@differs("Q11", legacy="A command addressed to @testbot in another letter case is ignored",
         rust="The bot's name is matched in any letter case")
def test_command_addressed_in_another_letter_case():
    prepare(existing_group=True)
    seen = len(sent())
    push(message("/xesetverifytime@testbot 12"))
    if TARGET_NAME == "legacy":
        wait_polls()
        assert sent()[seen:] == [], sent()
        assert setting("verifydelay") == "30"
    else:
        expect_new(seen, "verification time to 12 minutes")
