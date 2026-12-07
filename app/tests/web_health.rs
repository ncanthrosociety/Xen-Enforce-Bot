//! The web server skeleton and `/healthz`, against a real database.

mod common;

use std::net::SocketAddr;
use std::time::Duration;

use common::{get, migrated_store_and_settings, new_database};
use sqlx::Executor;
use tokio::net::TcpListener;
use xeb::config::{Captcha, WebSettings};
use xeb::crypto::Secret;
use xeb::store::Store;
use xeb::web::{AppState, serve};

fn web_settings() -> WebSettings {
    WebSettings {
        listen: "127.0.0.1:0".parse().unwrap(),
        hcaptcha: Captcha {
            sitekey: "test-sitekey".into(),
            secret: Secret::new("test-secret"),
            verify_url: String::new(),
        },
        recaptcha: None,
    }
}

struct Running {
    addr: SocketAddr,
    stop: tokio::sync::oneshot::Sender<()>,
    task: tokio::task::JoinHandle<std::io::Result<()>>,
}

async fn start(store: Store) -> Running {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let state = AppState::new(store, web_settings()).unwrap();
    let task = tokio::spawn(async move {
        serve(listener, state, async {
            let _ = stopped.await;
        })
        .await
    });
    Running { addr, stop, task }
}

#[tokio::test]
async fn healthz_succeeds_while_the_database_answers() {
    let (store, _) = migrated_store_and_settings().await;
    let server = start(store).await;
    assert_eq!(get(server.addr, "/healthz").await, (200, "ok".to_string()));
}

#[tokio::test]
async fn healthz_fails_with_503_and_no_details_when_the_database_is_gone() {
    let (store, settings) = migrated_store_and_settings().await;
    let server = start(store).await;
    assert_eq!(get(server.addr, "/healthz").await.0, 200);

    // Drop the database out from under the running server, connections and all.
    let name = settings.database.name.clone();
    let mut admin = common::admin_connection().await;
    admin
        .execute(sqlx::AssertSqlSafe(format!(
            r#"DROP DATABASE "{name}" WITH (FORCE)"#
        )))
        .await
        .unwrap();

    let (status, body) = get(server.addr, "/healthz").await;
    assert_eq!(status, 503, "{body}");
    assert_eq!(body, "unavailable");
    for internal in [
        name.as_str(),
        settings.database.user.as_str(),
        "sqlx",
        "postgres",
    ] {
        assert!(!body.contains(internal), "{body}");
    }
}

#[tokio::test]
async fn the_server_stops_cleanly_when_told_to() {
    let (store, _) = migrated_store_and_settings().await;
    let server = start(store).await;
    assert_eq!(get(server.addr, "/healthz").await.0, 200);
    server.stop.send(()).unwrap();
    let finished = tokio::time::timeout(Duration::from_secs(10), server.task).await;
    assert!(finished.expect("did not stop").unwrap().is_ok());
}

#[tokio::test]
async fn an_unknown_address_is_a_plain_404() {
    let _ = new_database().await;
    let (store, _) = migrated_store_and_settings().await;
    let server = start(store).await;
    let (status, body) = get(server.addr, "/no/such/page").await;
    assert_eq!(status, 404);
    assert!(body.is_empty(), "{body}");
}
