"""Integration scenarios for the bot. Run through tests/run.sh."""
import contextlib
import json
import os
import re
import subprocess
import sys
import time
import traceback
import urllib.error
import urllib.parse
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
COMPOSE = ["docker", "compose", "-f", os.path.join(HERE, "compose.yaml")]
GROUP = -1009999
ALICE = {"id": 21520579, "is_bot": False, "first_name": "Alice"}
SAVED = "The join message has been successfully changed."
DEFAULT_WELCOME = "Welcome Alice, to the chat!"

fake_url = None
web_url = None
_message_id = 0


def compose(*args, check=True, stdin=None):
    done = subprocess.run(COMPOSE + list(args), capture_output=True, text=True, input=stdin)
    if check and done.returncode != 0:
        raise RuntimeError(f"compose {' '.join(args)} failed:\n{done.stderr}")
    return done.stdout


def sql(query):
    return compose("exec", "-T", "database", "mysql", "-uroot", "-ptest-only",
                   "--default-character-set=utf8mb4", "-N", "-r", "xenfbot", stdin=query)


def http(path, body=None):
    data = None if body is None else json.dumps(body).encode()
    with urllib.request.urlopen(fake_url + path, data=data, timeout=10) as response:
        return json.load(response)


def wait_for(what, condition, timeout=60):
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            value = condition()
        except (OSError, RuntimeError):
            value = None
        if value:
            return value
        time.sleep(0.5)
    what = what() if callable(what) else what
    raise AssertionError(f"timed out waiting for {what}\n--- bot log ---\n{logs()[-3000:]}")


def logs():
    return compose("logs", "--no-log-prefix", "bot", check=False)


def running():
    return bool(compose("ps", "-q", "--status", "running", "bot").strip())


def message(text=None, **extra):
    global _message_id
    _message_id += 1
    result = {"message_id": _message_id, "date": int(time.time()), "from": ALICE,
              "chat": {"id": GROUP, "type": "supergroup"}}
    if text is not None:
        result["text"] = text
    result.update(extra)
    return result


def join(**extra):
    return message(new_chat_members=[ALICE], **extra)


def push(update):
    http("/_push", update)


def calls(method, accepted_only=False):
    return [c["params"] for c in http("/")["calls"]
            if c["method"] == method and (c["ok"] or not accepted_only)]


def sent():
    """Texts of the messages Telegram accepted."""
    return [p["text"] for p in calls("sendMessage", accepted_only=True)]


def expect_sent(fragment, timeout=30):
    return wait_for(lambda: f"a message containing {fragment!r}; sent: {sent()}",
                    lambda: [t for t in sent() if fragment in t], timeout)[-1]


def expect_new(seen, fragment, timeout=30):
    """Like expect_sent, ignoring the first `seen` messages."""
    return wait_for(lambda: f"a new message containing {fragment!r}; sent: {sent()}",
                    lambda: [t for t in sent()[seen:] if fragment in t], timeout)[-1]


def setting(column):
    return sql(f"SELECT {column} FROM configs WHERE groupid={GROUP};")[:-1]


def wait_polls(count=3):
    """Waits until the bot has polled `count` more times, so queued work is done."""
    start = http("/")["polls"]
    wait_for("the bot to keep polling", lambda: http("/")["polls"] >= start + count)


def start_bot():
    before = http("/")["polls"]
    compose("up", "-d", "--no-deps", "--force-recreate", "bot")
    wait_for("the bot to start polling", lambda: http("/")["polls"] >= before + 2)


def prepare(options=None, existing_group=False):
    """Clean database and fake API, then a freshly started bot."""
    compose("rm", "-sf", "bot")
    sql("DELETE FROM configs; DELETE FROM verify; DELETE FROM cleanup; DELETE FROM removals;")
    if existing_group:
        add_group()
    http("/_reset", options or {})
    start_bot()


def add_group(extra_columns=None):
    values = {"groupid": str(GROUP), "language": "'en'", "verifyask": "''", "verifymessage": "''"}
    values.update(extra_columns or {})
    sql(f"INSERT INTO configs ({','.join(values)}) VALUES ({','.join(values.values())});")


