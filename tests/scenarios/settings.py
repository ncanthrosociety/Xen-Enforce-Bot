"""Stored text: Cyrillic, emoji and accents."""
from harness import *


# --- Task 8: Cyrillic and emoji -----------------------------------------------

def test_cyrillic_and_emoji_round_trip():
    prepare(existing_group=True)
    text = "Привет %NAME 🎉 café %ACTURL"
    push(message("/xesetmessage " + text))
    expect_sent(SAVED)
    assert setting("verifyask") == text, setting("verifyask")
    seen = len(sent())
    push(join())
    expect_new(seen, "Привет Alice 🎉 café https://")


def test_accented_message_is_stored_correctly():
    prepare(existing_group=True)
    push(message("/xesetmessage Café Zürich %ACTURL"))
    expect_sent(SAVED)
    assert setting("verifyask") == "Café Zürich %ACTURL", setting("verifyask")


def test_existing_accented_message_reads_the_same():
    prepare()
    add_group({"verifyask": "Café Zürich, señor %ACTURL"})
    push(join())
    expect_sent("Café Zürich, señor https://")


def test_cyrillic_name_in_filter_reply():
    prepare()
    add_group({"attackmode": "1"})
    boris = {"id": 555, "is_bot": False, "first_name": "Борис"}
    push(message(new_chat_members=[boris]))
    expect_sent("Борис was removed")


# --- Defaults, placeholders, clean-up, rejoining and languages -----------------------------

def test_settings_new_group_defaults():
    prepare()
    push(join())
    expect_sent(DEFAULT_WELCOME)
    wait_for("a verify row", lambda: verify_rows() == 1)
    expected = {"language": "en", "verifyannounce": "1", "verifydelay": "30", "mediadelaytime": "30",
                "verifyask": "", "verifymessage": "", "attackmode": "0", "phraseban": "0",
                "kicknohandle": "0", "kicknoicons": "0", "kickblacklisted": "0",
                "kickunverifiedmedia": "0", "verifymute": "0", "mediadelay": "0",
                "dontdeletejoinmessage": "0"}
    for name, value in expected.items():
        assert setting(name) == value, (name, setting(name))


def test_settings_welcome_placeholders():
    prepare()
    add_group({"verifyask": "Hi %NAME! You have %DURATION minutes: %ACTURL (%NAME, %DURATION)"})
    seen = len(sent())
    push(join())
    welcome = expect_new(seen, "Hi Alice!")
    assert re.fullmatch(r"Hi Alice! You have 30 minutes: https://verify\.example\.org/\?actid=\S+ \(Alice, 30\)",
                        welcome), welcome


def test_settings_welcome_uses_the_groups_verify_time():
    prepare()
    add_group({"verifyask": "Time: %DURATION %ACTURL", "verifydelay": "7"})
    seen = len(sent())
    push(join())
    expect_new(seen, "Time: 7 ")


def test_settings_cleanup_deletes_replies_after_their_lifetime():
    prepare()
    add_group({"attackmode": "1"})
    push(join())
    expect_sent("attack mode is enabled")
    reply = message_id_of("attack mode is enabled")
    wait_for("the reply to be queued", lambda: reply in cleanup_entries())
    assert reply not in deletions(), "deleted before its lifetime was up"
    age_cleanup()
    wait_for("the reply to be deleted", lambda: reply in deletions(), timeout=60)
    wait_for("the entry to be removed", lambda: reply not in cleanup_entries())


def test_settings_rejoining_replaces_the_earlier_record():
    prepare(existing_group=True)
    first = join_and_get_challenge()
    second = join_and_get_challenge()
    assert first != second
    assert verify_rows() == 1 and challenge_ids() == [second], challenge_ids()


LANGUAGES = ["en", "de", "fr", "ru", "uk", "fu"]


def test_settings_every_language_confirms_in_its_own_words():
    prepare(existing_group=True)
    for code in LANGUAGES:
        expected = translated(code, "locale/languageChanged")
        # One string in the German file is damaged; compare only up to the damage.
        expected = expected.split("�")[0]
        reply = ask(f"/xesetlang {code}")
        assert reply.startswith(expected), (code, reply)
        assert setting("language") == code


def test_settings_missing_translations_fall_back_to_english():
    prepare(existing_group=True)
    assert translated("de", "basic/commands/badArgs") is None
    change_setting("language", "de")
    assert ask("/xenablefilter").startswith("Invalid arguments.")
