"""Filters applied when a member joins: attack mode, no handle, no photo, mute, and their order."""
from harness import *

ATTACK_REPLY = "Alice was removed from the chat -- attack mode is enabled, no new joins are accepted."
NO_HANDLE_REPLY = "Alice was removed from the chat as they don't have a handle/username and 'kicknohandle' is turned on."
NO_ICON_REPLY = "Alice was removed from the chat as they don't have any icons and 'kicknoicons' is turned on."


def join_with_filters(options, **fake):
    """A member joins a group with the given settings; returns the join update."""
    prepare(fake)
    add_group(options)
    joined = join()
    push(joined)
    return joined


def expect_removed(reply, cause, seconds):
    expect_sent(reply)
    wait_for("the ban", lambda: bans())
    user, length = bans()[-1]
    assert user == ALICE["id"] and length is not None and seconds - 10 <= length <= seconds + 10, bans()
    assert removal_causes() == [cause], removal_causes()


def expect_no_challenge():
    wait_polls()
    assert verify_rows() == 0
    assert not [t for t in sent() if "verify.example.org" in t or DEFAULT_WELCOME in t], sent()


@differs("Q13", legacy="Attack mode removes the member and later deletes only the bot's reply",
         rust="The join message is deleted later too, as the README says")
def test_join_attack_mode_removes_new_members():
    joined = join_with_filters({"attackmode": "1"})
    expect_removed(ATTACK_REPLY, "ATTACKMODEON", 360)
    expect_no_challenge()
    entries = cleanup_entries()
    if TARGET_NAME == "legacy":
        assert len(entries) == 1 and joined["message_id"] not in entries, entries
    else:
        assert joined["message_id"] in entries and len(entries) == 2, entries


def test_join_without_a_handle_is_removed():
    joined = join_with_filters({"kicknohandle": "1"})
    expect_removed(NO_HANDLE_REPLY, "KICKNOHANDLE", 120)
    expect_no_challenge()
    entries = cleanup_entries()
    assert joined["message_id"] in entries and len(entries) == 2, entries


def test_join_with_a_handle_passes_the_handle_filter():
    prepare()
    add_group({"kicknohandle": "1"})
    push(message(new_chat_members=[dict(ALICE, username="alice_a")]))
    expect_sent("Welcome @alice_a, to the chat!")
    assert bans() == [] and removal_causes() == [], (bans(), removal_causes())


def test_join_without_a_photo_is_removed_and_recorded():
    joined = join_with_filters({"kicknoicons": "1"}, photo_count=0)
    expect_removed(NO_ICON_REPLY, "KICKNOICONS", 120)
    expect_no_challenge()
    entries = cleanup_entries()
    assert joined["message_id"] in entries and len(entries) == 2, entries


def test_join_attack_mode_wins_over_the_other_filters():
    join_with_filters({"attackmode": "1", "kicknohandle": "1", "kicknoicons": "1"}, photo_count=0)
    expect_removed(ATTACK_REPLY, "ATTACKMODEON", 360)
    wait_polls()
    assert len(bans()) == 1 and len(sent()) == 1, (bans(), sent())


def test_join_no_handle_wins_over_no_photo():
    join_with_filters({"kicknohandle": "1", "kicknoicons": "1"}, photo_count=0)
    expect_removed(NO_HANDLE_REPLY, "KICKNOHANDLE", 120)
    wait_polls()
    assert len(bans()) == 1 and len(sent()) == 1, (bans(), sent())


def test_join_muted_member_is_still_challenged():
    join_with_filters({"verifymute": "1"})
    expect_sent(DEFAULT_WELCOME)
    wait_for("a verify row", lambda: verify_rows() == 1)
    mute = restrictions()[-1]
    assert int(mute["user_id"]) == ALICE["id"], mute
    assert str(mute["can_send_messages"]).lower() in ("false", "0"), mute
    assert bans() == [] and removal_causes() == []


def test_join_no_filters_means_only_a_challenge():
    join_with_filters({})
    expect_sent(DEFAULT_WELCOME)
    wait_for("a verify row", lambda: verify_rows() == 1)
    assert bans() == [] and restrictions() == [] and removal_causes() == []