def wait_for_database():
    # The server used during initialisation does not listen on TCP, so a TCP
    # query succeeding means the init scripts have finished.
    wait_for("the database", lambda: compose(
        "exec", "-T", "database", "mysql", "-h127.0.0.1", "-uxenfbot", "-ptest-only",
        "xenfbot", "-e", "SELECT 1 FROM configs LIMIT 1") is not None, timeout=400)


def verify_rows():
    return int(sql(f"SELECT COUNT(*) FROM verify WHERE `group`={GROUP};").strip())


# --- Task 1: harness ---------------------------------------------------------

def test_join_first_from_new_group():
    prepare()
    push(join())
    expect_sent(DEFAULT_WELCOME)
    wait_for("a verify row", lambda: verify_rows() == 1)


def test_setmessage_first_from_new_group():
    prepare()
    push(message("/xesetmessage@TestBot Complete the CAPTCHA here: %ACTURL"))
    expect_sent(SAVED)
    seen = len(sent())
    push(join())
    welcome = expect_new(seen, "Complete the CAPTCHA here: https://verify.example.org/")
    assert welcome.startswith("Complete"), welcome


# --- Task 2: errors do not crash the bot -------------------------------------

def expect_short_error(log_fragment):
    reply = expect_sent("ran into an error")
    assert "\n" not in reply and "traceback" not in reply and "XenfbotDN" not in reply, reply
    tag = reply.rstrip().rsplit(" ", 1)[-1]
    wait_polls()
    assert running(), logs()[-3000:]
    log = logs()
    assert log_fragment in log and tag in log, log[-3000:]


def test_error_in_command():
    prepare(existing_group=True)
    push(message("/xetesterror"))
    expect_short_error("forced test error")


def test_error_in_filter():
    prepare({"bad_profile_photos": True})
    add_group({"kicknoicons": "1"})
    push(join())
    # The .NET exception underneath the Lua error must be in the log.
    expect_short_error("Could not cast or convert")
    # One failing filter must not let the member skip the challenge.
    expect_sent(DEFAULT_WELCOME)
    wait_for("a verify row", lambda: verify_rows() == 1)


def test_bot_keeps_working_after_an_error():
    prepare(existing_group=True)
    push(message("/xetesterror"))
    expect_sent("ran into an error")
    push(message("/xesetmessage Still here %ACTURL"))
    expect_sent(SAVED)
    assert running()


# --- Task 3: unusable welcome messages ---------------------------------------

def test_bad_html_welcome_falls_back_to_plain_text():
    prepare()
    add_group({"verifyask": "'Hi <friend> %NAME, go to %ACTURL'"})
    push(join())
    welcome = expect_sent("Hi <friend> Alice, go to https://verify.example.org/")
    wait_for("a verify row", lambda: verify_rows() == 1)
    assert "parse_mode" not in calls("sendMessage", accepted_only=True)[-1], welcome
    assert "can't parse entities" in logs()


def test_unsendable_welcome_falls_back_to_default():
    prepare({"reject_text": "UNSENDABLE"})
    add_group({"verifyask": "'UNSENDABLE welcome %ACTURL'"})
    push(join())
    expect_sent(DEFAULT_WELCOME)
    wait_for("a verify row", lambda: verify_rows() == 1)


def test_nothing_delivered_means_no_verify_row():
    prepare({"reject_all_sends": True}, existing_group=True)
    push(join())
    wait_for("the failure in the log", lambda: "No challenge could be delivered" in logs())
    wait_polls()
    assert verify_rows() == 0
    assert running()
    assert "[error " not in logs(), logs()[-3000:]


# --- Task 4: database failures ------------------------------------------------

def test_settings_that_cannot_be_created_skip_the_update():
    prepare()
    # A required column the bot does not know about makes its insert fail.
    sql("ALTER TABLE configs ADD COLUMN test_required INT NOT NULL;")
    try:
        push(join())
        wait_for("the database error in the log", lambda: "test_required" in logs())
        wait_polls()
        assert running()
        assert sent() == [], sent()
    finally:
        sql("ALTER TABLE configs DROP COLUMN test_required;")
    push(join())
    expect_sent(DEFAULT_WELCOME)


