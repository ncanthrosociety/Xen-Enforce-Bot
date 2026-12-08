"""The new Rust program (PostgreSQL 18 + pgcrypto) as a target.

The program serves the pages and runs the bot in one process; here it runs twice, so the bot can
be stopped on its own (see compose.rust.control.yaml). It is built with `test-hooks` so that it
can be made to fail on purpose. So far the bot connects, routes and
survives errors but has no commands or filters. Every scenario that needs one of the modules still
to come is named in WAITING. Those, and any operation not available yet, are reported as pending
and never as passed.
"""
import contextlib
import os
import re
import shutil
import ssl
import subprocess
import time
import urllib.request

import support
from support import GROUP, Pending, fetch, http, state, wait_for

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APP = os.path.join(HERE, "..", "app")
COMPOSE = ["docker", "compose", "-f", os.path.join(HERE, "compose.rust.yaml"),
           "-f", os.path.join(HERE, "compose.rust.control.yaml"), "--profile", "web"]

# Throwaway values for the test database only.
ADMIN = ("test_admin", "test-only-admin-password")
APP_ACCOUNT = ("xeb_app", "test-only-app-password")
ENCRYPTION_KEY = "test-only-encryption-key-0123456789abcdef"
HASH_KEY = "test-only-hash-key-0123456789abcdefghijkl"
for name, value in (("XEB_TEST_ADMIN_USER", ADMIN[0]), ("XEB_TEST_ADMIN_PASSWORD", ADMIN[1]),
                    ("XEB_TEST_APP_USER", APP_ACCOUNT[0]), ("XEB_TEST_APP_PASSWORD", APP_ACCOUNT[1])):
    os.environ.setdefault(name, value)

