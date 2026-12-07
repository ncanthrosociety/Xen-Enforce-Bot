//! The visitor's address through real nginx: the CAPTCHA service must get the address the
//! trusted proxy reports, never one the visitor claims. Needs the nginx services of
//! tests/compose.rust.yaml, so it is ignored unless ./tests/rust.sh runs it.

mod common;

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use common::{Reply, fake_service, migrated_store_and_settings, post_form_with};
use tokio::net::TcpListener;
use xeb::config::{Captcha, WebSettings};
use xeb::crypto::Secret;
use xeb::store::{GroupId, NewVerification, UserId};
use xeb::web::{AppState, serve};

const LINK: &str = "address-test-link-5b3a9c7e1d";

async fn wait_for(path: &std::path::Path) {
    for _ in 0..240 {
        if path.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    panic!("timed out waiting for {}", path.display());
}

/// The address this container has towards `target`.
async fn own_address(target: &str) -> IpAddr {
    let remote = tokio::net::lookup_host(target)
        .await
        .unwrap()
        .next()
        .unwrap();
    let socket = tokio::net::UdpSocket::bind("0.0.0.0:0").await.unwrap();
    socket.connect(remote).await.unwrap();
    socket.local_addr().unwrap().ip()
}

async fn remoteip_through(
    nginx: &str,
    sent: &std::sync::Mutex<Vec<String>>,
    headers: &[(&str, &str)],
) -> Option<String> {
    sent.lock().unwrap().clear();
    let body = format!("actid={LINK}&h-captcha-response=tok");
    let r = post_form_with(nginx, "/verify/verify.php", &body, headers).await;
    assert_eq!(r.status, 303, "{}", r.body);
    let sent = sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1, "{sent:?}");
    form_urlencoded::parse(sent[0].as_bytes())
        .find(|(n, _)| n == "remoteip")
        .map(|(_, v)| v.into_owned())
}

#[tokio::test]
#[ignore = "needs the nginx services; run by ./tests/rust.sh"]
async fn the_address_comes_from_the_trusted_proxy_and_not_from_the_visitor() {
    let signals = std::path::PathBuf::from(std::env::var("SIGNAL_DIR").expect("SIGNAL_DIR"));
    let trusting = std::env::var("XEB_NGINX_TRUSTING").expect("XEB_NGINX_TRUSTING");
    let untrusting = std::env::var("XEB_NGINX_UNTRUSTING").expect("XEB_NGINX_UNTRUSTING");

    let (url, sent) = fake_service(Reply::Json(r#"{"success":true}"#)).await;
    let (store, _) = migrated_store_and_settings().await;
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
    let settings = WebSettings {
        listen: "0.0.0.0:8080".parse().unwrap(),
        hcaptcha: Captcha {
            sitekey: "k".into(),
            secret: Secret::new("s"),
            verify_url: url,
        },
        recaptcha: None,
    };
    let listener = TcpListener::bind("0.0.0.0:8080").await.unwrap();
    tokio::spawn(serve(
        listener,
        AppState::new(store, settings).unwrap(),
        std::future::pending(),
    ));
    std::fs::write(signals.join("address-ready"), "").unwrap();
    wait_for(&signals.join("address-nginx-up")).await;
    let _ = Arc::new(());

    let mine = own_address(&untrusting).await.to_string();

    // A visitor who is not behind the trusted proxy: what it claims is ignored.
    let forged = [("X-Forwarded-For", "6.6.6.6"), ("X-Real-IP", "7.7.7.7")];
    assert_eq!(
        remoteip_through(&untrusting, &sent, &forged)
            .await
            .as_deref(),
        Some(mine.as_str()),
        "forged headers from an untrusted client must not be believed"
    );

    // Through the trusted proxy: its X-Forwarded-For is believed, a forged X-Real-IP is not.
    let behind_proxy = [
        ("X-Forwarded-For", "6.6.6.6, 203.0.113.9"),
        ("X-Real-IP", "7.7.7.7"),
    ];
    assert_eq!(
        remoteip_through(&trusting, &sent, &behind_proxy)
            .await
            .as_deref(),
        Some("203.0.113.9")
    );
    assert_eq!(
        remoteip_through(&trusting, &sent, &[("X-Real-IP", "7.7.7.7")])
            .await
            .as_deref(),
        Some(mine.as_str())
    );
    let junk = remoteip_through(&trusting, &sent, &[("X-Forwarded-For", "not-an-ip&x=1")]).await;
    assert!(
        junk.as_deref().is_none_or(|v| v.parse::<IpAddr>().is_ok()),
        "{junk:?}"
    );
}