def test_bot_survives_a_database_outage():
    prepare(existing_group=True)
    compose("stop", "database")
    try:
        push(join())
        wait_for("the database error in the log", lambda: "Database query failed" in logs())
        wait_polls()
        assert running()
    finally:
        compose("start", "database")
        wait_for_database()
    push(join())
    expect_sent(DEFAULT_WELCOME, timeout=60)


# --- Task 5: updates survive a restart ----------------------------------------

def test_updates_sent_while_stopped_are_processed():
    compose("rm", "-sf", "bot")
    sql("DELETE FROM configs; DELETE FROM verify;")
    add_group()
    http("/_reset", {})
    now = int(time.time())
    push(join(date=now - 3600))
    push(message("/xesetverifytime 11", date=now - 600))
    push(message("/xesetmediatime 7", date=now - 30))
    # An old message edited just now counts as recent.
    push(message("/xesetlang de", date=now - 3600, edit_date=now - 5))
    start_bot()
    expect_sent(DEFAULT_WELCOME)
    expect_sent("media delay to 7")
    expect_sent("Deutsch")
    wait_polls()
    assert not [t for t in sent() if "11" in t and "verification time" in t], sent()
    assert sql(f"SELECT verifydelay FROM configs WHERE groupid={GROUP};").strip() == "30"


def test_update_that_kills_the_bot_is_not_redelivered():
    prepare({"slow_text": "STALL"})
    add_group({"verifyask": "'STALL here %ACTURL'"})
    push(join())
    wait_for("the bot to be mid-update", lambda: calls("sendMessage"))
    compose("kill", "bot")
    assert http("/")["pending"] == 0, "the update was not acknowledged before handling"
    start_bot()
    wait_polls()
    assert len(calls("sendMessage")) == 1, calls("sendMessage")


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
    add_group({"verifyask": f"'{OLD}'"})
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
    add_group({"verifyask": f"'{OLD}'"})
    sql("CREATE TRIGGER refuse BEFORE UPDATE ON configs FOR EACH ROW "
        "SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='test refusal';")
    try:
        push(message("/xesetmessage A new welcome %ACTURL"))
        expect_sent("couldn't save")
        wait_polls()
        assert not [t for t in sent() if SAVED in t], sent()
    finally:
        sql("DROP TRIGGER refuse;")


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
    add_group({"verifyask": "'Café Zürich, señor %ACTURL'"})
    push(join())
    expect_sent("Café Zürich, señor https://")


def test_cyrillic_name_in_filter_reply():
    prepare()
    add_group({"attackmode": "1"})
    boris = {"id": 555, "is_bot": False, "first_name": "Борис"}
    push(message(new_chat_members=[boris]))
    expect_sent("Борис was removed")


# --- Task 9: /xeverify --------------------------------------------------------

BOB = {"id": 777, "is_bot": False, "first_name": "Bob"}


def verified_flags():
    return sql(f"SELECT verified, trusted FROM verify WHERE `group`={GROUP} AND `user`={ALICE['id']};").split()


def check_manual_verify(joined):
    prepare(existing_group=True)
    push(joined)
    wait_for("a verify row", lambda: verify_rows() == 1)
    push(message("/xeverify", reply_to_message=joined))
    expect_sent("Alice has been verified")
    assert verified_flags() == ["1", "1"], verified_flags()
    sql("UPDATE verify SET texpire=1;")
    time.sleep(20)  # Longer than the interval between expiry checks.
    assert not calls("kickChatMember"), calls("kickChatMember")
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


# --- Task 10: anonymous admins ------------------------------------------------

ANONYMOUS = {"id": 1087968824, "is_bot": True, "first_name": "Group", "username": "GroupAnonymousBot"}


def test_anonymous_admin_can_set_the_message():
    prepare(existing_group=True)
    push(message("/xesetmessage Anonymous welcome %ACTURL",
                 sender_chat={"id": GROUP}, **{"from": ANONYMOUS}))
    expect_sent(SAVED)
    assert setting("verifyask") == "Anonymous welcome %ACTURL"


def test_other_bots_and_channels_cannot_run_commands():
    prepare()
    add_group({"verifyask": f"'{OLD}'"})
    other = {"id": 42, "is_bot": True, "first_name": "Other"}
    channel = {"id": 136817688, "is_bot": True, "first_name": "Channel", "username": "Channel_Bot"}
    push(message("/xesetmessage From a bot %ACTURL", **{"from": other}))
    push(message("/xesetmessage From a channel %ACTURL", sender_chat={"id": -100555}, **{"from": channel}))
    wait_polls(5)
    assert sent() == [], sent()
    assert setting("verifyask") == OLD