# Scenarios that wait for a module, by name: a module takes its names out as it is built, and a
# scenario not named here is run. One that needs both waits for moderation, which is built after
# verification. Some of these would "pass" today only because nothing happens at all.
_VERIFICATION = (
    # attempts.py
    "test_attempts_without_a_limit_there_is_always_another_try",
    "test_attempts_the_third_failure_is_for_good_with_a_limit_of_three",
    "test_attempts_a_ban_for_good_starts_the_count_afresh",
    "test_attempts_success_resets_the_count",
    "test_attempts_xeverify_resets_the_count",
    "test_attempts_lowering_the_limit_makes_the_next_failure_final",
    "test_attempts_are_counted_only_while_a_limit_is_set",
    "test_attempts_command_takes_one_to_a_hundred_or_zero",
    # commands.py
    "test_newline_after_command",
    "test_reject_message_without_link",
    "test_reject_message_too_short",
    "test_reject_message_with_bad_html",
    "test_accepted_message_is_previewed",
    "test_failed_save_is_not_confirmed",
    "test_anonymous_admin_can_set_the_message",
    "test_other_bots_and_channels_cannot_run_commands",
    "test_verify_time_command",
    "test_number_commands_with_negative_values",
    "test_setmessage_without_text",
    "test_commands_addressed_to_this_bot",
    "test_command_addressed_in_another_letter_case",
    # join_filters.py
    "test_join_no_filters_means_only_a_challenge",
    # polling.py
    "test_non_admin_cannot_change_settings",
    "test_join_during_a_database_outage",
    # robustness.py
    "test_join_first_from_new_group",
    "test_setmessage_first_from_new_group",
    "test_bot_keeps_working_after_an_error",
    "test_settings_that_cannot_be_created_skip_the_update",
    "test_bot_survives_a_database_outage",
    "test_update_that_kills_the_bot_is_not_redelivered",
    # settings.py
    "test_cyrillic_and_emoji_round_trip",
    "test_accented_message_is_stored_correctly",
    "test_existing_accented_message_reads_the_same",
    "test_settings_new_group_defaults",
    "test_settings_welcome_placeholders",
    "test_settings_welcome_uses_the_groups_verify_time",
    "test_settings_rejoining_replaces_the_earlier_record",
    # verification.py
    "test_bad_html_welcome_falls_back_to_plain_text",
    "test_unsendable_welcome_falls_back_to_default",
    "test_nothing_delivered_means_no_verify_row",
    "test_xeverify_join_message",
    "test_xeverify_member_added_by_someone_else",
    "test_xeverify_with_nothing_to_verify",
    "test_member_added_by_anonymous_admin_is_challenged",
    "test_member_added_by_another_bot_is_challenged",
    "test_added_bots_are_not_challenged",
    "test_name_is_literal_in_default_welcome",
    "test_name_is_literal_in_custom_welcome",
    "test_plain_text_welcome_shows_the_name_unchanged",
    "test_name_cannot_smuggle_in_placeholders",
    "test_name_is_literal_in_default_announcement",
    "test_name_is_literal_in_custom_announcement",
    "test_expiry_removes_the_member",
    "test_expiry_is_silent_when_announcements_are_off",
    "test_success_deletes_both_messages_and_announces",
    "test_success_announcement_is_deleted_after_its_lifetime",
    "test_success_keeps_the_join_message_when_asked",
    "test_success_with_a_custom_message",
    "test_success_is_silent_when_announcements_are_off",
    "test_success_resubmitting_keeps_the_verified_time",
    "test_xeverify_without_a_reply",
    # web.py
    "test_web_verification_ids_cannot_be_derived",
)
_MODERATION = (
    # commands.py
    "test_every_filter_can_be_switched_on_and_off",
    "test_filter_names_in_any_letter_case",
    "test_filter_commands_need_a_name",
    "test_unknown_filter_names_are_refused",
    "test_attack_mode_commands",
    "test_smartdetect_filter",
    "test_filter_change_that_cannot_be_saved",
    "test_media_time_command",
    "test_language_command",
    "test_replies_use_the_groups_language",
    "test_invalidate_rereads_settings",
    "test_non_admins_are_refused",
    # join_filters.py
    "test_join_attack_mode_removes_new_members",
    "test_join_without_a_handle_is_removed",
    "test_join_with_a_handle_passes_the_handle_filter",
    "test_join_without_a_photo_is_removed_and_recorded",
    "test_join_attack_mode_wins_over_the_other_filters",
    "test_join_no_handle_wins_over_no_photo",
    "test_join_muted_member_is_still_challenged",
    # media_filters.py
    "test_media_early_photo_is_removed",
    "test_media_early_links_are_removed",
    "test_media_early_plain_text_is_kept",
    "test_media_early_verified_members_may_post",
    "test_media_early_members_without_a_record_are_untouched",
    "test_media_early_word_containing_com_is_not_a_link",
    "test_media_delay_unverified_members_are_warned",
    "test_media_delay_blocks_each_kind_of_media_just_after_verifying",
    "test_media_delay_allows_text_just_after_verifying",
    "test_media_delay_ends",
    "test_media_delay_does_not_apply_to_trusted_members",
    "test_media_delay_with_early_media_filter_on",
    # message_filters.py
    "test_message_unverified_members_messages_are_deleted_when_muted",
    "test_message_verified_members_messages_are_kept",
    "test_message_members_without_a_record_are_untouched",
    "test_message_unverified_members_messages_are_kept_without_the_filter",
    "test_message_verification_lifts_the_mute",
    "test_message_mute_survives_the_filter_being_switched_off",
    "test_message_phrase_is_banned",
    "test_message_other_text_is_not_banned_by_the_phrase_filter",
    "test_message_phrase_is_ignored_when_the_filter_is_off",
    "test_message_phrase_applies_to_members_without_a_record",
    # polling.py
    "test_member_without_profile_photo_is_removed_when_filter_is_on",
    "test_member_with_profile_photo_is_not_removed",
    "test_failed_photo_lookup",
    # robustness.py
    "test_error_in_filter",
    "test_updates_sent_while_stopped_are_processed",
    # settings.py
    "test_cyrillic_name_in_filter_reply",
    "test_settings_cleanup_deletes_replies_after_their_lifetime",
    "test_settings_every_language_confirms_in_its_own_words",
    "test_settings_missing_translations_fall_back_to_english",
)
WAITING = {**dict.fromkeys(_VERIFICATION, "verification"), **dict.fromkeys(_MODERATION, "moderation")}

