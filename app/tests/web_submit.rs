//! The form handlers: who gets verified, and what the CAPTCHA service is sent.
//! The service is a fake on a local port; the database is real.

mod common;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::StatusCode;
use common::{
    Reply, Response, fake_service, get_full, migrated_store_and_settings, post_form,
    post_form_with, raw_pool,
};
use tokio::net::TcpListener;
use xeb::config::{Captcha, Settings, WebSettings};
use xeb::crypto::Secret;
use xeb::store::{GroupId, NewVerification, Store, UserId};
use xeb::web::{AppState, captcha, serve};

const LINK: &str = "MjE1MjA1NzktMTAwOTk5OQ==";
const USER: UserId = UserId(21520579);
const GROUP: GroupId = GroupId(-1009999);
const SITEKEY: &str = "test-sitekey";
const SECRET: &str = "test-hcaptcha-secret";
const RECAPTCHA_SECRET: &str = "test-recaptcha-secret";
/// Characters that would break a form if they were not encoded.
const TOKEN: &str = "tok&en=with+odd %chars&secret=evil";

struct Harness {
    store: Store,
    settings: Settings,
    addr: SocketAddr,
    sent: Arc<Mutex<Vec<String>>>,
}

fn web_settings(url: &str, with_recaptcha: bool) -> WebSettings {
    WebSettings {
        listen: "127.0.0.1:0".parse().unwrap(),
        hcaptcha: Captcha {
            sitekey: SITEKEY.into(),
            secret: Secret::new(SECRET),
            verify_url: url.to_string(),
        },
        recaptcha: with_recaptcha.then(|| Captcha {
            sitekey: "recaptcha-sitekey".into(),
            secret: Secret::new(RECAPTCHA_SECRET),
            verify_url: url.to_string(),
        }),
    }
}

async fn harness_with(reply: Reply, with_recaptcha: bool, timeout: Duration) -> Harness {
    let (url, sent) = fake_service(reply).await;
    harness_for_url(&url, sent, with_recaptcha, timeout).await
}