# --- Task 14: members added by a bot or anonymous admin are challenged --------

OTHER_BOT = {"id": 42, "is_bot": True, "first_name": "Other", "username": "OtherBot"}


def check_added_member_is_challenged(sender, **extra):
    prepare(existing_group=True)
    push(message(new_chat_members=[ALICE], **{"from": sender}, **extra))
    expect_sent(DEFAULT_WELCOME)
    wait_for("a verify row for the new member", lambda: sql(
        f"SELECT `user` FROM verify WHERE `group`={GROUP};").split() == [str(ALICE["id"])])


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
    add_group({"verifyask": "'<b>Hello</b> %NAME, verify at %ACTURL'"})
    push(join_as(MARKUP_NAME))
    expect_html(f"<b>Hello</b> {ESCAPED_NAME}, verify at https://verify.example.org/")


def test_plain_text_welcome_shows_the_name_unchanged():
    # Refuse the HTML attempt, so the same text goes out without formatting.
    prepare({"reject_text": "&lt;"})
    add_group({"verifyask": "'<b>Hello</b> %NAME, verify at %ACTURL'"})
    push(join_as(MARKUP_NAME))
    text = expect_sent(f"<b>Hello</b> {MARKUP_NAME}, verify at")
    params = [p for p in calls("sendMessage", accepted_only=True) if p["text"] == text][-1]
    assert "parse_mode" not in params, params


def test_name_cannot_smuggle_in_placeholders():
    prepare()
    add_group({"verifyask": "'Hello %NAME, you have %DURATION minutes: %ACTURL'"})
    push(join_as("%ACTURL %DURATION"))
    expect_sent("Hello %ACTURL %DURATION, you have 30 minutes: https://verify.example.org/")


def check_announcement(options, expected):
    prepare({"member_name": MARKUP_NAME})
    add_group(options)
    push(join())
    wait_for("a verify row", lambda: verify_rows() == 1)
    sql("UPDATE verify SET verified=1;")
    expect_html(expected)


def test_name_is_literal_in_default_announcement():
    check_announcement({}, f"{ESCAPED_NAME} has successfully completed verification.")


def test_name_is_literal_in_custom_announcement():
    check_announcement({"verifymessage": "'<i>Welcome</i> %NAME!'"}, f"<i>Welcome</i> {ESCAPED_NAME}!")


# --- Web verification pages ---------------------------------------------------

CHALLENGE = "MjE1MjA1NzktMTAwOTk5OQ=="
PAGES = {"hcaptcha": ("index.php", "verify.php", "h-captcha-response"),
         "recaptcha": ("index_recaptcha.php", "verify_recaptcha.php", "g-recaptcha-response")}
VERIFIED = "Successfully verified"
INVALID = "activation key is not valid"


def prepare_web():
    """One unverified record, and no bot running that might expire it."""
    compose("rm", "-sf", "bot")
    sql("DELETE FROM verify;")
    sql(f"INSERT INTO verify (`user`,`group`,challenge,texpire) VALUES (1,{GROUP},'{CHALLENGE}',2000000000);")
    http("/_reset", {})


def fetch(path, form=None):
    """Requests a page, following redirects, and returns its HTML."""
    data = None if form is None else urllib.parse.urlencode(form).encode()
    try:
        with urllib.request.urlopen(web_url + path, data=data, timeout=20) as response:
            return response.read().decode()
    except urllib.error.HTTPError as error:
        return f"HTTP {error.code}\n{error.read().decode()}"


def page(name, **query):
    return fetch(f"/verify/{name}?{urllib.parse.urlencode(query)}")


def submit(provider, token, actid=CHALLENGE):
    _, handler, field = PAGES[provider]
    form = {"actid": actid}
    if token is not None:
        form[field] = token
        form["g-recaptcha-response"] = token  # hCaptcha's widget sends this name too.
    return fetch("/verify/" + handler, form)


def is_verified():
    return sql(f"SELECT verified FROM verify WHERE challenge='{CHALLENGE}';").strip() == "1"