BOOLEANS = {"attackmode", "phraseban", "kicknohandle", "kicknoicons", "kickblacklisted",
            "kickunverifiedmedia", "verifyannounce", "verifymute", "mediadelay",
            "dontdeletejoinmessage"}
TEXT_COLUMNS = ("language", "verifyask", "verifymessage")
CIPHER = "'cipher-algo=aes256, s2k-mode=1'"

# provider: (page, handler, response field)
PAGES = {"hcaptcha": ("index.php", "verify.php", "h-captcha-response"),
         "recaptcha": ("index_recaptcha.php", "verify_recaptcha.php", "g-recaptcha-response")}
# What must never appear on a page. The Rust program has no PHP or MySQL to leak; these are
# the ways a database or program failure could show through.
LEAKS = ("panicked", "sqlx", "postgres", "PgDatabaseError", "relation \"", "Access denied", "/app/src")

# Wording the scenarios look for in the bot's log, and what must never reach a reply.
LOG = {
    "bad_markup": "can't parse entities",
    "error_marker": "[error ",
    "db_failure": "the database cannot be reached",
    "settings_failure": "test_required",
    "command_error": "forced test error",
    # What these two say is settled by the modules that write them.
    "filter_error": "getUserProfilePhotos",
    "undelivered": "No challenge could be delivered",
}
INTERNAL_NAMES = ("xeb::", ".rs", "sqlx", "panicked")
FORCED_ERROR_COMMAND = "/xetesterror"
BAN_METHODS = ("banChatMember",)


def compose(*args, check=True, stdin=None):
    done = subprocess.run([*COMPOSE, *args],
                          capture_output=True, text=True, input=stdin)
    if check and done.returncode != 0:
        raise RuntimeError(f"compose {' '.join(args)} failed:\n{done.stderr}")
    return done.stdout


def sql(query):
    """Runs SQL as the database administrator, with the test keys available as :'ek' and :'hk'."""
    return compose("exec", "-T", "database", "psql", "-U", ADMIN[0], "-d", "xeb", "-v", "ON_ERROR_STOP=1",
                   "-v", f"ek={ENCRYPTION_KEY}", "-v", f"hk={HASH_KEY}", "-At", "-F", " ", stdin=query)


def _quote(text):
    return "'" + text.replace("'", "''") + "'"


def _value(column, value):
    if column in TEXT_COLUMNS:
        return _quote(value)
    if column in BOOLEANS:
        return "true" if str(value) in ("1", "true") else "false"
    return str(int(value))


def _pending(what):
    def operation(*args, **kwargs):
        raise Pending(f"{what} is not available in the rust target yet")
    return operation


# --- the stack: the database and the program's own migrate command ---

def wait_for_database():
    wait_for("the database", lambda: compose(
        "exec", "-T", "database", "pg_isready", "-q", "-h", "127.0.0.1", "-U", ADMIN[0], "-d", "xeb") is not None,
        timeout=120)


def nginx_url():
    return "http://" + compose("port", "nginx", "80").strip()


def start_stack():
    folder = support.make_certificate()
    _certs["dir"] = folder
    os.environ["TEST_CERT_DIR"] = folder
    compose("down", "-v", "--remove-orphans", check=False)
    compose("build", "migrate")
    compose("up", "-d", "--wait", "database")
    # The web service waits for the migration, which also makes the schema for the data scenarios.
    compose("up", "-d", "nginx", "telegram")
    state.web_url = nginx_url()
    state.fake_url = "http://" + compose("port", "telegram", "8081").strip()
    wait_for("the fake services", lambda: http("/"))
    wait_for("the web server", web_answers)


