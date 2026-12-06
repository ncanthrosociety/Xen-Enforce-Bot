"""Storage behaviour every target must have, checked only through target operations."""
from harness import *


def test_settings_start_with_defaults_and_can_be_changed():
    reset_data()
    add_group()
    assert setting("language") == "en", setting("language")
    assert setting("verifydelay") == "30", setting("verifydelay")
    assert setting("attackmode") == "0", setting("attackmode")
    assert setting("verifyask") == "", setting("verifyask")
    change_setting("attackmode", "1")
    change_setting("verifydelay", "5")
    change_setting("verifyask", "Café Zürich, привет 🚫 %ACTURL")
    assert setting("attackmode") == "1" and setting("verifydelay") == "5"
    assert setting("verifyask") == "Café Zürich, привет 🚫 %ACTURL", setting("verifyask")


def test_settings_can_be_given_when_a_group_is_created():
    reset_data()
    add_group({"kicknoicons": "1", "verifydelay": "7", "verifyask": "Hi %NAME"})
    assert setting("kicknoicons") == "1" and setting("verifydelay") == "7"
    assert setting("verifyask") == "Hi %NAME"


def test_a_stored_record_is_found_and_marked_verified():
    reset_data()
    seed_verification("link-for-data-scenario-0000000001")
    assert verify_rows() == 1 and member_ids() == [1]
    assert not is_verified("link-for-data-scenario-0000000001")
    assert verified_flags(1) == (False, False)
    mark_all_verified(seconds_ago=120, trusted=True)
    assert is_verified("link-for-data-scenario-0000000001")
    assert verified_flags(1) == (True, True)
    assert 115 <= verified_age() <= 130, verified_age()
    assert not is_verified("some-other-link-id")


def test_reset_data_empties_everything():
    reset_data()
    add_group()
    seed_verification("link-for-data-scenario-0000000002")
    reset_data()
    assert verify_rows() == 0 and removal_causes() == [] and cleanup_entries() == []
    add_group()
    assert setting("language") == "en"


def test_a_stored_record_can_be_expired():
    reset_data()
    seed_verification("link-for-data-scenario-0000000003")
    expire_all()
    assert verify_rows() == 1


def test_a_required_setting_the_program_does_not_know_stops_group_creation():
    reset_data()
    with settings_cannot_be_created():
        try:
            add_group()
        except Exception:
            pass
        else:
            raise AssertionError("the group was created")
    add_group()
    assert setting("language") == "en"


def test_refused_saves_leave_the_old_value():
    reset_data()
    add_group({"verifydelay": "9"})
    with saves_refused():
        try:
            change_setting("verifydelay", "5")
        except Exception:
            pass
        else:
            raise AssertionError("the save was not refused")
    assert setting("verifydelay") == "9", setting("verifydelay")
    change_setting("verifydelay", "5")
    assert setting("verifydelay") == "5"