def captcha_requests():
    return http("/")["captcha"]


def test_web_normal_verification():
    for provider, (index, _, _) in PAGES.items():
        prepare_web()
        # The link form members already hold.
        assert "Verify me!" in fetch(f"/{'' if provider == 'hcaptcha' else 'verify/' + index}?actid={CHALLENGE}")
        result = submit(provider, "good-token")
        assert VERIFIED in result, result[-1500:]
        assert is_verified()
        assert "already been activated" in page(index, actid=CHALLENGE)


def test_web_token_is_sent_as_a_single_value():
    token = "bad&secret=chosen-by-visitor&response=good-token"
    for provider in PAGES:
        prepare_web()
        result = submit(provider, token)
        sent_fields = captcha_requests()[-1]
        assert sent_fields["response"] == [token], sent_fields
        assert sent_fields["secret"] == ["test-secret"], sent_fields
        assert not is_verified() and VERIFIED not in result


def test_web_hcaptcha_site_key_is_checked():
    prepare_web()
    submit("hcaptcha", "good-token")
    assert captcha_requests()[-1]["sitekey"] == ["test-sitekey"], captcha_requests()


def test_web_failed_verification_never_verifies():
    for provider in PAGES:
        for token in ("bad-token", "", None, "service-broken"):
            prepare_web()
            result = submit(provider, token)
            assert not is_verified(), (provider, token)
            assert VERIFIED not in result and "Try again" in result, (provider, token, result[-1500:])
            assert "Curl error" not in result and "Warning" not in result, result[-1500:]


def test_web_certificates_are_checked():
    # The fake service speaks plain HTTP, so this inspects the source.
    folder = os.path.join(HERE, "..", "frontend", "src", "verify")
    for name in os.listdir(folder):
        if name.endswith(".php"):
            with open(os.path.join(folder, name)) as source:
                assert "SSL_VERIFY" not in source.read(), name


def test_web_parameters_are_not_rendered_as_markup():
    attack = '"><script>alert(1)</script>'
    for index, _, _ in PAGES.values():
        prepare_web()
        for query in ({"actid": attack}, {"actid": CHALLENGE, "success": "0", "reason": attack},
                      {"actid": CHALLENGE, "success": "1", "reason": attack},
                      {"actid": CHALLENGE, "status": attack}):
            html = page(index, **query)
            assert "<script>alert" not in html, (index, query, html[-1500:])


def test_web_visitor_cannot_choose_messages():
    for index, _, _ in PAGES.values():
        prepare_web()
        for query in ({"success": "1", "reason": "FORGED"}, {"success": "0", "reason": "FORGED"},
                      {"status": "ok"}, {"status": "FORGED"}):
            html = page(index, actid=CHALLENGE, **query)
            assert "FORGED" not in html and VERIFIED not in html, (index, query, html[-1500:])


def test_web_queries_cannot_be_altered():
    for index, _, _ in PAGES.values():
        prepare_web()
        assert INVALID in page(index, actid="' OR '1'='1")
    prepare_web()
    submit("hcaptcha", "good-token", actid="' OR '1'='1")
    assert not is_verified()


def nginx_url():
    return "http://" + compose("port", "nginx", "80").strip()


def restart_web():
    global web_url
    compose("up", "-d", "--no-deps", "--force-recreate", "php", "nginx")
    web_url = nginx_url()
    wait_for("the web server", lambda: fetch("/verify/xga.nav.css") is not None)


@contextlib.contextmanager
def web_settings(**variables):
    """Runs the web containers with different settings for the duration."""
    os.environ.update(variables)
    try:
        restart_web()
        yield
    finally:
        for name in variables:
            del os.environ[name]
        restart_web()


def assert_nothing_internal(html):
    for leak in ("Warning", "Notice", "Deprecated", "Fatal", "/var/www", "Access denied", "mysqli"):
        assert leak not in html, (leak, html[-1500:])


def test_web_bad_requests_show_no_internals():
    for index, handler, _ in PAGES.values():
        prepare_web()
        for html in (fetch(f"/verify/{index}"), fetch(f"/verify/{index}?actid[]=x&status[]=y"),
                     fetch(f"/verify/{handler}"), fetch(f"/verify/{handler}", {"actid[]": "x"})):
            assert_nothing_internal(html)
            assert "No activation ID specified" in html, html[-1500:]


