"""Filters for media and links: early media from unverified members, and the media delay."""
from harness import *

PHOTO = {"photo": [{"file_id": "p", "file_unique_id": "p", "width": 1, "height": 1}]}
VIDEO = {"video": {"file_id": "v", "file_unique_id": "v", "width": 1, "height": 1, "duration": 1}}
VIDEO_NOTE = {"video_note": {"file_id": "n", "file_unique_id": "n", "length": 1, "duration": 1}}
DOCUMENT = {"document": {"file_id": "d", "file_unique_id": "d"}}
EARLY_REPLY = "Alice was removed from the chat for posting media before they verified."
WARN_REPLY = "Alice, you must verify before you can post media."
DELAY_REPLY = "Alice, you must wait 30 hours to post media after you've verified."


# --- Early media and links (kickunverifiedmedia) ---------------------------------------

def expect_early_removal(posted):
    expect_deleted(posted)
    wait_for("the ban", lambda: bans())
    assert bans()[-1][0] == ALICE["id"] and abs(bans()[-1][1] - 500) <= 10, bans()
    assert removal_causes()[-1] == "KICKURLUNACTIVATED", removal_causes()


def test_media_early_photo_is_removed():
    joined_with({"kickunverifiedmedia": "1"})
    seen = len(sent())
    posted = post(**PHOTO)
    expect_new(seen, EARLY_REPLY)
    expect_early_removal(posted)


def test_media_early_links_are_removed():
    joined_with({"kickunverifiedmedia": "1"})
    for text in ("see http://x.example/a", "see https://x.example/a", "see x.example.com"):
        before = len(bans())
        posted = post(text)
        expect_deleted(posted)
        wait_for("the ban", lambda: len(bans()) > before)
    assert removal_causes() == ["KICKURLUNACTIVATED"] * 3, removal_causes()


def test_media_early_plain_text_is_kept():
    joined_with({"kickunverifiedmedia": "1"})
    expect_kept(post("hello everyone"))
    assert bans() == []


def test_media_early_verified_members_may_post():
    joined_with({"kickunverifiedmedia": "1"})
    mark_all_verified()
    expect_kept(post(**PHOTO))
    assert bans() == []


def test_media_early_members_without_a_record_are_untouched():
    prepare(existing_group=True)
    change_setting("kickunverifiedmedia", "1")
    expect_kept(post(sender=BOB, **PHOTO))


@differs("Q9", legacy='"welcome" counts as a link, because ".com" is matched as a pattern',
         rust='Only a literal ".com" counts')
def test_media_early_word_containing_com_is_not_a_link():
    joined_with({"kickunverifiedmedia": "1"})
    posted = post("welcome to the group")
    if TARGET_NAME == "legacy":
        expect_early_removal(posted)
    else:
        expect_kept(posted)
        assert bans() == []


# --- Media delay ------------------------------------------------------------------------

def test_media_delay_unverified_members_are_warned():
    joined_with({"mediadelay": "1"})
    seen = len(sent())
    posted = post("hello everyone")
    expect_new(seen, WARN_REPLY)
    expect_deleted(posted)
    assert len(cleanup_entries()) >= 1


def test_media_delay_blocks_each_kind_of_media_just_after_verifying():
    joined_with({"mediadelay": "1"})
    mark_all_verified(seconds_ago=3600)
    for extra in (PHOTO, VIDEO, VIDEO_NOTE, DOCUMENT):
        seen = len(sent())
        posted = post(**extra)
        expect_new(seen, DELAY_REPLY)
        expect_deleted(posted)


def test_media_delay_allows_text_just_after_verifying():
    joined_with({"mediadelay": "1"})
    mark_all_verified(seconds_ago=3600)
    expect_kept(post("hello everyone"))


def test_media_delay_ends():
    joined_with({"mediadelay": "1"})
    mark_all_verified(seconds_ago=31 * 3600)
    expect_kept(post(**PHOTO))


def test_media_delay_does_not_apply_to_trusted_members():
    joined_with({"mediadelay": "1"})
    mark_all_verified(seconds_ago=3600, trusted=True)
    expect_kept(post(**PHOTO))


@differs("Q10", legacy="With early media on, the delay never applies to verified members",
         rust="The delay applies whether or not early media is on")
def test_media_delay_with_early_media_filter_on():
    joined_with({"mediadelay": "1", "kickunverifiedmedia": "1"})
    mark_all_verified(seconds_ago=3600)
    posted = post(**PHOTO)
    if TARGET_NAME == "legacy":
        expect_kept(posted)
    else:
        expect_deleted(posted)