async fn harness_for_url(
    url: &str,
    sent: Arc<Mutex<Vec<String>>>,
    with_recaptcha: bool,
    timeout: Duration,
) -> Harness {
    let (store, settings) = migrated_store_and_settings().await;
    store.initialise_keys().await.unwrap();
    store
        .create_verification(&NewVerification {
            user: USER,
            group: GROUP,
            challenge: LINK,
            created_at: 1,
            expires_at: 2_000_000_000,
            muted: false,
            message_id: None,
            join_message_id: None,
        })
        .await
        .unwrap();
    let state = AppState {
        store: store.clone(),
        settings: Arc::new(web_settings(url, with_recaptcha)),
        http: captcha::client_with_timeout(timeout).unwrap(),
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(serve(listener, state, std::future::pending()));
    Harness {
        store,
        settings,
        addr,
        sent,
    }
}

async fn harness(reply: Reply) -> Harness {
    harness_with(reply, true, Duration::from_secs(5)).await
}

const YES: Reply = Reply::Json(r#"{"success":true}"#);

fn encoded(text: &str) -> String {
    form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

async fn submit_hcaptcha(h: &Harness, token: &str) -> Response {
    post_form(
        h.addr,
        "/verify/verify.php",
        &format!(
            "actid={}&h-captcha-response={}",
            encoded(LINK),
            encoded(token)
        ),
    )
    .await
}

async fn verified_at(h: &Harness) -> Option<i64> {
    let record = h
        .store
        .latest_verification(USER, GROUP)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(record.verified, record.verified_at.is_some());
    record.verified_at
}

fn back_to(page: &str, status: &str) -> String {
    format!("./{page}?actid={}&status={status}", encoded(LINK))
}

fn assert_back(r: &Response, page: &str, status: &str) {
    assert_eq!(r.status, 303, "{}", r.body);
    assert_eq!(r.header("location"), Some(back_to(page, status).as_str()));
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn pairs(body: &str) -> Vec<(String, String)> {
    form_urlencoded::parse(body.as_bytes())
        .map(|(n, v)| (n.into_owned(), v.into_owned()))
        .collect()
}

#[tokio::test]
async fn a_good_token_verifies_the_member_with_the_time() {
    let h = harness(YES).await;
    let before = now();
    let r = submit_hcaptcha(&h, TOKEN).await;
    assert_back(&r, "index.php", "ok");
    let at = verified_at(&h).await.expect("verified");
    assert!((before..=now()).contains(&at), "{at}");
    let page = get_full(
        h.addr,
        &format!("/verify/index.php?actid={}&status=ok", encoded(LINK)),
    )
    .await;
    assert!(page.body.contains("Successfully verified"), "{}", page.body);
}

#[tokio::test]
async fn the_service_is_sent_each_value_whole_whatever_characters_it_holds() {
    let h = harness(YES).await;
    submit_hcaptcha(&h, TOKEN).await;
    let sent = h.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    let got = pairs(&sent[0]);
    assert_eq!(
        got,
        vec![
            ("secret".to_string(), SECRET.to_string()),
            ("response".to_string(), TOKEN.to_string()),
            ("sitekey".to_string(), SITEKEY.to_string()),
        ],
        "{}",
        sent[0]
    );
}

#[tokio::test]
async fn the_recaptcha_handler_sends_its_own_secret_and_no_site_key() {
    let h = harness(YES).await;
    let r = post_form(
        h.addr,
        "/verify/verify_recaptcha.php",
        &format!("actid={}&g-recaptcha-response=abc", encoded(LINK)),
    )
    .await;
    assert_back(&r, "index_recaptcha.php", "ok");
    assert!(verified_at(&h).await.is_some());
    let sent = h.sent.lock().unwrap().clone();
    assert_eq!(
        pairs(&sent[0]),
        vec![
            ("secret".to_string(), RECAPTCHA_SECRET.to_string()),
            ("response".to_string(), "abc".to_string()),
        ]
    );
}

#[tokio::test]
async fn the_recaptcha_handler_without_keys_sends_the_visitor_to_the_other_page() {
    let h = harness_with(YES, false, Duration::from_secs(5)).await;
    let r = post_form(
        h.addr,
        "/verify/verify_recaptcha.php",
        &format!("actid={}&g-recaptcha-response=abc", encoded(LINK)),
    )
    .await;
    assert_back(&r, "index.php", "");
    assert!(h.sent.lock().unwrap().is_empty());
    assert_eq!(verified_at(&h).await, None);
}

#[tokio::test]
async fn a_missing_empty_or_repeated_token_asks_for_one_and_checks_nothing() {
    let h = harness(YES).await;
    let id = encoded(LINK);
    for body in [
        format!("actid={id}"),
        format!("actid={id}&h-captcha-response="),
        format!("actid={id}&h-captcha-response=a&h-captcha-response=b"),
        format!("actid={id}&h-captcha-response[]=a"),
        format!("actid={id}&g-recaptcha-response=a"),
    ] {
        let r = post_form(h.addr, "/verify/verify.php", &body).await;
        assert_back(&r, "index.php", "no-token");
    }
    assert!(h.sent.lock().unwrap().is_empty());
    assert_eq!(verified_at(&h).await, None);
}

async fn assert_refused(h: &Harness) {
    let r = submit_hcaptcha(h, "token").await;
    assert_back(&r, "index.php", "failed");
    assert_eq!(verified_at(h).await, None);
    let page = get_full(
        h.addr,
        &format!("/verify/index.php?actid={}&status=failed", encoded(LINK)),
    )
    .await;
    assert!(
        page.body.contains("Captcha validation failed."),
        "{}",
        page.body
    );
}

#[tokio::test]
async fn a_refusal_leaves_the_member_unverified() {
    for reply in [
        Reply::Json(r#"{"success":false,"error-codes":["invalid-input-response"]}"#),
        Reply::Json(r#"{"success":"true"}"#),
        Reply::Json(r#"{"success":1}"#),
        Reply::Json(r#"{"success":null}"#),
        Reply::Json(r#"{}"#),
        Reply::Json(r#"[true]"#),
        Reply::Json("not json at all"),
        Reply::Json(""),
        Reply::Status(StatusCode::INTERNAL_SERVER_ERROR),
        Reply::Status(StatusCode::FOUND),
    ] {
        let h = harness(reply).await;
        assert_refused(&h).await;
    }
}

#[tokio::test]
async fn a_service_that_does_not_answer_in_time_leaves_the_member_unverified() {
    let h = harness_with(Reply::Hang, true, Duration::from_millis(300)).await;
    assert_refused(&h).await;
}

#[tokio::test]
async fn an_unreachable_service_leaves_the_member_unverified() {
    let closed = {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        format!("http://{}/siteverify", l.local_addr().unwrap())
    };
    let h = harness_for_url(&closed, Default::default(), true, Duration::from_secs(5)).await;
    assert_refused(&h).await;
}

#[tokio::test]
async fn a_service_with_an_untrusted_certificate_is_refused() {
    use tokio_rustls::TlsAcceptor;
    use tokio_rustls::rustls::ServerConfig;
    use tokio_rustls::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};

    let key = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let provider = Arc::new(tokio_rustls::rustls::crypto::aws_lc_rs::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![key.cert.der().clone()],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.signing_key.serialize_der())),
        )
        .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let answered = Arc::new(Mutex::new(0));
    let counter = answered.clone();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let acceptor = acceptor.clone();
            let counter = counter.clone();
            tokio::spawn(async move {
                let Ok(mut tls) = acceptor.accept(stream).await else {
                    return;
                };
                let mut buffer = [0u8; 4096];
                let _ = tls.read(&mut buffer).await;
                *counter.lock().unwrap() += 1;
                let _ = tls
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 16\r\nConnection: close\r\n\r\n{\"success\":true}",
                    )
                    .await;
            });
        }
    });
    let h = harness_for_url(
        &format!("https://localhost:{port}/siteverify"),
        Default::default(),
        true,
        Duration::from_secs(5),
    )
    .await;
    assert_refused(&h).await;
    assert_eq!(*answered.lock().unwrap(), 0, "the request must not be sent");
}

#[tokio::test]
async fn submitting_again_keeps_the_first_verified_time() {
    let h = harness(YES).await;
    submit_hcaptcha(&h, "one").await;
    let first = verified_at(&h).await.unwrap();
    // Make "later" unmistakable without waiting.
    let pool = raw_pool(&h.settings).await;
    sqlx::query("UPDATE verify SET verified_at = verified_at - 1000")
        .execute(&pool)
        .await
        .unwrap();
    let r = submit_hcaptcha(&h, "two").await;
    assert_back(&r, "index.php", "ok");
    assert_eq!(verified_at(&h).await, Some(first - 1000));
}

#[tokio::test]
async fn an_unknown_link_creates_nothing_and_the_page_says_it_is_not_valid() {
    let h = harness(YES).await;
    let r = post_form(
        h.addr,
        "/verify/verify.php",
        "actid=nope%00x&h-captcha-response=tok",
    )
    .await;
    assert_eq!(r.status, 303, "{}", r.body);
    let page = get_full(h.addr, "/verify/index.php?actid=nope&status=ok").await;
    assert!(page.body.contains("not valid"), "{}", page.body);
    assert_eq!(verified_at(&h).await, None);
}

#[tokio::test]
async fn a_database_failure_shows_unavailable_and_no_internals() {
    let h = harness(YES).await;
    let pool = raw_pool(&h.settings).await;
    sqlx::query("ALTER TABLE verify RENAME TO verify_gone")
        .execute(&pool)
        .await
        .unwrap();
    let r = submit_hcaptcha(&h, "token").await;
    assert_eq!(r.status, 503);
    assert!(r.body.contains("unavailable"), "{}", r.body);
    for hidden in ["verify_gone", "relation", "postgres", "sql", LINK, "token"] {
        assert!(!r.body.contains(hidden), "{hidden}: {}", r.body);
    }
}

#[tokio::test]
async fn a_garbled_body_is_treated_as_no_token() {
    let h = harness(YES).await;
    let r = post_form(h.addr, "/verify/verify.php", "%ff%fe=%ff&&&=").await;
    assert_eq!(r.status, 303);
    assert!(r.header("location").unwrap().contains("status=no-token"));
}

async fn remoteip_sent_with(headers: &[(&str, &str)]) -> Option<String> {
    let h = harness(YES).await;
    let body = format!("actid={}&h-captcha-response=tok", encoded(LINK));
    post_form_with(h.addr, "/verify/verify.php", &body, headers).await;
    let sent = h.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    pairs(&sent[0])
        .into_iter()
        .find(|(n, _)| n == "remoteip")
        .map(|(_, v)| v)
}

#[tokio::test]
async fn a_valid_address_from_the_proxy_header_is_passed_on() {
    for address in ["203.0.113.9", "2001:db8::7", "::ffff:203.0.113.9"] {
        assert_eq!(
            remoteip_sent_with(&[("X-Real-IP", address)])
                .await
                .as_deref(),
            Some(
                address
                    .parse::<std::net::IpAddr>()
                    .unwrap()
                    .to_string()
                    .as_str()
            )
        );
    }
}

#[tokio::test]
async fn anything_but_one_plain_address_leaves_the_address_out() {
    assert_eq!(remoteip_sent_with(&[]).await, None);
    for bad in [
        "",
        "not an address",
        "203.0.113.9, 198.51.100.1",
        "203.0.113.9&sitekey=other",
        "203.0.113.9:80",
        " 203.0.113.9 x",
        "203.0.113.999",
    ] {
        assert_eq!(
            remoteip_sent_with(&[("X-Real-IP", bad)]).await,
            None,
            "{bad:?}"
        );
    }
    assert_eq!(
        remoteip_sent_with(&[("X-Real-IP", "203.0.113.9"), ("X-Real-IP", "198.51.100.1")]).await,
        None
    );
    // Other headers are not the proxy's word.
    assert_eq!(
        remoteip_sent_with(&[("X-Forwarded-For", "203.0.113.9")]).await,
        None
    );
}
