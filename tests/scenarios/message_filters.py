"""Filters applied to messages: mute until verified, and the phrase ban."""
from harness import *


def test_message_unverified_members_messages_are_deleted_when_muted():
    joined_with({"verifymute": "1"})
    expect_deleted(post("hello everyone"))


def test_message_verified_members_messages_are_kept():
    joined_with({"verifymute": "1"})
    mark_all_verified()
    expect_kept(post("hello everyone"))


def test_message_members_without_a_record_are_untouched():
    prepare(existing_group=True)
    change_setting("verifymute", "1")
    expect_kept(post("hello everyone", BOB))


def test_message_unverified_members_messages_are_kept_without_the_filter():
    joined_with({})
    expect_kept(post("hello everyone"))


def lift_the_mute_by_verifying():
    assert VERIFIED in submit("hcaptcha", "good-token", actid=challenge_ids()[-1])


def test_message_verification_lifts_the_mute():
    joined_with({"verifymute": "1"})
    assert len(restrictions()) == 1 and str(restrictions()[0]["can_send_messages"]).lower() in ("false", "0")
    lift_the_mute_by_verifying()
    wait_for("the mute to be lifted", lambda: len(restrictions()) == 2)
    assert int(restrictions()[-1]["user_id"]) == ALICE["id"]
    assert str(restrictions()[-1]["can_send_messages"]).lower() in ("true", "1"), restrictions()[-1]


@differs("Q14", legacy="Switching verifymute off before verification leaves the member muted for good",
         rust="The member is unmuted on verification even so")
def test_message_mute_survives_the_filter_being_switched_off():
    joined_with({"verifymute": "1"})
    assert ask("/xdisablefilter verifymute").startswith("Successfully disabled")
    lift_the_mute_by_verifying()
    wait_for("the verification to be noticed", lambda: len(sent()) >= 3)
    wait_polls()
    if TARGET_NAME == "legacy":
        assert len(restrictions()) == 1, restrictions()
    else:
        wait_for("the mute to be lifted", lambda: len(restrictions()) == 2)


# --- Phrase ban ---------------------------------------------------------------------
# The phrase comes from the bot's own list at run time. It is never printed, so no
# assertion message below may contain it.

@differs("Q3", legacy="The reply names a global blacklist and a list position, and is not translated",
         rust="New reply: banned for a blocked phrase, with the member's ID, asking admins to report mistakes")
def test_message_phrase_is_banned():
    blocked = phrase()
    joined_with({"phraseban": "1"})
    seen = len(sent())
    posted = post(blocked.upper())
    reply = expect_new(seen, str(ALICE["id"]))
    if TARGET_NAME == "legacy":
        assert reply.startswith(f"Applied permanent ban for {ALICE['id']}, tripped filter 'PhraseBan' subindex "), reply
        assert "global blacklist" in reply
    else:
        assert "blocked phrase" in reply and "global" not in reply, reply
    expect_deleted(posted)
    wait_for("the ban", lambda: bans())
    assert bans()[-1] == (ALICE["id"], None), bans()
    assert "KICKSPAMPHRASE" in removal_causes(), removal_causes()


def test_message_other_text_is_not_banned_by_the_phrase_filter():
    joined_with({"phraseban": "1"})
    expect_kept(post("a perfectly ordinary message"))
    assert bans() == []


def test_message_phrase_is_ignored_when_the_filter_is_off():
    blocked = phrase()
    joined_with({})
    expect_kept(post(blocked))
    assert bans() == []


def test_message_phrase_applies_to_members_without_a_record():
    blocked = phrase()
    prepare(existing_group=True)
    change_setting("phraseban", "1")
    posted = post(blocked, BOB)
    expect_deleted(posted)
    assert bans()[-1] == (BOB["id"], None), bans()
