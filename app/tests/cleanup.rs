//! Temporary messages are deleted once due, and forgotten either way.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router as Web;
use axum::body::Bytes;
use axum::extract::State;
use common::migrated_store;
use serde_json::json;
use tokio::net::TcpListener;
use xeb::bot::{Handler, Hooks, Router, Services};
use xeb::cleanup::{Sweeper, sweep};
use xeb::crypto::Secret;
use xeb::settings::Groups;
use xeb::shutdown::Shutdown;
use xeb::store::GroupId;
use xeb::telegram::{Client, User};

const GROUP: GroupId = GroupId(-1009999);
const NOW: i64 = 1_800_000_000;

#[derive(Default)]
struct Telegram {
    deleted: Vec<String>,
    refuses: bool,
}

async fn answer(State(telegram): State<Arc<Mutex<Telegram>>>, body: Bytes) -> String {
    let message = form_urlencoded::parse(&body)
        .find(|(n, _)| n == "message_id")
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default();
    let mut telegram = telegram.lock().unwrap();
    telegram.deleted.push(message);
    if telegram.refuses {
        return json!({"ok": false, "error_code": 400, "description": "message to delete not found"})
            .to_string();
    }
    json!({"ok": true, "result": true}).to_string()
}

async fn setup() -> (Services, Arc<Mutex<Telegram>>) {
    let telegram = Arc::new(Mutex::new(Telegram::default()));
    let app = Web::new().fallback(answer).with_state(telegram.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    let store = migrated_store().await;
    let services = Services {
        client: Client::new(Some(&base), Secret::new("1:t")).unwrap(),
        groups: Groups::new(store.clone()),
        store,
    };
    (services, telegram)
}

fn deleted(telegram: &Mutex<Telegram>) -> Vec<String> {
    std::mem::take(&mut telegram.lock().unwrap().deleted)
}

async fn queue(services: &Services, message: i64, at: i64) {
    services
        .store
        .schedule_cleanup(GROUP, message, at, 30)
        .await
        .unwrap();
}

#[tokio::test]
async fn only_what_is_due_is_deleted_and_then_forgotten() {
    let (services, telegram) = setup().await;
    queue(&services, 1, NOW - 100).await;
    queue(&services, 2, NOW - 31).await;
    queue(&services, 3, NOW - 30).await;
    sweep(&services, &Shutdown::default(), NOW).await;
    assert_eq!(deleted(&telegram), ["1", "2"]);
    sweep(&services, &Shutdown::default(), NOW).await;
    assert!(deleted(&telegram).is_empty());
    sweep(&services, &Shutdown::default(), NOW + 1).await;
    assert_eq!(deleted(&telegram), ["3"]);
}

#[tokio::test]
async fn a_refused_deletion_is_forgotten_too_and_the_rest_are_tried() {
    let (services, telegram) = setup().await;
    telegram.lock().unwrap().refuses = true;
    queue(&services, 1, NOW - 100).await;
    queue(&services, 2, NOW - 100).await;
    sweep(&services, &Shutdown::default(), NOW).await;
    assert_eq!(deleted(&telegram), ["1", "2"]);
    assert!(services.store.due_cleanups(NOW).await.unwrap().is_empty());
}

#[tokio::test]
async fn nothing_is_started_once_a_stop_is_requested() {
    let (services, telegram) = setup().await;
    queue(&services, 1, NOW - 100).await;
    let shutdown = Shutdown::default();
    shutdown.request();
    sweep(&services, &shutdown, NOW).await;
    assert!(deleted(&telegram).is_empty());
}

#[tokio::test]
async fn the_bot_sweeps_as_it_starts_and_stops_when_asked() {
    let (services, telegram) = setup().await;
    queue(&services, 1, NOW - 1_000_000_000).await;
    let me: User = serde_json::from_value(json!({"id": 1, "is_bot": true})).unwrap();
    let mut hooks = Hooks::default();
    hooks.job(Sweeper);
    let router = Router::new(hooks, services, me);
    let shutdown = Shutdown::default();
    let running = {
        let shutdown = shutdown.clone();
        tokio::spawn(async move { router.background(&shutdown).await })
    };
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(deleted(&telegram), ["1"]);
    shutdown.request();
    tokio::time::timeout(Duration::from_secs(2), running)
        .await
        .expect("did not stop")
        .unwrap();
}
