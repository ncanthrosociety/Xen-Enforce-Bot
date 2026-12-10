//! The verification pages: states, messages, escaping and assets.

mod common;

use std::net::SocketAddr;

use common::{Response, get_full, migrated_store_and_settings};
use sqlx::Executor;
use tokio::net::TcpListener;
use xeb::config::{Captcha, Settings, WebSettings};
use xeb::crypto::Secret;
use xeb::store::{GroupId, NewVerification, Store, UserId};
use xeb::web::{AppState, serve};

const LINK: &str = "MjE1MjA1NzktMTAwOTk5OQ==";
const SITEKEY: &str = "test-sitekey";
const RECAPTCHA_SITEKEY: &str = "recaptcha-test-sitekey";

fn settings(with_recaptcha: bool) -> WebSettings {
    WebSettings {
        listen: "127.0.0.1:0".parse().unwrap(),
        hcaptcha: Captcha {
            sitekey: SITEKEY.into(),
            secret: Secret::new("test-secret"),
            verify_url: String::new(),
        },
        recaptcha: with_recaptcha.then(|| Captcha {
            sitekey: RECAPTCHA_SITEKEY.into(),
            secret: Secret::new("test-recaptcha-secret"),
            verify_url: String::new(),
        }),
    }
}

async fn start(store: &Store, with_recaptcha: bool) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let state = AppState::new(store.clone(), settings(with_recaptcha)).unwrap();
    tokio::spawn(serve(listener, state, std::future::pending()));
    addr
}

async fn with_record(with_recaptcha: bool) -> (Store, SocketAddr) {
    let (store, _, addr) = record_and_settings(with_recaptcha).await;
    (store, addr)
}

async fn record_and_settings(with_recaptcha: bool) -> (Store, Settings, SocketAddr) {
    let (store, db_settings) = migrated_store_and_settings().await;
    store.initialise_keys().await.unwrap();
    store
        .create_verification(&NewVerification {
            user: UserId(21520579),
            group: GroupId(-1009999),
            challenge: LINK,
            created_at: 1,
            expires_at: 2_000_000_000,
            muted: false,
            message_id: None,
            join_message_id: None,
        })
        .await
        .unwrap();
    let addr = start(&store, with_recaptcha).await;
    (store, db_settings, addr)
}

fn encoded(link: &str) -> String {
    form_urlencoded::byte_serialize(link.as_bytes()).collect()
}

async fn page(addr: SocketAddr, path: &str, query: &str) -> Response {
    get_full(addr, &format!("{path}?{query}")).await
}

const PAGES: [&str; 3] = ["/", "/verify/index.php", "/verify/index_recaptcha.php"];

