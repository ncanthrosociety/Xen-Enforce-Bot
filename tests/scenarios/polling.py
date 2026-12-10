"""What the fake Telegram can answer, plus polling and outage behaviour that differs by target."""
from harness import *


# --- Fake answers: non-admin members, missing and failing profile photos -------

def test_non_admin_cannot_change_settings():
    prepare({"member_status": "member"}, existing_group=True)
    push(message("/xesetmessage Not allowed %ACTURL"))
    wait_polls()
    assert not [t for t in sent() if SAVED in t], sent()
    assert setting("verifyask") == "", setting("verifyask")


def test_member_without_profile_photo_is_removed_when_filter_is_on():
    prepare({"photo_count": 0})
    add_group({"kicknoicons": "1"})
    push(join())
    wait_for("the ban", lambda: bans())
    user, seconds = bans()[-1]
    assert user == ALICE["id"] and seconds is not None and 100 <= seconds <= 140, bans()
    assert not restrictions(), restrictions()


def test_member_with_profile_photo_is_not_removed():
    prepare({"photo_count": 2})
    add_group({"kicknoicons": "1"})
    push(join())
    expect_sent(DEFAULT_WELCOME)
    assert bans() == [], bans()


@differs("Q1", legacy="A failed profile photo lookup removes the member for 2 minutes",
         rust="A failed lookup removes nobody; the member is challenged as usual")
def test_failed_photo_lookup():
    prepare({"photo_lookup_fails": True})
    add_group({"kicknoicons": "1"})
    push(join())
    if TARGET_NAME == "legacy":
        wait_for("the ban", lambda: bans())
        assert bans()[-1][0] == ALICE["id"], bans()
    else:
        expect_sent(DEFAULT_WELCOME)
        assert bans() == [], bans()


# --- Polling and outages --------------------------------------------------------

@differs("Q8", legacy="Asks Telegram for updates several times a second while idle",
         rust="Waits on Telegram for up to 30 seconds per request: at most 3 requests in 10 seconds")
def test_requests_while_idle():
    prepare(existing_group=True)
    wait_polls()
    start = http("/")["polls"]
    time.sleep(10)
    made = http("/")["polls"] - start
    if TARGET_NAME == "legacy":
        assert made >= 5, made
    else:
        assert made <= 3, made


@differs("N1", legacy="A join arriving while the database is down is dropped, never challenged",
         rust="The join is held and the member is challenged once the database is back")
def test_join_during_a_database_outage():
    prepare(existing_group=True)
    stop_database()
    try:
        push(join())
        wait_polls()
        assert running()
    finally:
        start_database()
    push(join())  # A later event to wait for, so absence can be judged.
    expect_sent(DEFAULT_WELCOME, timeout=60)
    wait_polls()
    welcomes = [t for t in sent() if DEFAULT_WELCOME in t]
    assert len(welcomes) == (1 if TARGET_NAME == "legacy" else 2), sent()
