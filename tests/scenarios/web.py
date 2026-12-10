"""Verification pages, CAPTCHA checks and verification link IDs."""
from harness import *


# --- Web verification pages ---------------------------------------------------

def prepare_web():
    """One unverified record, and no bot running that might expire it."""
    stop_bot()
    seed_verification(CHALLENGE)
    http("/_reset", {})


def verified():
    return is_verified(CHALLENGE)


def test_web_normal_verification():
    for provider, (index, _, _) in PAGES.items():
        prepare_web()
        # The link form members already hold.
        assert "Verify me!" in fetch(f"/{member_link(provider)}?actid={CHALLENGE}")
        result = submit(provider, "good-token")
        assert VERIFIED in result, result[-1500:]
        assert verified()
        assert "already been activated" in page(index, actid=CHALLENGE)


def test_web_token_is_sent_as_a_single_value():
    token = "bad&secret=chosen-by-visitor&response=good-token"
    for provider in PAGES:
        prepare_web()
        result = submit(provider, token)
        sent_fields = captcha_requests()[-1]
        assert sent_fields["response"] == [token], sent_fields
        assert sent_fields["secret"] == ["test-secret"], sent_fields
        assert not verified() and VERIFIED not in result


def test_web_hcaptcha_site_key_is_checked():
    prepare_web()
    submit("hcaptcha", "good-token")
    assert captcha_requests()[-1]["sitekey"] == ["test-sitekey"], captcha_requests()


def test_web_failed_verification_never_verifies():
    for provider in PAGES:
        for token in ("bad-token", "", None, "service-broken"):
            prepare_web()
            result = submit(provider, token)
            assert not verified(), (provider, token)
            assert VERIFIED not in result and "Try again" in result, (provider, token, result[-1500:])
            assert "Curl error" not in result and "Warning" not in result, result[-1500:]


def tls_connections():
    return http("/")["tls_connections"]


def test_web_untrusted_certificates_are_refused():
    assert trusted_tls_request_succeeds()
    for provider in PAGES:
        prepare_web()
        with web_settings(captcha_over_untrusted_tls=True):
            before = tls_connections()
            result = submit(provider, "good-token")
            assert tls_connections() > before, "the page never contacted the service"
            assert captcha_requests() == [], captcha_requests()
            assert not verified() and VERIFIED not in result, (provider, result[-1500:])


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
    assert not verified()


def test_web_bad_requests_show_no_internals():
    for index, handler, _ in PAGES.values():
        prepare_web()
        for html in (fetch(f"/verify/{index}"), fetch(f"/verify/{index}?actid[]=x&status[]=y"),
                     fetch(f"/verify/{handler}"), fetch(f"/verify/{handler}", {"actid[]": "x"})):
            assert_nothing_internal(html)
            assert "No activation ID specified" in html, html[-1500:]


def test_web_database_failure_shows_no_internals():
    prepare_web()
    with web_settings(db_password="wrong"):
        for html in (page(PAGES["hcaptcha"][0], actid=CHALLENGE), submit("hcaptcha", "good-token")):
            assert_nothing_internal(html)
            assert "unavailable" in html, html[-1500:]
    assert not verified()


def test_web_recaptcha_is_offered_only_when_configured():
    prepare_web()
    assert PAGES["recaptcha"][0] in page(PAGES["hcaptcha"][0], actid=CHALLENGE)
    with web_settings(recaptcha=False):
        html = page(PAGES["hcaptcha"][0], actid=CHALLENGE)
        assert "Verify me!" in html and PAGES["recaptcha"][0] not in html, html[-1500:]
        html = page(PAGES["recaptcha"][0], actid=CHALLENGE)
        assert "h-captcha" in html and "g-recaptcha" not in html, html[-1500:]
        submit("recaptcha", "good-token")
        assert not verified() and captcha_requests() == [], captcha_requests()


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

def test_web_verification_ids_cannot_be_derived():
    prepare(existing_group=True)
    first = join_and_get_challenge()
    second = join_and_get_challenge()
    assert first != second, "the same user and group gave the same ID twice"
    assert re.fullmatch("[0-9a-f]{32}", second), second
    result = submit("hcaptcha", "good-token", actid=second)
    assert VERIFIED in result, result[-1500:]
    assert is_verified(second)