def web_answers():
    """nginx answers before the program does, with an error page."""
    return not fetch("/verify/xga.nav.css").startswith("HTTP")


def stop_stack():
    compose("down", "-v", "--remove-orphans", check=False)
    shutil.rmtree(_certs.pop("dir", ""), ignore_errors=True)
    os.environ.pop("TEST_CERT_DIR", None)


_certs = {}


_database = {"stopped": False}


def stop_database():
    compose("stop", "database")
    _database["stopped"] = True


def start_database():
    compose("start", "database")
    wait_for_database()
    _database["stopped"] = False


# --- stored data ---

def reset_data():
    sql("DELETE FROM verify; DELETE FROM verify_attempts; DELETE FROM removals; DELETE FROM blacklist; "
        "DELETE FROM cleanup; DELETE FROM configs;")


def add_group(settings=None):
    values = {"group_id": str(GROUP)}
    for column, value in (settings or {}).items():
        values[column] = _value(column, value)
    sql(f"INSERT INTO configs ({','.join(values)}) VALUES ({','.join(values.values())});")


def setting(column):
    cast = "::int" if column in BOOLEANS else ""
    return sql(f"SELECT {column}{cast} FROM configs WHERE group_id={GROUP};")[:-1]


def change_setting(column, value):
    sql(f"UPDATE configs SET {column}={_value(column, value)} WHERE group_id={GROUP};")


def removal_causes():
    return sql(f"SELECT cause FROM removals WHERE group_id={GROUP} ORDER BY id;").split()


def cleanup_entries():
    return [int(x) for x in sql(f"SELECT message_id FROM cleanup WHERE group_id={GROUP} ORDER BY message_id;").split()]


def age_cleanup():
    sql("UPDATE cleanup SET created_at=created_at-1000000;")


def verify_rows():
    return int(sql(f"SELECT COUNT(*) FROM verify WHERE group_id={GROUP};").strip())


def member_ids():
    return [int(x) for x in sql(
        f"SELECT pgp_sym_decrypt(user_enc, :'ek')::bigint FROM verify WHERE group_id={GROUP} ORDER BY id;").split()]


def verified_flags(member):
    flags = sql(f"SELECT verified::int, trusted::int FROM verify WHERE group_id={GROUP} "
                f"AND user_hash=hmac({_quote(str(member))}, :'hk', 'sha256');").split()
    return tuple(flag == "1" for flag in flags)


def expire_all():
    sql("UPDATE verify SET expires_at=1;")


def mark_all_verified(seconds_ago=0, trusted=False):
    sql(f"UPDATE verify SET verified=true, trusted={'true' if trusted else 'false'}, "
        f"verified_at=extract(epoch from now())::bigint-{int(seconds_ago)};")


def verified_age():
    return int(sql("SELECT extract(epoch from now())::bigint - verified_at FROM verify;").strip())


def seed_verification(challenge):
    sql("DELETE FROM verify;")
    sql("INSERT INTO verify (user_hash, user_enc, group_id, challenge_hash, created_at, expires_at) "
        f"VALUES (hmac('1', :'hk', 'sha256'), pgp_sym_encrypt('1', :'ek', {CIPHER}), {GROUP}, "
        f"hmac({_quote(challenge)}, :'hk', 'sha256'), extract(epoch from now())::bigint, 2000000000);")


def is_verified(challenge):
    return sql(f"SELECT verified::int FROM verify WHERE challenge_hash=hmac({_quote(challenge)}, :'hk', 'sha256');").strip() == "1"


@contextlib.contextmanager
def settings_cannot_be_created():
    sql("ALTER TABLE configs ADD COLUMN test_required integer NOT NULL;")
    try:
        yield
    finally:
        sql("ALTER TABLE configs DROP COLUMN test_required;")