def test_web_database_failure_shows_no_internals():
    prepare_web()
    with web_settings(TEST_WEB_DB_PASSWORD="wrong"):
        for html in (page("index.php", actid=CHALLENGE), submit("hcaptcha", "good-token")):
            assert_nothing_internal(html)
            assert "unavailable" in html, html[-1500:]
    assert not is_verified()


def test_web_recaptcha_is_offered_only_when_configured():
    prepare_web()
    assert "index_recaptcha.php" in page("index.php", actid=CHALLENGE)
    with web_settings(TEST_RECAPTCHA_SITEKEY="", TEST_RECAPTCHA_SECRET=""):
        html = page("index.php", actid=CHALLENGE)
        assert "Verify me!" in html and "index_recaptcha.php" not in html, html[-1500:]
        html = page("index_recaptcha.php", actid=CHALLENGE)
        assert "h-captcha" in html and "g-recaptcha" not in html, html[-1500:]
        submit("recaptcha", "good-token")
        assert not is_verified() and captcha_requests() == [], captcha_requests()


def test_web_verify_button_waits_for_the_captcha():
    for index, _, _ in PAGES.values():
        prepare_web()
        html = page(index, actid=CHALLENGE)
        button = re.search(r"<input[^>]*type=\"submit\"[^>]*>", html).group(0)
        assert re.search(r"\sdisabled[\s>]", button), button
        widget = re.search(r"<div class=\"[hg]-(?:re)?captcha\"[^>]*>", html).group(0)
        for hook in ('data-callback="captchaPassed"', 'data-expired-callback="captchaCleared"',
                     'data-error-callback="captchaCleared"'):
            assert hook in widget, widget
        assert "function captchaPassed" in html and "function captchaCleared" in html


# --- Web: verification IDs ---------------------------------------------------

def join_and_get_challenge():
    seen = len(sent())
    push(join())
    welcome = expect_new(seen, "?actid=")
    actid = re.search(r"\?actid=([^\s\"<]+)", welcome).group(1)
    wait_for("the verify row", lambda: sql(f"SELECT challenge FROM verify WHERE `group`={GROUP};").strip() == actid)
    return actid


def test_web_verification_ids_cannot_be_derived():
    prepare(existing_group=True)
    first = join_and_get_challenge()
    second = join_and_get_challenge()
    assert first != second, "the same user and group gave the same ID twice"
    assert re.fullmatch("[0-9a-f]{32}", second), second
    result = submit("hcaptcha", "good-token", actid=second)
    assert VERIFIED in result, result[-1500:]
    assert sql(f"SELECT verified FROM verify WHERE challenge='{second}';").strip() == "1"


# --- runner -------------------------------------------------------------------

def start_stack():
    global fake_url
    compose("down", "-v", "--remove-orphans", check=False)
    global web_url
    compose("build", "bot", "php")
    compose("up", "-d", "database", "telegram", "php", "nginx")
    web_url = nginx_url()
    fake_url = "http://" + compose("port", "telegram", "8081").strip()
    wait_for("the fake Telegram API", lambda: http("/"))
    wait_for_database()
    # Production's configs table has no default on its text columns. A freshly
    # initialised one keeps a hidden default, so rebuild it from its definition.
    ddl = sql("SHOW CREATE TABLE configs;").split("\t", 1)[1]
    sql(f"DROP TABLE configs; {ddl};")


def main():
    wanted = sys.argv[1] if len(sys.argv) > 1 else ""
    tests = [(n, f) for n, f in globals().items() if n.startswith("test_") and wanted in n]
    if not tests:
        print(f"no scenario matches {wanted!r}")
        return 2
    failed = []
    try:
        start_stack()
        for name, test in tests:
            try:
                test()
                print(f"PASS {name}", flush=True)
            except Exception:
                failed.append(name)
                print(f"FAIL {name}\n{traceback.format_exc()}", flush=True)
    finally:
        if not os.environ.get("KEEP"):
            compose("down", "-v", "--remove-orphans", check=False)
    print(f"{len(tests) - len(failed)} passed, {len(failed)} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
