"""The attempt limit, new in the rewrite: temporary removals until a group's limit is reached."""
from harness import *
from scenarios.verification import (KICKED_ANNOUNCEMENT, KICKED_TEMPORARY, VERIFIED_ANNOUNCEMENT,
                                    verify_on_the_page)

INVALID_LIMIT = "Please give a whole number from 1 to 100, or 0 to remove the limit."


def join_and_be_challenged():
    seen = len(sent())
    joined = join()
    push(joined)
    expect_new(seen, DEFAULT_WELCOME)
    # An earlier, verified record may still be there until the new one replaces it.
    wait_for("an unverified record", lambda: verified_flags(ALICE["id"]) == (False, False))
    return joined


def run_out_of_time():
    """Alice joins and lets the time run out; returns "temporary" or "for good"."""
    before = len(bans())
    join_and_be_challenged()
    expire_all()
    wait_for("the ban", lambda: len(bans()) > before)
    user, length = bans()[-1]
    assert user == ALICE["id"], bans()
    if length is None:
        return "for good"
    assert 100 <= length <= 140, bans()
    return "temporary"


def with_limit(limit):
    prepare()
    add_group({"max_attempts": str(limit)} if limit else {})


def announced(text):
    return len([t for t in sent() if text in t])


@new_only
def test_attempts_without_a_limit_there_is_always_another_try():
    with_limit(None)
    assert [run_out_of_time() for _ in range(4)] == ["temporary"] * 4
    assert removal_causes() == ["VERIFYEXPIRE"] * 4, removal_causes()
    wait_for("four announcements", lambda: announced(KICKED_TEMPORARY) == 4)
    assert announced(KICKED_ANNOUNCEMENT) == 0, sent()


@new_only
def test_attempts_the_third_failure_is_for_good_with_a_limit_of_three():
    with_limit(3)
    assert [run_out_of_time() for _ in range(3)] == ["temporary", "temporary", "for good"]
    expect_sent(KICKED_ANNOUNCEMENT)
    assert announced(KICKED_TEMPORARY) == 2, sent()


@new_only
def test_attempts_a_ban_for_good_starts_the_count_afresh():
    with_limit(2)
    assert [run_out_of_time() for _ in range(3)] == ["temporary", "for good", "temporary"]


@new_only
def test_attempts_success_resets_the_count():
    with_limit(2)
    assert run_out_of_time() == "temporary"
    join_and_be_challenged()
    verify_on_the_page()
    expect_sent(VERIFIED_ANNOUNCEMENT)
    assert run_out_of_time() == "temporary"


@new_only
def test_attempts_xeverify_resets_the_count():
    with_limit(2)
    assert run_out_of_time() == "temporary"
    joined = join_and_be_challenged()
    push(message("/xeverify", reply_to_message=joined))
    expect_sent("Alice has been verified")
    assert run_out_of_time() == "temporary"


@new_only
def test_attempts_lowering_the_limit_makes_the_next_failure_final():
    with_limit(3)
    assert [run_out_of_time() for _ in range(2)] == ["temporary"] * 2
    ask("/xesetmaxattempts 1")
    assert run_out_of_time() == "for good"


@new_only
def test_attempts_are_counted_only_while_a_limit_is_set():
    with_limit(None)
    assert run_out_of_time() == "temporary"
    ask("/xesetmaxattempts 2")
    assert [run_out_of_time() for _ in range(2)] == ["temporary", "for good"]


@new_only
def test_attempts_command_takes_one_to_a_hundred_or_zero():
    prepare(existing_group=True)
    assert ask("/xesetmaxattempts").startswith("Invalid arguments.")
    for bad in ("101", "-1", "1.5", "many"):
        assert ask(f"/xesetmaxattempts {bad}") == INVALID_LIMIT, bad
        assert setting("max_attempts") == "", (bad, setting("max_attempts"))
    assert ask("/xesetmaxattempts 1") == "Members who run out of time are now banned for good the first time."
    assert setting("max_attempts") == "1"
    assert ask("/xesetmaxattempts 100") == "Members now have 100 attempts to verify before they are banned for good."
    assert setting("max_attempts") == "100"
    assert ask("/xesetmaxattempts 0") == "The attempt limit is off. Members who run out of time can try again."
    assert setting("max_attempts") == ""