#[tokio::test]
async fn both_addresses_of_the_hcaptcha_page_offer_the_form_for_a_waiting_record() {
    let (_, addr) = with_record(true).await;
    for path in ["/", "/verify/index.php"] {
        let r = page(addr, path, &format!("actid={}", encoded(LINK))).await;
        assert_eq!(r.status, 200, "{path}");
        assert!(r.header("content-type").unwrap().starts_with("text/html"));
        assert!(r.body.contains("Verify me!"), "{path}: {}", r.body);
        assert!(
            r.body.contains(r#"class="h-captcha""#)
                && r.body.contains(&format!(r#"data-sitekey="{SITEKEY}""#))
        );
        assert!(r.body.contains(r#"action="/verify/verify.php""#));
        assert!(
            r.body.contains(&format!(r#"name="actid" value="{LINK}""#)),
            "{}",
            r.body
        );
        assert!(r.body.contains("https://js.hcaptcha.com/1/api.js"));
    }
}

#[tokio::test]
async fn the_recaptcha_page_offers_its_own_widget_and_handler() {
    let (_, addr) = with_record(true).await;
    let r = page(
        addr,
        "/verify/index_recaptcha.php",
        &format!("actid={}", encoded(LINK)),
    )
    .await;
    assert_eq!(r.status, 200);
    assert!(
        r.body.contains(r#"class="g-recaptcha""#)
            && r.body
                .contains(&format!(r#"data-sitekey="{RECAPTCHA_SITEKEY}""#))
    );
    assert!(r.body.contains(r#"action="/verify/verify_recaptcha.php""#));
    assert!(r.body.contains("https://www.google.com/recaptcha/api.js"));
    assert!(!r.body.contains("h-captcha"), "{}", r.body);
}

#[tokio::test]
async fn the_recaptcha_link_appears_only_when_both_keys_are_set() {
    let (store, with) = with_record(true).await;
    let r = page(with, "/", &format!("actid={}", encoded(LINK))).await;
    assert!(
        r.body.contains(&format!(
            "/verify/index_recaptcha.php?actid={}",
            encoded(LINK)
        )),
        "{}",
        r.body
    );

    let without = start(&store, false).await;
    let r = page(without, "/", &format!("actid={}", encoded(LINK))).await;
    assert!(
        r.body.contains("Verify me!") && !r.body.contains("index_recaptcha.php"),
        "{}",
        r.body
    );
}

#[tokio::test]
async fn without_recaptcha_keys_its_page_redirects_to_the_hcaptcha_page() {
    let (_, addr) = with_record(false).await;
    let r = page(
        addr,
        "/verify/index_recaptcha.php",
        &format!("actid={}", encoded(LINK)),
    )
    .await;
    assert_eq!(r.status, 303);
    let location = r.header("location").unwrap();
    assert!(location.starts_with("./index.php?"), "{location}");
    assert!(
        location.contains(&format!("actid={}", encoded(LINK))),
        "{location}"
    );
}

#[tokio::test]
async fn no_id_and_unknown_ids_say_so() {
    let (_, addr) = with_record(true).await;
    for path in PAGES {
        for query in ["", "actid=", "actid[]=x&status[]=y", "actid=a&actid=b"] {
            let r = page(addr, path, query).await;
            assert!(
                r.body.contains("No activation ID specified."),
                "{path}?{query}: {}",
                r.body
            );
            assert!(!r.body.contains("Verify me!"));
        }
        for unknown in ["no-such-link", "' OR '1'='1", "MjE1MjA1NzktMTAwOTk5OA=="] {
            let r = page(addr, path, &format!("actid={}", encoded(unknown))).await;
            assert!(
                r.body.contains("activation key is not valid"),
                "{path} {unknown}: {}",
                r.body
            );
            assert!(!r.body.contains("Verify me!"));
        }
    }
}

#[tokio::test]
async fn an_overlong_id_is_not_valid_without_a_lookup_error() {
    let (_, addr) = with_record(true).await;
    let r = page(addr, "/", &format!("actid={}", "a".repeat(5000))).await;
    assert!(r.body.contains("activation key is not valid"), "{}", r.body);
    let r = page(addr, "/", "actid=%FF%FE%00bad%ZZ").await;
    assert!(r.body.contains("activation key is not valid"), "{}", r.body);
}

#[tokio::test]
async fn a_verified_record_says_already_activated_and_success_comes_only_from_the_database() {
    let (store, addr) = with_record(true).await;
    let query = |status: &str| format!("actid={}&status={status}", encoded(LINK));
    // Waiting: "status=ok" in the address must not claim success.
    for path in PAGES {
        let r = page(addr, path, &query("ok")).await;
        assert!(
            !r.body.contains("Successfully verified"),
            "{path}: {}",
            r.body
        );
        assert!(r.body.contains("Verify me!"));
    }
    store.mark_verified(LINK, 5).await.unwrap();
    for path in PAGES {
        let r = page(addr, path, &format!("actid={}", encoded(LINK))).await;
        assert!(
            r.body.contains("This key has already been activated."),
            "{path}: {}",
            r.body
        );
        assert!(!r.body.contains("Verify me!"));
        let r = page(addr, path, &query("ok")).await;
        assert!(
            r.body
                .contains("Successfully verified that you&#39;re not an evil robot"),
            "{path}: {}",
            r.body
        );
        assert!(r.body.contains("You may now close this window."));
    }
}

#[tokio::test]
async fn error_messages_come_from_a_fixed_list() {
    let (_, addr) = with_record(true).await;
    for path in PAGES {
        for (status, text) in [
            ("no-token", "No captcha token received."),
            ("failed", "Captcha validation failed."),
            ("error", "Something went wrong on our side."),
        ] {
            let r = page(
                addr,
                path,
                &format!("actid={}&status={status}", encoded(LINK)),
            )
            .await;
            assert!(
                r.body.contains(text) && r.body.contains("Try again."),
                "{path} {status}: {}",
                r.body
            );
        }
        for query in [
            "status=FORGED",
            "success=1&reason=FORGED",
            "success=0&reason=FORGED",
            "status=ok",
        ] {
            let r = page(addr, path, &format!("actid={}&{query}", encoded(LINK))).await;
            assert!(
                !r.body.contains("FORGED") && !r.body.contains("Successfully verified"),
                "{path} {query}"
            );
            assert!(!r.body.contains("Try again."), "{path} {query}: {}", r.body);
        }
    }
}

#[tokio::test]
async fn values_in_the_address_are_escaped() {
    let (_, addr) = with_record(true).await;
    let attack = r#""><script>alert(1)</script>"#;
    for path in PAGES {
        for query in [
            format!("actid={}", encoded(attack)),
            format!("actid={}&status={}", encoded(LINK), encoded(attack)),
            format!("actid={}&reason={}", encoded(LINK), encoded(attack)),
        ] {
            let r = page(addr, path, &query).await;
            assert!(
                !r.body.contains("<script>alert"),
                "{path} {query}: {}",
                r.body
            );
        }
    }
}

#[tokio::test]
async fn the_button_waits_for_the_captcha_and_there_is_no_jquery() {
    let (_, addr) = with_record(true).await;
    for path in PAGES {
        let r = page(addr, path, &format!("actid={}", encoded(LINK))).await;
        let button = r
            .body
            .split("<input")
            .find(|s| s.contains(r#"type="submit""#))
            .unwrap();
        assert!(
            button.split('>').next().unwrap().contains(" disabled"),
            "{button}"
        );
        for hook in [
            r#"data-callback="captchaPassed""#,
            r#"data-expired-callback="captchaCleared""#,
            r#"data-error-callback="captchaCleared""#,
        ] {
            assert!(r.body.contains(hook), "{path}: {hook}");
        }
        assert!(
            r.body.contains("function captchaPassed") && r.body.contains("function captchaCleared")
        );
        assert!(!r.body.to_lowercase().contains("jquery"), "{path}");
    }
}

#[tokio::test]
async fn pages_are_not_cached_and_assets_are() {
    let (_, addr) = with_record(true).await;
    let r = page(addr, "/", &format!("actid={}", encoded(LINK))).await;
    assert_eq!(r.header("cache-control"), Some("no-store"));
    for (path, kind, size) in [
        (
            "/verify/xga.breathe.css",
            "text/css",
            include_bytes!("../assets/xga.breathe.css").len(),
        ),
        (
            "/verify/xga.nav.css",
            "text/css",
            include_bytes!("../assets/xga.nav.css").len(),
        ),
        (
            "/verify/xayrga.png",
            "image/png",
            include_bytes!("../assets/xayrga.png").len(),
        ),
    ] {
        let r = get_full(addr, path).await;
        assert_eq!(r.status, 200, "{path}");
        assert_eq!(r.header("content-type"), Some(kind), "{path}");
        assert_eq!(
            r.header("content-length"),
            Some(size.to_string().as_str()),
            "{path}"
        );
        assert!(
            r.header("cache-control").unwrap().contains("max-age"),
            "{path}"
        );
    }
}

#[tokio::test]
async fn a_database_failure_shows_unavailable_with_503_and_no_internals() {
    let (_, settings, addr) = record_and_settings(true).await;
    let name = settings.database.name.clone();
    let mut admin = common::admin_connection().await;
    admin
        .execute(sqlx::AssertSqlSafe(format!(
            r#"DROP DATABASE "{name}" WITH (FORCE)"#
        )))
        .await
        .unwrap();
    for path in PAGES {
        let r = page(addr, path, &format!("actid={}", encoded(LINK))).await;
        assert_eq!(r.status, 503, "{path}");
        assert!(r.body.contains("unavailable"), "{path}: {}", r.body);
        for internal in [
            name.as_str(),
            settings.database.user.as_str(),
            "sqlx",
            "postgres",
            "Verify me!",
        ] {
            assert!(!r.body.contains(internal), "{path}: {}", r.body);
        }
    }
}

#[tokio::test]
async fn a_stored_link_id_containing_markup_is_escaped_in_the_form_and_the_link() {
    let (store, addr) = with_record(true).await;
    let odd = r#""><script>alert(1)</script>&x='"#;
    store
        .create_verification(&NewVerification {
            user: UserId(777_777_001),
            group: GroupId(-1009999),
            challenge: odd,
            created_at: 1,
            expires_at: 2_000_000_000,
            muted: false,
            message_id: None,
            join_message_id: None,
        })
        .await
        .unwrap();
    let r = page(addr, "/", &format!("actid={}", encoded(odd))).await;
    assert!(r.body.contains("Verify me!"), "{}", r.body);
    assert!(!r.body.contains("<script>alert"), "{}", r.body);
    assert!(
        r.body.contains("value=\"&#34;&#62;&#60;script&#62;"),
        "{}",
        r.body
    );
    // In the link the value is percent-encoded, so no markup character survives there either.
    assert!(
        r.body
            .contains("/verify/index_recaptcha.php?actid=%22%3E%3Cscript%3E"),
        "{}",
        r.body
    );
}