@contextlib.contextmanager
def saves_refused():
    sql("CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'test refusal'; END $$; "
        "CREATE TRIGGER refuse BEFORE UPDATE ON configs FOR EACH ROW EXECUTE FUNCTION refuse();")
    try:
        yield
    finally:
        sql("DROP TRIGGER refuse ON configs; DROP FUNCTION refuse();")


def challenge_ids():
    """Link IDs that have a record, oldest record first.

    Only hashes are stored, so the IDs are read from the messages the bot sent.
    """
    texts = [c["params"]["text"] for c in http("/")["calls"] if c["method"] == "sendMessage"]
    links = set(re.findall(r"\?actid=([^\s\"<&]+)", "\n".join(texts)))
    if not links:
        return []
    values = ",".join(f"({_quote(link)})" for link in links)
    return sql(f"SELECT l.link FROM (VALUES {values}) AS l(link) JOIN verify v "
               "ON v.challenge_hash = hmac(l.link, :'hk', 'sha256') "
               f"WHERE v.group_id={GROUP} ORDER BY v.id;").split()


# --- the web pages ---

def member_link(provider):
    """The form of verification link members already hold, relative to the site root."""
    index = PAGES[provider][0]
    return "" if provider == "hcaptcha" else "verify/" + index


def restart_web():
    compose("up", "-d", "--no-deps", "--force-recreate", "web", "nginx")
    state.web_url = nginx_url()
    wait_for("the web server", web_answers)


@contextlib.contextmanager
def web_settings(db_password=None, recaptcha=None, captcha_over_untrusted_tls=False):
    """Runs the web services with different settings for the duration.

    The program connects when it starts and fails to start with a wrong password, so a database
    failure is made by stopping the database, which the running program must survive.
    """
    variables = {}
    if captcha_over_untrusted_tls:
        variables["TEST_CAPTCHA_BASE"] = "https://telegram:8443/captcha"
    if recaptcha is False:
        variables.update(TEST_RECAPTCHA_SITEKEY="", TEST_RECAPTCHA_SECRET="")
    os.environ.update(variables)
    try:
        if variables:
            restart_web()
        if db_password is not None:
            stop_database()
        yield
    finally:
        for name in variables:
            del os.environ[name]
        if db_password is not None:
            start_database()
        if variables:
            restart_web()


def trusted_tls_request_succeeds():
    """Control for the certificate scenario: a client that trusts the test certificate gets an answer."""
    port = compose("port", "telegram", "8443").strip().rsplit(":", 1)[1]
    context = ssl.create_default_context(cafile=os.path.join(_certs["dir"], "cert.pem"))
    request = urllib.request.Request(f"https://127.0.0.1:{port}/captcha/control", data=b"response=good-token")
    with urllib.request.urlopen(request, context=context, timeout=10) as response:
        return b'"success": true' in response.read()


# --- the bot ---

def logs():
    return compose("logs", "--no-log-prefix", "bot", check=False)


state.logs = logs


def running():
    return bool(compose("ps", "-q", "--status", "running", "bot").strip())


def start_bot():
    before = http("/")["polls_started"]
    compose("up", "-d", "--no-deps", "--force-recreate", "bot")
    wait_for("the bot to start polling", lambda: http("/")["polls_started"] > before)


def stop_bot():
    compose("rm", "-sf", "bot")


def kill_bot():
    compose("kill", "bot")


def wait_polls(count=3):
    """Waits until the bot has been idle `count` times, so queued work is done.

    The bot holds each request for updates open, so the fake is told to answer them early.
    While the database is stopped a join may be held with no requests being made; then this
    only gives the bot a few seconds.
    """
    if _database["stopped"]:
        time.sleep(count)
        return
    start = http("/")["idle_polls"]

    def idle():
        http("/_release", {})
        return http("/")["idle_polls"] >= start + count

    wait_for("the bot to be idle", idle)


# --- not available yet ---

phrase = _pending("the blocked-phrase list")
translated = _pending("the translations")
